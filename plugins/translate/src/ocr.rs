#[path = "../../common/ocr.rs"]
mod engine;

pub fn recognize(png: Vec<u8>) -> windows::core::Result<String> {
    engine::recognize(engine::decode(png)?, |result, _, _, _| {
        let lines = result.Lines()?;
        let mut text = Vec::new();
        for i in 0..lines.Size()? {
            text.push(lines.GetAt(i)?.Text()?.to_string());
        }
        Ok(text.join("\n"))
    })
}
