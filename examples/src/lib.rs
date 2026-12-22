//! Example helpers. The same one-shot codec is used by the official plugins.
pub use st_plugin_protocol::{Reply, Request, Result, progress, run};
use std::io::Cursor;

pub fn decode_png(body: Vec<u8>) -> Result<image::DynamicImage> {
    let mut reader = image::ImageReader::with_format(Cursor::new(body), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|_| "INVALID_INPUT")
}
