//! Framing for bytes that arrive in pieces.
use plc_runtime_client::{write_frame, FrameDecoder};
use serde_json::json;

#[test]
fn messages_split_anywhere_are_reassembled_in_order() {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &json!({"jsonrpc":"2.0","id":1,"method":"a"})).unwrap();
    write_frame(
        &mut bytes,
        &json!({"jsonrpc":"2.0","method":"b","params":{"æ":"ø"}}),
    )
    .unwrap();
    for split in 1..bytes.len() {
        let mut decoder = FrameDecoder::default();
        let mut seen = Vec::new();
        for piece in [&bytes[..split], &bytes[split..]] {
            decoder.push(piece);
            while let Some(message) = decoder.frame().unwrap() {
                seen.push(message["method"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(seen, ["a", "b"], "split at {split}");
    }
}

#[test]
fn bad_frames_are_errors() {
    let mut decoder = FrameDecoder::default();
    decoder.push(&[b'x'; 9000]);
    assert!(decoder.frame().is_err(), "header without end");
    for bad in [
        "Content-Length: 2000000\r\n\r\n",
        "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
        "Content-Length: 3\r\n\r\n{]}",
    ] {
        let mut decoder = FrameDecoder::default();
        decoder.push(bad.as_bytes());
        assert!(decoder.frame().is_err(), "{bad:?}");
    }
    let mut decoder = FrameDecoder::default();
    decoder.push(b"Content-Length: 2\r\n\r\n{");
    assert!(decoder.frame().unwrap().is_none(), "incomplete body waits");
}
