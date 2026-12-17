#[path = "../../common/layout.rs"]
mod layout;
use layout::{Token, joins_cjk};
#[path = "../../common/ocr.rs"]
mod ocr;

use serde_json::json;
use std::{
    io::{self, BufRead, Read, Write},
    process::ExitCode,
};
use windows::{
    Win32::Foundation::E_FAIL,
    core::{Error, Result},
};

fn error(message: &str) -> Error {
    Error::new(E_FAIL, message)
}

// Map OCR coordinates back to the original, unpadded screenshot.
fn edge(pixel: f32, pad: u32, scaled: u32, original: u32) -> u32 {
    ((pixel - pad as f32) * original as f32 / scaled as f32)
        .round()
        .clamp(0., original as f32) as u32
}

// The Chinese recognizer may emit spaces between adjacent fragments of
// one Latin word. Compare ink gaps in the original image before keeping them.
fn keep_space(left: &str, right: &str, gap: u32, height: u32) -> bool {
    if joins_cjk(left, right) {
        return false;
    }
    let ascii = |c: char| c.is_ascii_graphic();
    !left.ends_with(ascii) || !right.starts_with(ascii) || gap * 6 >= height
}

fn finish_row(rows: &mut Vec<Vec<Token>>, row: &mut Vec<Token>) {
    if row.is_empty() {
        return;
    }
    // Give punctuation the same hit area as the rest of a horizontal line.
    let top = row.iter().map(|w| w.1).min().unwrap();
    let bottom = row.iter().map(|w| w.3).max().unwrap();
    let tallest = row.iter().map(|w| w.3 - w.1).max().unwrap();
    if bottom - top <= tallest * 3 / 2 {
        for item in row.iter_mut() {
            item.1 = top;
            item.3 = bottom;
        }
    }
    rows.push(std::mem::take(row));
}

fn run() -> Result<Vec<u8>> {
    let mut input = io::stdin().lock();
    let layout = match std::env::args().nth(1).as_deref() {
        Some("--st-schema") => return Ok(include_bytes!("../settings.json").to_vec()),
        Some("--st-layout") => true,
        Some(mode @ ("--st-layout-config" | "--st-run")) => {
            let mut line = Vec::new();
            input.by_ref().take(32769).read_until(b'\n', &mut line)?;
            if !line.ends_with(b"\n") || serde_json::from_slice::<serde_json::Value>(&line).is_err()
            {
                return Err(error("配置格式无效"));
            }
            mode == "--st-layout-config"
        }
        None => false,
        _ => return Err(error("不支持此操作")),
    };
    const LIMIT: u64 = 256 * 1024 * 1024;
    let mut png = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut png)?;
    if png.len() as u64 > LIMIT {
        return Err(error("图片过大，请缩小选区"));
    }
    let value = recognize(png, layout)?;
    let bytes = serde_json::to_vec(&value).unwrap();
    if bytes.len() > if layout { 2 * 1024 * 1024 } else { 65536 } {
        return Err(error("文字太多，请缩小选区"));
    }
    Ok(bytes)
}

fn recognize(png: Vec<u8>, layout: bool) -> Result<serde_json::Value> {
    let image = ocr::decode(png)?;
    ocr::recognize(image, |result, original, scaled, padding| {
        let x = |v| edge(v, padding[0], scaled[0], original[0]);
        let y = |v| edge(v, padding[1], scaled[1], original[1]);
        let angle = result.TextAngle().and_then(|v| v.Value()).unwrap_or(0.0) as f32;
        let (sin, cos) = angle.to_radians().sin_cos();
        let cx = scaled[0] as f32 * 0.5 + padding[0] as f32;
        let cy = scaled[1] as f32 * 0.5 + padding[1] as f32;
        let lines = result.Lines()?;
        let mut rows = Vec::new();
        let mut plain = Vec::new();
        for i in 0..lines.Size()? {
            let line = lines.GetAt(i)?;
            let text = line.Text()?.to_string();
            let mut normalized = String::new();
            let mut rest = text.as_str();
            let mut row = Vec::new();
            let mut previous = None;
            let words = line.Words()?;
            for j in 0..words.Size()? {
                let word = words.GetAt(j)?;
                let rect = word.BoundingRect()?;
                // Windows reports word boxes in the deskewed image. Rotate
                // them around the bitmap center before removing the margins.
                let dx = rect.X + rect.Width / 2. - cx;
                let dy = rect.Y + rect.Height / 2. - cy;
                let mx = cx + dx * cos - dy * sin;
                let my = cy + dx * sin + dy * cos;
                let w = (rect.Width * cos.abs() + rect.Height * sin.abs()) / 2.;
                let h = (rect.Width * sin.abs() + rect.Height * cos.abs()) / 2.;
                let (left, top) = (x(mx - w), y(my - h));
                let (right, bottom) = (x(mx + w), y(my + h));
                let token = word.Text()?.to_string();
                if left >= right || top >= bottom || token.trim().is_empty() {
                    continue;
                }
                let mut space = rest.split_once(&token).is_some_and(|(before, after)| {
                    rest = after;
                    before.contains(char::is_whitespace)
                });
                if let Some((end, height)) = previous {
                    let gap = left.saturating_sub(end);
                    let height = (bottom - top).max(height);
                    if gap > 2 * height {
                        // A wide gutter separates UI labels or table columns.
                        finish_row(&mut rows, &mut row);
                        normalized.push('\n');
                        space = false;
                    } else {
                        space &= keep_space(&normalized, &token, gap, height);
                    }
                }
                previous = Some((right, bottom - top));
                if space {
                    normalized.push(' ');
                }
                normalized.push_str(&token);
                if layout {
                    row.push((left, top, right, bottom, space, token));
                }
            }
            if !layout {
                plain.push(normalized);
            }
            finish_row(&mut rows, &mut row);
        }
        Ok(if layout {
            json!({"lines":rows})
        } else {
            json!({"text":plain.join("\n")})
        })
    })
    .map_err(|_| error("识别失败，请检查 Windows OCR 语言包或缩小选区"))
}

fn main() -> ExitCode {
    let (bytes, status) = match run() {
        Ok(bytes) => (bytes, ExitCode::SUCCESS),
        Err(e) => (
            json!({"error":e.message()}).to_string().into_bytes(),
            ExitCode::FAILURE,
        ),
    };
    if io::stdout().lock().write_all(&bytes).is_err() {
        return ExitCode::FAILURE;
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_chinese_but_keep_english_spaces() {
        assert!(joins_cjk("文字", "识"));
        assert!(joins_cjk("识别", "，"));
        assert!(!joins_cjk("Hello", "world"));
    }

    #[test]
    fn spacing_tracks_visible_word_gaps() {
        assert!(!keep_space("Wi", "n", 1, 13));
        assert!(keep_space("Hello", "world", 6, 14));
        assert!(!keep_space("文字，", "支持", 8, 12));
        assert!(keep_space("Windows", "配置", 4, 13));
    }

    #[test]
    fn positions_remove_padding_and_restore_scale() {
        assert_eq!(edge(106., 16, 900, 300), 30);
        assert_eq!(edge(3., 16, 38, 38), 0);
        assert_eq!(edge(40., 16, 38, 38), 24);
        assert_eq!(edge(100., 16, 38, 38), 38);
        assert_eq!(edge(900., 0, 2000, 4000), 1800);
    }
}
