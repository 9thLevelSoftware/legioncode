use super::*;
use std::io::Write as _;
#[test]
fn collector_preserves_existing_protocol_ceiling_and_valid_framing() {
    assert_eq!(
        MAX_FRAME_BYTES,
        legion_protocol::provider_env::MAX_NDJSON_LINE_BYTES
    );
    let mut reader = io::Cursor::new(b"valid\r\nlast");
    assert_eq!(
        read_frame(&mut reader, 6).expect("CRLF"),
        Some("valid".into())
    );
    assert_eq!(
        read_frame(&mut reader, 6).expect("EOF partial"),
        Some("last".into())
    );
    assert_eq!(read_frame(&mut reader, 6).expect("EOF"), None);
    assert!(read_frame(&mut io::Cursor::new(b"123456"), 5).is_err());
    assert!(read_frame(&mut io::Cursor::new(b"bad\xff\n"), 8).is_err());
}
#[tokio::test]
async fn queue_accounts_retained_allocation_and_close_unblocks_backpressure() {
    let (reader, mut writer) = std::io::pipe().expect("pipe");
    let producer = std::thread::spawn(move || {
        let frame = format!("z{}\n", "\r".repeat(61));
        for _ in 0..1000 {
            if writer.write_all(frame.as_bytes()).is_err() {
                return;
            }
        }
    });
    let mut receiver = spawn_with_limits(reader, 64, 64, 1);
    let held = receiver.receiver.recv().await.expect("queued frame");
    assert!(matches!(&held.event,LineIoEvent::Line(line) if line=="z"));
    assert_eq!(
        receiver.budget.remaining(),
        0,
        "credit must cover retained capacity, not trimmed length"
    );
    receiver
        .finish()
        .await
        .expect("closed queue wakes reader even while its byte credit is held");
    drop(held);
    producer
        .join()
        .expect("producer settled after reader closed");
}
#[tokio::test]
async fn observed_overload_cannot_hide_behind_queued_terminal_frame() {
    for bytes in [
        b"terminal\n123456789\n".as_slice(),
        b"terminal\nbad\xff\n".as_slice(),
    ] {
        let (reader, mut writer) = std::io::pipe().expect("pipe");
        let bytes = bytes.to_vec();
        let producer = std::thread::spawn(move || {
            let _ = writer.write_all(&bytes);
        });
        let mut receiver = spawn_with_limits(reader, 8, 32, 4);
        receiver
            .done
            .take()
            .expect("completion")
            .await
            .expect("reader returned");
        assert!(
            matches!(receiver.recv().await,Some(LineIoEvent::Error(error)) if error.contains("no partial frame"))
        );
        assert!(receiver.finish().await.is_err());
        producer.join().expect("producer");
    }
}

#[tokio::test]
async fn intentional_teardown_does_not_turn_a_truncated_next_utf8_frame_into_failure() {
    let (reader, mut writer) = std::io::pipe().expect("pipe");
    writer
        .write_all(b"terminal\n\xc3")
        .expect("terminal and incomplete next scalar");
    let mut receiver = spawn_with_limits(reader, 32, 64, 4);
    assert!(matches!(receiver.recv().await,Some(LineIoEvent::Line(line)) if line=="terminal"));
    receiver.close();
    drop(writer);
    receiver
        .finish()
        .await
        .expect("intentional close precedes EOF damage from owned teardown");
}
