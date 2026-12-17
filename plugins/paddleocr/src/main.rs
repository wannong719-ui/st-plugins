#[path = "../../common/layout.rs"]
mod layout;
use layout::{Token, joins_cjk};
mod paddle;
#[path = "../../common/png.rs"]
mod png;
use serde_json::json;
use std::{
    io::{self, Read, Write},
    process::ExitCode,
};

fn run() -> Result<Vec<u8>, &'static str> {
    let layout = match std::env::args().nth(1).as_deref() {
        Some("--licenses") => {
            return Ok([
                include_str!("../LICENSE"),
                include_str!("../THIRD-PARTY-NOTICES.txt"),
            ]
            .join("\n")
            .into_bytes());
        }
        Some("--st-layout") => true,
        None => false,
        _ => return Err("不支持此操作"),
    };
    const LIMIT: u64 = 256 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取图片")?;
    if bytes.len() as u64 > LIMIT {
        return Err("图片过大，请缩小选区");
    }
    let image = png::decode(bytes).map_err(|_| "PNG 图片无效")?;
    let rows =
        paddle::recognize(&image).map_err(|_| "PaddleOCR 识别失败，请缩小选区或开启系统回退")?;
    let result = if layout {
        json!({"lines": rows})
    } else {
        let mut text = String::new();
        for row in rows {
            if !text.is_empty() {
                text.push('\n');
            }
            for (_, _, _, _, space, token) in row {
                if space {
                    text.push(' ');
                }
                text.push_str(&token);
            }
        }
        json!({"text": text})
    };
    let bytes = serde_json::to_vec(&result).unwrap();
    if bytes.len() > if layout { 2 * 1024 * 1024 } else { 65536 } {
        return Err("文字太多，请缩小选区");
    }
    Ok(bytes)
}

fn main() -> ExitCode {
    let (bytes, status) = match run() {
        Ok(bytes) => (bytes, ExitCode::SUCCESS),
        Err(message) => (
            json!({"error":message}).to_string().into_bytes(),
            ExitCode::FAILURE,
        ),
    };
    if io::stdout().write_all(&bytes).is_err() {
        return ExitCode::FAILURE;
    }
    status
}
