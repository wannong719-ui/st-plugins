mod api;
mod config;

use serde_json::json;
use st_plugin_protocol::Request;
use std::process::ExitCode;
use windows::Win32::Foundation::E_FAIL;
use windows::core::{Error, Result};

fn error(message: impl AsRef<str>) -> Error {
    Error::new(E_FAIL, message.as_ref())
}

fn invoke(request: Request) -> Result<serde_json::Value> {
    let config: config::Config =
        serde_json::from_value(json!(request.settings)).map_err(|_| error("请检查翻译插件设置"))?;
    match request.kind.as_str() {
        "options" if request.field.as_deref() == Some("model") => {
            Ok(json!({"type":"options","options":api::models(&config)?}))
        }
        "test" => {
            api::translate(&config, "Hello")?;
            Ok(json!({"type":"none"}))
        }
        "input" | "text" | "detect" => {
            let text = request.value.ok_or_else(|| error("缺少文字"))?;
            let editable = request.kind == "input";
            let config = selection_config(config, editable, &text)?;
            api::text_reply(&config, &text, request.kind == "detect")
        }
        _ => Err(error("不支持此操作")),
    }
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

fn main() -> ExitCode {
    st_plugin_protocol::dispatch(
        &["text", "input", "detect", "test", "options"],
        |request, _| {
            invoke(request)
                .map(|v| (v, vec![]))
                .map_err(|e| ("INTERNAL", e.message()))
        },
    )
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
}
