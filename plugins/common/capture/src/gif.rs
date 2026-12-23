//! Adapted from ST src/recording.rs (Apache-2.0). Uses RGBA images without desktop access.
use image::{
    Delay, ImageResult, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use std::io::Write;

pub fn encoder(writer: impl Write) -> ImageResult<GifEncoder<impl Write>> {
    let mut encoder = GifEncoder::new_with_speed(writer, 20);
    encoder.set_repeat(Repeat::Infinite)?;
    Ok(encoder)
}

pub fn encode(
    encoder: &mut GifEncoder<impl Write>,
    frame: RgbaImage,
    delay_ms: u32,
) -> ImageResult<()> {
    encoder.encode_frame(image::Frame::from_parts(
        frame,
        0,
        0,
        Delay::from_numer_denom_ms(delay_ms, 1),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{AnimationDecoder, Rgba, codecs::gif::GifDecoder};
    #[test]
    fn gif_keeps_pixel_order_and_frame_delays() -> image::ImageResult<()> {
        let mut bytes = Vec::new();
        let mut encoder = encoder(&mut bytes)?;
        for rgb in [[255, 20, 0, 255], [0, 20, 255, 255]] {
            encode(&mut encoder, RgbaImage::from_pixel(8, 10, Rgba(rgb)), 200)?;
        }
        drop(encoder);
        let frames = GifDecoder::new(std::io::Cursor::new(bytes))?
            .into_frames()
            .collect_frames()?;
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].delay().numer_denom_ms(), (200, 1));
        assert_eq!(frames[1].buffer().get_pixel(0, 0).0, [0, 20, 255, 255]);
        Ok(())
    }
}
