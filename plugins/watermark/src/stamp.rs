//! Render one transparent stamp using the system font and reuse it across all tiles.
use image::RgbaImage;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::GdiPlus as gd;

type Result<T> = std::result::Result<T, &'static str>;
const EM: f32 = 64.;
const ARGB32: i32 = 0x26200a;

fn check(status: gd::Status) -> Result<()> {
    if status == gd::Ok {
        Ok(())
    } else {
        Err("无法绘制水印，请检查系统字体")
    }
}

pub(super) struct Session(usize);

impl Session {
    pub(super) fn start() -> Result<Self> {
        unsafe {
            let mut token = 0;
            check(gd::GdiplusStartup(
                &mut token,
                &gd::GdiplusStartupInput {
                    GdiplusVersion: 1,
                    SuppressExternalCodecs: 1,
                    ..Default::default()
                },
                null_mut(),
            ))?;
            Ok(Self(token))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { gd::GdiplusShutdown(self.0) }
    }
}

// The cleanup routine is paired with the GDI+ constructor at each call site.
struct Object<T>(*mut T, unsafe extern "system" fn(*mut T) -> gd::Status);
impl<T> Drop for Object<T> {
    fn drop(&mut self) {
        unsafe {
            (self.1)(self.0);
        }
    }
}

fn canvas(
    width: u32,
    height: u32,
    draw: impl FnOnce(*mut gd::GpGraphics) -> Result<()>,
) -> Result<RgbaImage> {
    let mut pixels = RgbaImage::new(width, height);
    // Both the graphics context and bitmap must be dropped before accessing the buffer.
    unsafe {
        let mut bitmap = null_mut();
        check(gd::GdipCreateBitmapFromScan0(
            width as i32,
            height as i32,
            (width * 4) as i32,
            ARGB32,
            pixels.as_mut_ptr(),
            &mut bitmap,
        ))?;
        let bitmap = Object(bitmap.cast(), gd::GdipDisposeImage);
        let mut graphics = null_mut();
        check(gd::GdipGetImageGraphicsContext(bitmap.0, &mut graphics))?;
        let graphics = Object(graphics, gd::GdipDeleteGraphics);
        check(gd::GdipSetTextRenderingHint(
            graphics.0,
            gd::TextRenderingHintAntiAlias,
        ))?;
        draw(graphics.0)?;
    }
    Ok(pixels)
}

pub fn render(
    text: &str,
    angle: f32,
    size: f32,
    max: (u32, u32),
    color: u32,
    alpha: u32,
) -> Result<RgbaImage> {
    let text = text.encode_utf16().collect::<Vec<_>>();
    unsafe {
        // Unit tests also call render directly, outside the request loop.
        #[cfg(test)]
        let _session = Session::start()?;
        let mut family = null_mut();
        if gd::GdipCreateFontFamilyFromName(
            windows_sys::w!("Microsoft YaHei UI"),
            null_mut(),
            &mut family,
        ) != gd::Ok
        {
            check(gd::GdipGetGenericFontFamilySansSerif(&mut family))?;
        }
        let family = Object(family, gd::GdipDeleteFontFamily);
        let mut font = null_mut();
        check(gd::GdipCreateFont(
            family.0,
            EM,
            gd::FontStyleBold,
            gd::UnitPixel,
            &mut font,
        ))?;
        let font = Object(font, gd::GdipDeleteFont);
        let mut bounds = gd::RectF::default();
        canvas(1, 1, |g| {
            check(gd::GdipMeasureString(
                g,
                text.as_ptr(),
                text.len() as i32,
                font.0,
                &gd::RectF::default(),
                null(),
                &mut bounds,
                null_mut(),
                null_mut(),
            ))
        })?;
        let (sin, cos) = angle.abs().to_radians().sin_cos();
        let width = bounds.Width * cos + bounds.Height * sin;
        let height = bounds.Width * sin + bounds.Height * cos;
        // Bound scratch space even for long, diagonal watermarks on very large images.
        let scale = (size / EM)
            .min(max.0.min(3072) as f32 / width)
            .min(max.1.min(3072) as f32 / height);
        if scale * EM < 6. || bounds.Width <= 0. || bounds.Height <= 0. {
            return Err("当前排版放不下水印，请缩短文字、改用水平或选择居中");
        }
        let (w, h) = (
            ((width * scale).ceil() as u32).min(max.0),
            ((height * scale).ceil() as u32).min(max.1),
        );
        let mut stamp = canvas(w, h, |g| {
            check(gd::GdipTranslateWorldTransform(
                g,
                w as f32 / 2.,
                h as f32 / 2.,
                gd::MatrixOrderPrepend,
            ))?;
            check(gd::GdipRotateWorldTransform(
                g,
                angle,
                gd::MatrixOrderPrepend,
            ))?;
            check(gd::GdipScaleWorldTransform(
                g,
                scale,
                scale,
                gd::MatrixOrderPrepend,
            ))?;
            let mut brush = null_mut();
            check(gd::GdipCreateSolidFill((alpha << 24) | color, &mut brush))?;
            let brush = Object(brush.cast(), gd::GdipDeleteBrush);
            let origin = gd::RectF {
                X: -bounds.Width / 2. - bounds.X,
                Y: -bounds.Height / 2. - bounds.Y,
                ..Default::default()
            };
            check(gd::GdipDrawString(
                g,
                text.as_ptr(),
                text.len() as i32,
                font.0,
                &origin,
                null(),
                brush.0,
            ))
        })?;
        let mut visible = false;
        for px in stamp.pixels_mut() {
            px.0.swap(0, 2); // GDI+ BGRA to straight RGBA
            visible |= px[3] != 0;
        }
        if !visible {
            return Err("水印没有可见文字，请更换内容");
        }
        Ok(stamp)
    }
}
