use image::{ImageFormat, RgbaImage};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Write},
    process::{Command, Output, Stdio},
};

const HELLO: &str = env!("CARGO_BIN_EXE_hello-world");
const INFO: &str = env!("CARGO_BIN_EXE_image-to-text");
const FLIP: &str = env!("CARGO_BIN_EXE_image-to-image");

// Model the host independently of the plugin-side codec.
fn frame(header: Value, body: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(&header).unwrap();
    let mut data = (json.len() as u32).to_le_bytes().to_vec();
    data.extend(json);
    data.extend(body);
    data
}

fn invoke(exe: &str, data: &[u8]) -> Output {
    let mut child = Command::new(exe)
        .arg("--st-v3")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(data).unwrap();
    child.wait_with_output().unwrap()
}

fn next<'a>(input: &mut &'a [u8]) -> (Value, &'a [u8]) {
    let len = u32::from_le_bytes(input[..4].try_into().unwrap()) as usize;
    assert!((1..=65536).contains(&len));
    let json: Value = serde_json::from_slice(&input[4..4 + len]).unwrap();
    let size = json["bytes"].as_u64().unwrap() as usize;
    let (body, rest) = input[4 + len..].split_at(size);
    *input = rest;
    (json, body)
}

fn rejected(exe: &str, data: &[u8], code: &str) {
    let output = invoke(exe, data);
    assert!(!output.status.success());
    let mut stream = output.stdout.as_slice();
    let (header, body) = next(&mut stream);
    assert_eq!(header["type"], "error");
    assert_eq!(header["code"], code);
    assert_eq!(header["retryable"], false);
    assert!(stream.is_empty() && body.is_empty() && output.stderr.is_empty());
}

fn png() -> Vec<u8> {
    let pixels = RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 127]).unwrap();
    let mut buf = Cursor::new(Vec::new());
    pixels.write_to(&mut buf, ImageFormat::Png).unwrap();
    buf.into_inner()
}

fn image_request(body: &[u8], settings: Value) -> Vec<u8> {
    frame(
        json!({"type":"image","bytes":body.len(),"mime":"image/png","settings":settings}),
        body,
    )
}

#[test]
fn only_the_v3_entrypoint_is_accepted() {
    for args in [
        &[][..],
        &["--st-run"],
        &["--st-schema"],
        &["--st-layout"],
        &["--st-v3", "--st-run"],
    ] {
        let output = Command::new(INFO)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn rejects_unframed_plugin_inputs() {
    let image = png();
    rejected(INFO, &image, "INVALID_INPUT");
    let mut legacy = b"{}\n".to_vec();
    legacy.extend(image);
    rejected(INFO, &legacy, "INVALID_INPUT");
}

#[test]
fn utf8_text_has_one_final_reply() {
    let request = frame(
        json!({"type":"text","value":"世界\nST","bytes":0,"settings":{}}),
        &[],
    );
    let reply = invoke(HELLO, &request);
    assert!(reply.status.success());
    let mut stream = reply.stdout.as_slice();
    assert_eq!(
        next(&mut stream).0,
        json!({"type":"text","value":"你好，世界\nST","bytes":0})
    );
    assert!(stream.is_empty());
}

#[test]
fn png_returns_dimensions() {
    let reply = invoke(INFO, &image_request(&png(), json!({})));
    assert!(reply.status.success());
    let mut stream = reply.stdout.as_slice();
    assert_eq!(
        next(&mut stream).0,
        json!({"type":"text","value":"2 × 1","bytes":0})
    );
    assert!(stream.is_empty());
}

#[test]
fn progress_precedes_final_png_and_alpha_survives() {
    let reply = invoke(FLIP, &image_request(&png(), json!({"axis":"水平"})));
    assert!(reply.status.success());
    let mut stream = reply.stdout.as_slice();
    assert_eq!(
        next(&mut stream).0,
        json!({"type":"progress","percent":50,"bytes":0})
    );
    let (header, data) = next(&mut stream);
    assert!(stream.is_empty());
    assert_eq!(header["type"], "image");
    assert_eq!(header["mime"], "image/png");
    let pixels = image::load_from_memory_with_format(data, ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!(pixels.as_raw(), &[0, 0, 255, 127, 255, 0, 0, 255]);
}

#[test]
fn rejects_truncated_or_extra_bytes() {
    let mut data = image_request(&png(), json!({}));
    rejected(INFO, &data[..data.len() - 1], "INVALID_INPUT");
    data.push(0);
    rejected(INFO, &data, "INVALID_INPUT");
    rejected(INFO, &[1, 0], "INVALID_INPUT");
    rejected(INFO, &[3, 0, 0, 0, b'{'], "INVALID_INPUT");
}

#[test]
fn rejects_bad_or_excessive_payloads_before_reading_body() {
    rejected(INFO, &65537u32.to_le_bytes(), "INVALID_INPUT");
    rejected(
        INFO,
        &frame(
            json!({"type":"image","bytes":67108865,"mime":"image/png","settings":{}}),
            &[],
        ),
        "TOO_LARGE",
    );
    rejected(
        INFO,
        &image_request(b"not a PNG", json!({})),
        "INVALID_INPUT",
    );
    rejected(HELLO, &image_request(&png(), json!({})), "INVALID_INPUT");
}

#[test]
fn invalid_choice_gives_a_single_error() {
    rejected(
        FLIP,
        &image_request(&png(), json!({"axis":"unknown"})),
        "INVALID_CONFIG",
    );
}

#[test]
fn rejects_ambiguous_headers() {
    for header in [
        r#"{"type":"text","value":"a","bytes":0,"bytes":1,"settings":{}}"#,
        r#"{"type":"text","value":"a","bytes":0,"settings":{"key":"x","key":"y"}}"#,
        r#"{"type":"text","value":"a","bytes":0,"mime":null,"settings":{}}"#,
        r#"{"type":"text","bytes":0,"settings":{}}"#,
    ] {
        let mut data = (header.len() as u32).to_le_bytes().to_vec();
        data.extend_from_slice(header.as_bytes());
        rejected(HELLO, &data, "INVALID_INPUT");
    }
}
