use base64::Engine as _;
use framebridge_rust_studio_lib::terminal::TerminalManager;
use std::fs;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn streams_one_mib_from_a_real_pty_without_reordering_or_losing_bytes() {
    let folder = std::env::temp_dir().join(format!("fb_pty_stream_{}", uuid::Uuid::new_v4()));
    fs::create_dir(&folder).unwrap();
    let marker = b"FB_STREAM_BEGIN_7064";
    let mut expected = marker.to_vec();
    expected.extend((0..1024 * 1024).map(|index| b'a' + (index % 26) as u8));
    expected.extend_from_slice(b"FB_STREAM_END_1853");
    fs::write(folder.join("payload"), &expected).unwrap();

    let manager = TerminalManager::default();
    let (send, receive) = mpsc::channel();
    let tab = manager
        .create_tab(
            None,
            Some("Stream test".into()),
            &folder,
            24,
            80,
            None,
            move |event| {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(event.data_b64)
                    .unwrap();
                let _ = send.send((Instant::now(), bytes));
            },
            |_| {},
        )
        .unwrap();

    let started = Instant::now();
    manager.write(&tab.tab_id, b"cat payload\n").unwrap();
    let mut captured = Vec::new();
    let mut first = None;
    let mut last = None;
    let mut payload_start = None;
    let mut batches = 0;
    let deadline = started + Duration::from_secs(10);
    while let Ok((now, chunk)) =
        receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        batches += 1;
        captured.extend_from_slice(&chunk);
        if payload_start.is_none() {
            payload_start = captured
                .windows(marker.len())
                .position(|part| part == marker);
            if payload_start.is_some() {
                first = Some(now.duration_since(started));
            }
        }
        if payload_start.is_some_and(|offset| captured.len() >= offset + expected.len()) {
            last = Some(now.duration_since(started));
            break;
        }
        if Instant::now() > deadline {
            break;
        }
    }

    manager.close_tab(&tab.tab_id).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    let offset = payload_start.expect("PTY delivered the payload marker");
    let finished = last.expect("PTY delivered the complete payload");
    assert!(
        captured[offset..].starts_with(&expected),
        "PTY payload mismatch"
    );
    eprintln!(
        "PTY 1 MiB payload delivered in {batches} batches, first payload {:?}, complete {finished:?}",
        first.unwrap()
    );
}
