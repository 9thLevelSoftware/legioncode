use super::*;
#[tokio::test]
async fn oversized_provider_frame_is_explicit_failure_not_an_accepted_line() {
    let (reader, mut writer) = std::io::pipe().expect("controlled pipe");
    let producer = std::thread::spawn(move || {
        let chunk = [b'x'; 8192];
        for _ in 0..16_384 {
            if writer.write_all(&chunk).is_err() {
                return;
            }
        }
        let _ = writer.write_all(b"x\n");
    });
    let mut receiver = spawn_line_reader(reader);
    let event = receiver.recv().await.expect("frame result");
    producer.join().expect("controlled writer settled");
    assert!(
        matches!(event, LineIoEvent::Error(_)),
        "provider output beyond the existing128MiB protocol ceiling was accepted as a protocol frame"
    );
}
