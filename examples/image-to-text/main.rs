use serde_json::json;
use st_plugin_examples::{decode_png, run};
use std::process::ExitCode;

fn main() -> ExitCode {
    run("image", |_, body| {
        let image = decode_png(body)?;
        let size = format!("{} × {}", image.width(), image.height());
        Ok((json!({"type":"text","value":size}), vec![]))
    })
}
