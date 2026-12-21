mod api;
mod config;
mod ocr;

use serde_json::json;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;
use windows::Win32::Foundation::E_FAIL;
use windows::core::{Error, Result};

fn error(message: impl AsRef<str>) -> Error {
    Error::new(E_FAIL, message.as_ref())
}

fn invoke() -> Result<serde_json::Value> {
    let arg = std::env::args().nth(1);
    if arg.as_deref() == Some("--st-schema") {
        return serde_json::from_str(include_str!("../settings.json"))
            .map_err(|_| error("配置声明无效"));
    }
    let mut input = io::stdin().lock();
    let config = if arg.is_some() {
        let mut line = Vec::new();
        input.by_ref().take(32770).read_until(b'\n', &mut line)?;
        if line.len() > 32769 {
            return Err(error("插件配置过长"));
        }
        serde_json::from_slice::<config::Config>(&line).map_err(|_| error("请检查翻译插件设置"))?
    } else {
        config::load()?
    };
    match arg.as_deref() {
        Some("--st-options=model") => return Ok(json!({"options":api::models(&config)?})),
        Some("--st-test") => {
            api::translate(&config, "Hello")?;
            return Ok(json!({"ok":true}));
        }
        Some(mode @ ("--st-input" | "--st-text")) => {
            let mut text = String::new();
            input.take(48 * 1024 + 1).read_to_string(&mut text)?;
            let config = selection_config(config, mode == "--st-input", &text)?;
            return api::text_reply(&config, &text, mode == "--st-input");
        }
        Some("--st-run") | None => {}
        _ => return Err(error("不支持此操作")),
    }
    Ok(json!({"text":translate(config,input)?}))
}

fn selection_config(
    mut config: config::Config,
    editable: bool,
    text: &str,
) -> Result<config::Config> {
    if text.trim().is_empty() || text.contains('\0') || text.len() > 48 * 1024 {
        return Err(error("请选中有效文字，最多 48 KiB"));
    }
    if editable {
        config.source.clear();
        config.target = if config.input_target.is_empty() {
            "英语".into()
        } else {
            std::mem::take(&mut config.input_target)
        };
    }
    Ok(config)
}

fn translate(config: config::Config, input: impl Read) -> Result<String> {
    const MAX_PNG: u64 = 256 * 1024 * 1024;
    let mut png = Vec::new();
    input.take(MAX_PNG + 1).read_to_end(&mut png)?;
    if png.len() as u64 > MAX_PNG {
        return Err(error("图片过大，请缩小选区"));
    }
    let text = ocr::recognize(png).map_err(|_| error("无法识别图片，请检查 Windows OCR 语言包"))?;
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let translated = api::translate(&config, &text)?;
    if config.show_original == "true" {
        Ok(format!(
            "译文\r\n{translated}\r\n\r\n原文\r\n{}",
            text.replace('\n', "\r\n")
        ))
    } else {
        Ok(translated)
    }
}

fn response(result: Result<serde_json::Value>) -> (Vec<u8>, ExitCode) {
    let err = match result {
        Ok(text) => {
            let bytes = serde_json::to_vec(&text).unwrap();
            if bytes.len() <= 65536 {
                return (bytes, ExitCode::SUCCESS);
            }
            error("译文过长，请缩小选区")
        }
        Err(e) => e,
    };
    let message = err.message();
    (
        serde_json::to_vec(&json!({"error": message})).unwrap(),
        ExitCode::FAILURE,
    )
}

fn main() -> ExitCode {
    let (bytes, status) = response(invoke());
    if io::stdout().write_all(&bytes).is_err() {
        return ExitCode::FAILURE;
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_languages_are_independent_and_compatible_with_saved_settings() {
        let config = || {
            serde_json::from_value::<config::Config>(json!({
                "source":"日语", "target":"简体中文", "model":"example", "api_key":"", "base_url":""
            }))
            .unwrap()
        };
        let input = selection_config(config(), true, "你好").unwrap();
        assert_eq!(input.target, "英语");
        assert!(input.source.is_empty());
        let mut custom = config();
        custom.input_target = "法语".into();
        assert_eq!(
            selection_config(custom, true, "你好").unwrap().target,
            "法语"
        );
        let read = selection_config(config(), false, "text").unwrap();
        assert_eq!(read.target, "简体中文");
        assert_eq!(read.source, "日语");
        for invalid in ["  ", "a\0b", &"x".repeat(48 * 1024 + 1)] {
            assert!(selection_config(config(), true, invalid).is_err());
        }
    }

    #[test]
    fn output_limit_counts_json_escapes() {
        assert_eq!(
            response(Ok(json!({"text":"\n".repeat(33000)}))).1,
            ExitCode::FAILURE
        );
        assert_eq!(response(Ok(json!({"text":""}))).0, br#"{"text":""}"#);
    }
}
