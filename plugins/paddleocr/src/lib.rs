#[path = "../../common/layout.rs"]
mod layout;
use layout::{Token, joins_cjk};
mod paddle;
#[path = "../../common/png.rs"]
mod png;
use serde_json::json;
use std::process::ExitCode;

fn recognize(
    models: &Models,
    bytes: Vec<u8>,
    layout: bool,
) -> Result<serde_json::Value, &'static str> {
    let image = png::decode(bytes).map_err(|_| "PNG 图片无效")?;
    let rows = paddle::recognize(models, image)
        .map_err(|_| "PaddleOCR 识别失败，请缩小选区或开启系统回退")?;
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
        json!(text)
    };
    Ok(result)
}

pub struct Models {
    pub budget: std::time::Duration,
    pub detector: &'static [u8],
    pub recognizer: &'static [u8],
}

pub fn run(models: Models) -> ExitCode {
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--licenses")])
    {
        println!(
            "{}\n{}",
            include_str!("../LICENSE"),
            include_str!("../THIRD-PARTY-NOTICES.txt")
        );
        return ExitCode::SUCCESS;
    }
    st_plugin_protocol::dispatch(&["image", "layout"], |request, png| {
        let layout = request.kind == "layout";
        let value = recognize(&models, png, layout).map_err(|e| ("INTERNAL", e.into()))?;
        st_plugin_protocol::recognition(value, layout)
            .map_err(|code| (code, "文字太多，请缩小选区".into()))
    })
}
