use image::{GrayImage, Luma};
#[path = "screen.rs"]
mod screen;
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::Result,
};

// Windows OCR can miss a single line when the crop leaves little room
// around the glyphs. Extend the background without resampling the text.
fn pad_narrow_crop(gray: GrayImage, max: u32, original: [u32; 2]) -> GrayImage {
    let (width, height) = gray.dimensions();
    if original[0].min(original[1]) >= 96 && width.min(height) >= 96 {
        return gray;
    }
    let x = 16.min((max - width) / 2);
    let y = 16.min((max - height) / 2);
    let mut corners = [
        gray[(0, 0)][0],
        gray[(width - 1, 0)][0],
        gray[(0, height - 1)][0],
        gray[(width - 1, height - 1)][0],
    ];
    corners.sort_unstable();
    let background = Luma([corners[1].midpoint(corners[2])]);
    let mut padded = GrayImage::from_pixel(width + x * 2, height + y * 2, background);
    image::imageops::replace(&mut padded, &gray, x.into(), y.into());
    padded
}

#[path = "png.rs"]
mod png;

pub fn decode(png: Vec<u8>) -> Result<image::DynamicImage> {
    png::decode(png).map_err(|_| crate::error("PNG 图片无效"))
}

pub fn recognize<T>(
    image: image::DynamicImage,
    read: impl FnOnce(&windows::Media::Ocr::OcrResult, [u32; 2], [u32; 2], [u32; 2]) -> Result<T>,
) -> Result<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let max = OcrEngine::MaxImageDimension()?;
    let original = [image.width(), image.height()];
    let gray = screen::prepare(image, max);
    let resized = [gray.width(), gray.height()];
    let gray = pad_narrow_crop(gray, max, original);
    let buffer = CryptographicBuffer::CreateFromByteArray(gray.as_raw())?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        gray.width() as i32,
        gray.height() as i32,
    )?;
    let padding = [
        (gray.width() - resized[0]) / 2,
        (gray.height() - resized[1]) / 2,
    ];
    read(
        &engine.RecognizeAsync(&bitmap)?.join()?,
        original,
        resized,
        padding,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_gets_background_margin_without_changing_text() {
        for background in [36, 255] {
            let mut crop = GrayImage::from_pixel(531, 38, Luma([background]));
            crop[(0, 0)] = Luma([180]);
            crop[(245, 25)] = Luma([128]);
            let padded = pad_narrow_crop(crop.clone(), 4096, [531, 38]);
            assert_eq!(padded.dimensions(), (563, 70));
            assert_eq!(padded[(0, 0)], Luma([background]));
            assert_eq!(
                image::imageops::crop_imm(&padded, 16, 16, 531, 38).to_image(),
                crop
            );
        }
    }

    #[test]
    fn padding_respects_ocr_limit_and_leaves_large_images_alone() {
        for (width, height) in [(4096, 38), (38, 4096)] {
            let padded = pad_narrow_crop(GrayImage::new(width, height), 4096, [width, height]);
            assert_eq!(padded.width().max(padded.height()), 4096);
            assert_eq!(padded.width().min(padded.height()), 70);
        }
        let full = GrayImage::new(800, 600);
        assert_eq!(pad_narrow_crop(full.clone(), 4096, [800, 600]), full);
    }
}
