//! Offline protocol examples. These fixed responses do not perform OCR or translation.
use serde_json::json;
use st_plugin_protocol::{dispatch, recognition};
use std::process::ExitCode;

fn main() -> ExitCode {
    dispatch(
        &[
            "image", "layout", "text", "input", "detect", "test", "options",
        ],
        |r, _| {
            let reply = match r.kind.as_str() {
                "image" => return recognition(json!("ST"), false).map_err(|e| (e, e.into())),
                "layout" => {
                    return recognition(json!({"lines":[[[0,0,1,1,false,"ST"]]]}), true)
                        .map_err(|e| (e, e.into()));
                }
                "test" => json!({"type":"none"}),
                "options" => json!({"type":"options","options":["offline"]}),
                "detect" => json!({"type":"text","value":"演示","detected_source":"英语"}),
                _ => {
                    json!({"type":"text","value":format!("{} {}",r.kind,r.value.unwrap_or_default())})
                }
            };
            Ok((reply, vec![]))
        },
    )
}
