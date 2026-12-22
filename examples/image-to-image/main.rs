use image::ImageFormat;
use serde_json::json;
use st_plugin_examples::{decode_png, progress, run};
use std::{io::Cursor, process::ExitCode};

fn main() -> ExitCode {
    run("image", |request, body| {
        let axis = match request.settings.get("axis").map(String::as_str) {
            Some("水平") => true,
            Some("垂直") => false,
            _ => return Err("INVALID_CONFIG"),
        };
        let image = decode_png(body)?;
        progress(50)?;
        let flipped = if axis { image.fliph() } else { image.flipv() };
        drop(image);
        let mut output = Cursor::new(Vec::new());
        flipped
            .write_to(&mut output, ImageFormat::Png)
            .map_err(|_| "INTERNAL")?;
        Ok((
            json!({"type":"image","mime":"image/png"}),
            output.into_inner(),
        ))
    })
}
