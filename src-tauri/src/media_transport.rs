//! The WebKitGTK media pipeline accepts HTTP but rejects application URI schemes.
//! Bind only to loopback and require a per-process capability in every request.
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::media_protocol::{authorized_media_path, guess_mime, parse_byte_range};
use crate::paths::AppPaths;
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
use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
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
pub struct MediaTransport {
    authority: String,
    prefix: String,
    paths: Arc<AppPaths>,
    db: Arc<Database>,
}

impl MediaTransport {
    pub fn start(paths: Arc<AppPaths>, db: Arc<Database>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let transport = Self {
            authority: listener.local_addr()?.to_string(),
            prefix: format!("/media/{}/", uuid::Uuid::new_v4()),
            paths,
            db,
        };
        let server = transport.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                return;
            };
            let limit = Arc::new(Semaphore::new(32));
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

    pub fn url(&self, path: &Path) -> AppResult<String> {
        if !path.is_absolute() {
            return Err(AppError::InvalidPath(
                "Preview path must be absolute".into(),
            ));
        }
        let requested = path
            .to_str()
            .ok_or_else(|| AppError::InvalidPath("Preview path is not UTF-8".into()))?;
        let encoded = utf8_percent_encode(requested, URL_PATH).to_string();
        authorized_media_path(&encoded, &self.db, &self.paths)
            .map_err(|(_, reason)| AppError::PermissionDenied(reason.into()))?;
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
            .and_then(|value| value.to_str().ok())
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
                .expect("valid preflight response");
        }
        if request.method() != Method::GET && request.method() != Method::HEAD {
            return no_body(StatusCode::METHOD_NOT_ALLOWED);
        }
        let Some(path) = request.uri().path().strip_prefix(&self.prefix) else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let Ok(path) = authorized_media_path(path, &self.db, &self.paths) else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let Ok(mut file) = tokio::fs::File::open(&path).await else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let Ok(metadata) = file.metadata().await else {
            return no_body(StatusCode::NOT_FOUND);
        };
        let total = metadata.len();
        let mut response = Response::builder()
            .header("X-Content-Type-Options", "nosniff")
                .header("Content-Security-Policy", "sandbox; default-src 'none'")
                .header(CONTENT_TYPE, guess_mime(&path))
            .header(CACHE_CONTROL, "no-store")
            .header(ACCEPT_RANGES, "bytes")
            .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header("Cross-Origin-Resource-Policy", "cross-origin");

        let (start, length) = if let Some(range) = request.headers().get(RANGE) {
            match range
                .to_str()
                .ok()
                .and_then(|value| parse_byte_range(value, total))
            {
                Some((start, end)) => {
                    response = response
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(CONTENT_RANGE, format!("bytes {start}-{end}/{total}"));
                    (start, end - start + 1)
                }
                None => {
                    return response
                        .status(StatusCode::RANGE_NOT_SATISFIABLE)
                        .header(CONTENT_RANGE, format!("bytes */{total}"))
                        .body(empty())
                        .expect("valid range response")
                }
            }
        } else {
            (0, total)
        };
        response = response.header(CONTENT_LENGTH, length);
        if request.method() == Method::HEAD || length == 0 {
            return response.body(empty()).expect("valid media headers");
        }
        if start > 0 && file.seek(io::SeekFrom::Start(start)).await.is_err() {
            return no_body(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let body = StreamBody::new(ReaderStream::new(file.take(length)).map_ok(Frame::data));
        response
            .body(body.boxed_unsync())
            .expect("valid media response")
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
        .expect("valid empty response")
}

#[tauri::command]
pub fn media_stream_url(
    transport: tauri::State<'_, MediaTransport>,
    file_path: String,
) -> AppResult<String> {
    transport.url(Path::new(&file_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tokio::io::AsyncWriteExt;

    #[tokio::test]
    async fn serves_range_head_cors_keepalive_and_blocks_outside_paths() {
        let base = std::env::temp_dir().join(format!("fb_mt_test_{}", uuid::Uuid::new_v4()));
        let paths = Arc::new(AppPaths::from_roots(base.join("data"), base.join("config")).unwrap());
        let db = Arc::new(Database::open(&paths).unwrap());
        let sample = paths.previews_dir.join("clip.mp4");
        fs::write(&sample, b"0123456789ABCDEF").unwrap();

        let transport = MediaTransport::start(Arc::clone(&paths), Arc::clone(&db)).unwrap();
        let url = transport.url(&sample).unwrap();
        assert!(transport.url(Path::new("/etc/passwd")).is_err());

        let parsed: reqwest::Url = url.parse().unwrap();
        let addr = format!("{}:{}", parsed.host_str().unwrap(), parsed.port().unwrap());
        let path_q = parsed.path();

        // Two sequential requests on one TCP socket prove HTTP/1.1 keep-alive + HEAD + 206 Range + CORS.
        let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
        let head_req = format!(
            "HEAD {path_q} HTTP/1.1\r\nHost: {addr}\r\nConnection: keep-alive\r\n\r\n"
        );
        stream.write_all(head_req.as_bytes()).await.unwrap();
        let mut buf = vec![0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap();
        let head_resp = String::from_utf8_lossy(&buf[..n]);
        assert!(head_resp.contains("200 OK"), "HEAD resp: {head_resp}");
        assert!(head_resp.to_ascii_lowercase().contains("accept-ranges: bytes"));
        assert!(head_resp.to_ascii_lowercase().contains("access-control-allow-origin: *"));
        assert!(head_resp.to_ascii_lowercase().contains("cross-origin-resource-policy: cross-origin"));

        let range_req = format!(
            "GET {path_q}?v=1 HTTP/1.1\r\nHost: {addr}\r\nRange: bytes=2-7\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(range_req.as_bytes()).await.unwrap();
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).await.unwrap();
        let range_resp = String::from_utf8_lossy(&rest);
        assert!(range_resp.contains("206 Partial Content"), "Range resp: {range_resp}");
        assert!(range_resp.to_ascii_lowercase().contains("content-range: bytes 2-7/16"));
        assert!(range_resp.ends_with("234567"));

        let _ = fs::remove_dir_all(&base);
    }
}
