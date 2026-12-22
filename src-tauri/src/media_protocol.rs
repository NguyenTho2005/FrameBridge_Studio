use crate::db::Database;
use crate::paths::AppPaths;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub struct MediaHttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub content_range: Option<String>,
    pub content_length: u64,
    pub body: Vec<u8>,
}

/// Decodes a `fbmedia://localhost/<url-encoded-abs-path>` or `fbmedia:///<abs-path>` request,
/// validates the canonical file resides inside a registered project or FrameBridge previews dir,
/// and returns full or HTTP 206 byte-range content.
pub fn serve_media_request(
    uri_path: &str,
    range_header: Option<&str>,
    db: &Database,
    paths: &AppPaths,
) -> MediaHttpResponse {
    let canon = match authorized_media_path(uri_path, db, paths) {
        Ok(path) => path,
        Err((status, message)) => return text_error(status, message),
    };

    let mime = guess_mime(&canon);
    let Ok(mut file) = File::open(&canon) else {
        return text_error(500, "Failed to open media file");
    };
    let Ok(meta) = file.metadata() else {
        return text_error(500, "Failed to stat media file");
    };
    let total_len = meta.len();

    if total_len == 0 {
        return MediaHttpResponse {
            status: 200,
            content_type: mime,
            content_range: None,
            content_length: 0,
            body: Vec::new(),
        };
    }

    if let Some(range_str) = range_header {
        if let Some((start, end)) = parse_byte_range(range_str, total_len) {
            let chunk_len = (end - start + 1).min(4 * 1024 * 1024); // cap 4 MB per range chunk
            let actual_end = start + chunk_len - 1;
            let mut buf = vec![0u8; chunk_len as usize];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return MediaHttpResponse {
                    status: 206,
                    content_type: mime,
                    content_range: Some(format!("bytes {start}-{actual_end}/{total_len}")),
                    content_length: chunk_len,
                    body: buf,
                };
            }
        }
        return text_error(416, "Requested Range Not Satisfiable");
    }

    // Without Range header, serve up to 32 MB directly (large videos use Range automatically)
    if total_len > 32 * 1024 * 1024 {
        let chunk_len = 2 * 1024 * 1024u64;
        let mut buf = vec![0u8; chunk_len as usize];
        if file.read_exact(&mut buf).is_ok() {
            return MediaHttpResponse {
                status: 206,
                content_type: mime,
                content_range: Some(format!("bytes 0-{}/{total_len}", chunk_len - 1)),
                content_length: chunk_len,
                body: buf,
            };
        }
    }

    let mut body = Vec::with_capacity(total_len as usize);
    if file.read_to_end(&mut body).is_err() {
        return text_error(500, "Failed to read media file");
    }

    MediaHttpResponse {
        status: 200,
        content_type: mime,
        content_range: None,
        content_length: body.len() as u64,
        body,
    }
}

pub(crate) fn authorized_media_path(
    uri_path: &str,
    db: &Database,
    paths: &AppPaths,
) -> Result<PathBuf, (u16, &'static str)> {
    let decoded = percent_decode(uri_path);
    let candidate = if decoded.starts_with('/') {
        PathBuf::from(&decoded)
    } else {
        PathBuf::from(format!("/{decoded}"))
    };

    let Ok(canon) = std::fs::canonicalize(&candidate) else {
        return Err((404, "Media file not found"));
    };
    if !canon.is_file() {
        return Err((404, "Media target is not a file"));
    }

    let in_previews = std::fs::canonicalize(&paths.previews_dir)
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_projects_dir = std::fs::canonicalize(&paths.projects_dir)
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_audio_data = std::fs::canonicalize(&paths.audio_data_dir)
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_audio_tmp = std::fs::canonicalize(paths.audio_cache_dir.join("temporary"))
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_tts_cache = std::fs::canonicalize(paths.data_dir.join("tts-cache"))
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_custom_audio = db
        .get_audio_setting("storage_root")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(PathBuf::from))
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map(|p| canon.starts_with(&p))
        .unwrap_or(false);
    let in_registered = db.is_registered_project_path(&canon).unwrap_or(false);

    if !in_previews
        && !in_projects_dir
        && !in_audio_data
        && !in_audio_tmp
        && !in_tts_cache
        && !in_custom_audio
        && !in_registered
    {
        return Err((403, "Access denied outside registered FrameBridge directories"));
    }

    Ok(canon)
}

fn text_error(status: u16, msg: &str) -> MediaHttpResponse {
    let body = msg.as_bytes().to_vec();
    MediaHttpResponse {
        status,
        content_type: "text/plain; charset=utf-8",
        content_range: None,
        content_length: body.len() as u64,
        body,
    }
}

pub fn parse_byte_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    if start_s.is_empty() {
        let suffix = end_s.trim().parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start = start_s.trim().parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        end_s.trim().parse::<u64>().ok()?.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn guess_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn serves_206_range_and_blocks_outside_files() {
        let base = std::env::temp_dir().join(format!("fb_media_test_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = Database::open(&paths).unwrap();

        let sample = paths.previews_dir.join("test.mp4");
        fs::write(&sample, b"0123456789ABCDEF").unwrap();

        let resp = serve_media_request(
            &sample.to_string_lossy(),
            Some("bytes=4-9"),
            &db,
            &paths,
        );
        assert_eq!(resp.status, 206);
        assert_eq!(resp.content_range.as_deref(), Some("bytes 4-9/16"));
        assert_eq!(&resp.body, b"456789");

        // Outside registered project/previews must return 403
        let denied = serve_media_request("/etc/passwd", None, &db, &paths);
        assert_eq!(denied.status, 403);

        // Managed audio studio output is authorized
        let audio_dir = paths.audio_data_dir.join("generated");
        fs::create_dir_all(&audio_dir).unwrap();
        let wav = audio_dir.join("hello.wav");
        fs::write(&wav, b"RIFF0000WAVE").unwrap();
        let audio_resp = serve_media_request(&wav.to_string_lossy(), None, &db, &paths);
        assert_eq!(audio_resp.status, 200);
        assert_eq!(audio_resp.content_type, "audio/wav");

        let _ = fs::remove_dir_all(&base);
    }
}
