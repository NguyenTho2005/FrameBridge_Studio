use framebridge_rust_studio_lib::{db::Database, media_transport::MediaTransport, paths::AppPaths};
use std::{fs, sync::Arc};

#[tokio::test]
async fn authorized_media_stream_supports_full_and_partial_reads() {
    let root = std::env::temp_dir().join(format!("fb-media-http-{}", uuid::Uuid::new_v4()));
    let paths = Arc::new(AppPaths::from_roots(root.join("data"), root.join("config")).unwrap());
    let db = Arc::new(Database::open(&paths).unwrap());
    let clip = paths.previews_dir.join("fixture + #1.mp4");
    fs::write(&clip, b"0123456789").unwrap();
    let outside = root.join("private.mp4");
    fs::write(&outside, b"private").unwrap();
    let transport = MediaTransport::start(paths, db).unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = transport.url(&clip).unwrap();

    let response = client
        .get(&url)
        .header("Range", "bytes=6-")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-range"], "bytes 6-9/10");
    assert_eq!(response.headers()["content-type"], "video/mp4");
    assert_eq!(response.headers()["content-length"], "4");
    assert_eq!(response.bytes().await.unwrap(), &b"6789"[..]);

    let head = client.head(&url).send().await.unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["content-length"], "10");
    assert!(head.bytes().await.unwrap().is_empty());
    let response = client
        .get(&url)
        .header("Range", "bytes=10-")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 416);
    assert_eq!(response.headers()["content-range"], "bytes */10");
    assert!(transport.url(&outside).is_err());
    let response = client
        .get(url.replace("/media/", "/wrong-token/"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
    let _ = fs::remove_dir_all(root);
}
