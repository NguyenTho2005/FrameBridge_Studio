//! Lazy loopback HTTP/1.1 media transport exclusively for the NLE Video Editor.
//! Adds CORS and CORP headers so WebKitGTK `<video>` / `<img>` elements can render
//! onto Canvas 2D / WebGL2 without tainting, while preserving strict path authorization.
use crate::error::{AppError, AppResult};
use crate::media_protocol::{guess_mime, parse_byte_range};
use crate::video_editor::security::{NlePathAllowlist, NlePaths};
use futures_util::TryStreamExt;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, StreamBody};
use hyper::body::{Bytes, Frame, Incoming};
use hyper::header::{
    ACCEPT_RANGES, ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_TYPE, HOST, RANGE,
};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Semaphore;
use tokio_util::io::ReaderStream;

const URL_PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'\\');

type MediaBody = UnsyncBoxBody<Bytes, io::Error>;

#[derive(Clone)]
pub struct NleMediaTransport {
    authority: String,
    prefix: String,
    paths: NlePaths,
    allowlist: Arc<NlePathAllowlist>,
}

impl NleMediaTransport {
    pub fn start(paths: NlePaths, allowlist: Arc<NlePathAllowlist>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let transport = Self {
            authority: listener.local_addr()?.to_string(),
            prefix: format!("/nle-media/{}/", uuid::Uuid::new_v4()),
            paths,
            allowlist,
        };
        let server = transport.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                return;
            };
            let limit = Arc::new(Semaphore::new(24));
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let Ok(permit) = limit.clone().try_acquire_owned() else {
                    continue;
                };
                let server = server.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let service =
                        service_fn(|req| async { Ok::<_, Infallible>(server.serve(req).await) });
                    let _ = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(10))
                        .keep_alive(true)
                        .serve_connection(TokioIo::new(socket), service)
                        .await;
                });
            }
        });
        Ok(transport)
    }

    pub fn url_for(&self, path: &Path) -> AppResult<String> {
        if !path.is_absolute() {
            return Err(AppError::InvalidPath("NLE media path must be absolute".into()));
        }
        self.allowlist.allow(path);
        let raw = path
            .to_str()
            .ok_or_else(|| AppError::InvalidPath("NLE media path is not UTF-8".into()))?;
        let encoded = utf8_percent_encode(raw, URL_PATH).to_string();
        Ok(format!(
            "http://{}{}{}",
            self.authority,
            self.prefix,
            encoded.trim_start_matches('/')
        ))
    }

    async fn serve(&self, request: Request<Incoming>) -> Response<MediaBody> {
        if request
            .headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            != Some(self.authority.as_str())
        {
            return no_body(StatusCode::MISDIRECTED_REQUEST);
        }
        if request.method() == Method::OPTIONS {
            return Response::builder()
                .status(StatusCode::NO_CONTENT)
                .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header("Cross-Origin-Resource-Policy", "cross-origin")
                .body(empty())
                .expect("valid preflight");
        }
        if request.method() != Method::GET && request.method() != Method::HEAD {
            return no_body(StatusCode::METHOD_NOT_ALLOWED);
        }
        let Some(rel) = request.uri().path().strip_prefix(&self.prefix) else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let decoded = percent_decode_str(rel).decode_utf8_lossy().into_owned();
        let candidate = if decoded.starts_with('/') {
            PathBuf::from(&decoded)
        } else {
            PathBuf::from(format!("/{decoded}"))
        };
        let canon = match self.allowlist.is_authorized(&candidate, &self.paths) {
            Ok(p) => p,
            Err((403, _)) => return no_body(StatusCode::FORBIDDEN),
            Err(_) => return no_body(StatusCode::NOT_FOUND),
        };
        let Ok(mut file) = tokio::fs::File::open(&canon).await else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let Ok(meta) = file.metadata().await else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let total = meta.len();
        let mut response = Response::builder()
            .header(CONTENT_TYPE, guess_mime(&canon))
            .header(CACHE_CONTROL, "no-store")
            .header(ACCEPT_RANGES, "bytes")
            .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header("Cross-Origin-Resource-Policy", "cross-origin");

        let (start, length) = if let Some(range) = request.headers().get(RANGE) {
            match range
                .to_str()
                .ok()
                .and_then(|v| parse_byte_range(v, total))
            {
                Some((s, e)) => {
                    response = response
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(CONTENT_RANGE, format!("bytes {s}-{e}/{total}"));
                    (s, e - s + 1)
                }
                None => {
                    return response
                        .status(StatusCode::RANGE_NOT_SATISFIABLE)
                        .header(CONTENT_RANGE, format!("bytes */{total}"))
                        .body(empty())
                        .expect("valid 416");
                }
            }
        } else {
            (0, total)
        };
        response = response.header(CONTENT_LENGTH, length);
        if request.method() == Method::HEAD || length == 0 {
            return response.body(empty()).expect("valid head");
        }
        if start > 0 && file.seek(io::SeekFrom::Start(start)).await.is_err() {
            return no_body(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let body = StreamBody::new(ReaderStream::new(file.take(length)).map_ok(Frame::data));
        response.body(body.boxed_unsync()).expect("valid body")
    }
}

fn empty() -> MediaBody {
    Full::new(Bytes::new())
        .map_err(|never| match never {})
        .boxed_unsync()
}

fn no_body(status: StatusCode) -> Response<MediaBody> {
    Response::builder()
        .status(status)
        .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(empty())
        .expect("valid empty")
}
