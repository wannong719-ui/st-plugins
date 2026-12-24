//! Double-buffered toolbar drawing. Logical sizes use 96 DPI.
use crate::Failure;
use std::ptr::{null, null_mut};
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows_sys::{
    Win32::{Foundation::*, Graphics::Gdi::*},
    core::w,
};
// Match ST's screenshot toolbar (src/toolbar.rs).
pub const BAR: u32 = 0x1f1f21;
pub const ICON: u32 = 0xc7c7cb;
pub const MUTED: u32 = 0x9b9ba1;
pub const DISABLED: u32 = 0x6b6b6f;
pub const ACCENT: u32 = 0x09cf85;
pub const ACTIVE: u32 = 0x183f33;
pub const RED: u32 = 0xf8585a;
pub const AMBER: u32 = 0xffbe55;
pub const TEXT: u32 = 0xf6f6f7;
pub const HOVER: u32 = 0x2d2d2f;
pub const PRESSED: u32 = 0x3c3c3f;
pub const DIVIDER: u32 = 0x37373a;
pub const ROW: i32 = 38;
pub const STEP: i32 = 34;
pub fn rgb(c: u32) -> u32 {
    (c & 0xff) << 16 | (c & 0xff00) | (c >> 16)
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn blend(bg: u32, fg: u32, alpha: u32) -> u32 {
    let channel = |shift: u32| {
        let b = (bg >> shift) & 255;
        let f = (fg >> shift) & 255;
        ((b * (255 - alpha) + f * alpha + 127) / 255) << shift
    };
    channel(0) | channel(8) | channel(16)
}

// Compute one quadrant and mirror it to keep opposing corners identical.
// Sample only the pixels that the circular arc actually crosses.
fn corners(pixels: &mut [u32], stride: i32, r: RECT, radius: i32, mix: impl Fn(u32, u32) -> u32) {
    let rr = radius * radius;
    for y in 0..radius {
        for x in 0..radius {
            let (u, v) = (radius - x, radius - y);
            let a = if u * u + v * v <= rr {
                255
            } else if (u - 1) * (u - 1) + (v - 1) * (v - 1) >= rr {
                0
            } else {
                let mut covered = 0;
                for i in 0..8 {
                    for j in 0..8 {
                        let dx = u * 16 - (2 * i + 1);
                        let dy = v * 16 - (2 * j + 1);
                        covered += u32::from(dx * dx + dy * dy <= rr * 256);
                    }
                }
                (covered * 255 + 32) / 64
            };
            for py in [r.top + y, r.bottom - 1 - y] {
                for px in [r.left + x, r.right - 1 - x] {
                    let p = &mut pixels[(py * stride + px) as usize];
                    *p = mix(*p, a);
                }
            }
        }
    }
}

pub struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u32,
    original: HGDIOBJ,
    scale: f32,
    width: i32,
    height: i32,
}

impl Surface {
    pub fn new(width: i32, height: i32, scale: f32) -> Failure<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err("无法创建录屏绘图上下文");
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &crate::capture::bitmap(width, height),
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            let original = SelectObject(dc, bitmap);
            if bits.is_null() || original.is_null() {
                DeleteDC(dc);
                DeleteObject(bitmap);
                return Err("无法创建录屏绘图缓冲区");
            }
            SetBkMode(dc, TRANSPARENT as i32);
            Ok(Self {
                dc,
                bitmap,
                original,
                bits: bits.cast(),
                scale,
                width,
                height,
            })
        }
    }

    // A top-down 32-bit DIB has no row padding. Finish all pending GDI writes
    // before accessing its pixels, and never call GDI during the borrow.
    fn pixels(&self, update: impl FnOnce(&mut [u32])) {
        unsafe {
            GdiFlush();
            update(std::slice::from_raw_parts_mut(
                self.bits,
                self.width as usize * self.height as usize,
            ));
        }
    }

    // GDI doesn't maintain alpha. Rebuild it after each paint, then pass
    // premultiplied pixels directly to Windows, including the gap between rows.
    fn prepare_layer(&self, radius: i32, split: bool) {
        let (w, h) = (self.width, self.height);
        let row = if split { self.px(ROW) } else { h };
        let edge = self.px(radius);
        self.pixels(|pixels| {
            for pixel in pixels.iter_mut() {
                *pixel |= 0xff000000;
            }
            let mut round = |top| {
                corners(pixels, w, rect(0, top, w, row), edge, |pixel, coverage| {
                    (coverage << 24) | blend(0, pixel, coverage)
                })
            };
            round(0);
            if split {
                round(h - row);
                pixels[(w * row) as usize..(w * (h - row)) as usize].fill(0);
            }
        });
    }
    pub fn present(&self, hwnd: HWND, radius: i32, split: bool) -> Failure<()> {
        self.present_alpha(hwnd, radius, split, 255)
    }
    pub fn present_alpha(&self, hwnd: HWND, radius: i32, split: bool, opacity: u8) -> Failure<()> {
        self.prepare_layer(radius, split);
        let mode = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        if unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                null(),
                &size,
                self.dc,
                &POINT::default(),
                0,
                &mode,
                ULW_ALPHA,
            )
        } == 0
        {
            return Err("无法绘制录屏控制栏");
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn snapshot(&self, name: &str, layered: bool) {
        let mut rgb = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        self.pixels(|pixels| {
            for &p in pixels.iter() {
                let white = if layered { 255 - (p >> 24) } else { 0 };
                for channel in [16, 8, 0] {
                    rgb.push((((p >> channel) & 255) + white) as u8);
                }
            }
        });
        std::fs::write(format!("target/bar-{name}.ppm"), rgb).unwrap();
    }

    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    pub fn blit(&self, dc: HDC) {
        unsafe {
            BitBlt(dc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
        }
    }
    pub fn fill(&self, r: RECT, radius: i32, color: u32) {
        let w = self.width;
        let radius = self
            .px(radius)
            .min((r.right - r.left) / 2)
            .min((r.bottom - r.top) / 2);
        if radius <= 0 {
            unsafe {
                let brush = CreateSolidBrush(rgb(color));
                FillRect(self.dc, &r, brush);
                DeleteObject(brush);
            }
            return;
        }
        self.pixels(|pixels| {
            // Paint the middle and sides, leaving the original background
            // underneath the four corner squares for coverage blending.
            for y in r.top..r.bottom {
                let inset = if y < r.top + radius || y >= r.bottom - radius {
                    radius
                } else {
                    0
                };
                let start = (y * w + r.left + inset) as usize;
                let end = (y * w + r.right - inset) as usize;
                pixels[start..end].fill(color);
            }
            corners(pixels, w, r, radius, |original, a| {
                blend(original, color, a)
            });
        });
    }
    pub fn logo(&self, x: i32, y: i32, size: i32) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx};
        let n = self.px(size);
        unsafe {
            DrawIconEx(
                self.dc,
                self.px(x),
                self.px(y),
                crate::window::logo(n),
                n,
                n,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
    }
    pub fn label(&self, r: RECT, text: &str, size: i32, color: u32, weight: i32) {
        self.draw(r, text, size, color, weight, Some(DT_CENTER));
    }
    pub fn icon(&self, r: RECT, text: &str, size: i32, color: u32) {
        self.draw(r, text, size, color, 400, None);
    }
    pub fn left(&self, r: RECT, text: &str, size: i32, color: u32, weight: i32) {
        self.draw(r, text, size, color, weight, Some(DT_LEFT));
    }
    fn draw(
        &self,
        mut r: RECT,
        text: &str,
        size: i32,
        color: u32,
        weight: i32,
        align: Option<u32>,
    ) {
        unsafe {
            let font = CreateFontW(
                -self.px(size),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                if align.is_none() {
                    w!("Segoe MDL2 Assets")
                } else {
                    w!("Microsoft YaHei UI")
                },
            );
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, rgb(color));
            let s: Vec<_> = text.encode_utf16().collect();
            DrawTextW(
                self.dc,
                s.as_ptr(),
                s.len() as i32,
                &mut r,
                align.unwrap_or(DT_CENTER)
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | DT_NOPREFIX
                    | DT_END_ELLIPSIS,
            );
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

// Draw the same 0.875-scale line icons as the F1 bar on the plugin's memory DC.
use windows_sys::Win32::Graphics::GdiPlus as gp;
pub struct Drawing(usize);
impl Drawing {
    pub fn start() -> crate::Failure<Self> {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        if unsafe { gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut()) } != gp::Ok {
            return Err("无法初始化录制图标");
        }
        Ok(Self(token))
    }
}
impl Drop for Drawing {
    fn drop(&mut self) {
        unsafe {
            gp::GdiplusShutdown(self.0);
        }
    }
}

pub enum Symbol {
    Speaker(bool),
    Mic(bool),
    Cursor,
    Timer,
    Record,
    Dot,
    Play,
    Pause,
    Copy,
    Camera,
    Maximize(bool),
    Minimize,
    Save,
    Close,
}
impl Surface {
    pub fn symbol(&self, r: RECT, symbol: Symbol, color: u32) {
        use gp::*;
        use std::ptr::null_mut;
        let mut g = null_mut();
        let mut pen = null_mut();
        let argb = 0xff000000 | color;
        unsafe {
            if GdipCreateFromHDC(self.dc, &mut g) != gp::Ok {
                return;
            }
            if GdipCreatePen1(argb, 1.8, UnitWorld, &mut pen) != gp::Ok {
                GdipDeleteGraphics(g);
                return;
            }
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            let scale = self.scale * 0.875;
            GdipTranslateWorldTransform(
                g,
                (r.left + r.right) as f32 * 0.5 - 0.5,
                (r.top + r.bottom) as f32 * 0.5 - 0.5,
                MatrixOrderPrepend,
            );
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
            let line = |x, y, xx, yy| {
                GdipDrawLine(g, pen, x, y, xx, yy);
            };
            let path = |pts: &[(f32, f32)]| {
                for p in pts.windows(2) {
                    line(p[0].0, p[0].1, p[1].0, p[1].1);
                }
            };
            match symbol {
                Symbol::Cursor => path(&[
                    (-7., -8.),
                    (-7., 6.),
                    (-3., 3.),
                    (1., 8.),
                    (3., 7.),
                    (0., 1.),
                    (6., 1.),
                    (-7., -8.),
                ]),
                Symbol::Close => {
                    line(-6., -6., 6., 6.);
                    line(-6., 6., 6., -6.);
                }
                Symbol::Copy => {
                    path(&[
                        (-4., -2.),
                        (-4., 8.),
                        (7., 8.),
                        (7., -3.),
                        (-4., -3.),
                        (-4., -2.),
                    ]);
                    path(&[(-7.5, 4.), (-7.5, -7.), (3.5, -7.)]);
                }
                Symbol::Camera => {
                    path(&[
                        (-9., -4.),
                        (-5., -4.),
                        (-3., -7.),
                        (3., -7.),
                        (5., -4.),
                        (9., -4.),
                        (9., 7.),
                        (-9., 7.),
                        (-9., -4.),
                    ]);
                    GdipDrawEllipse(g, pen, -3.5, -2.5, 7., 7.);
                }
                Symbol::Minimize => line(-6., 0., 6., 0.),
                Symbol::Maximize(restore) => {
                    let n = if restore { 4. } else { 7. };
                    GdipDrawRectangle(g, pen, -7., -n, 7. + n, 7. + n);
                    if restore {
                        path(&[(-4., -7.), (7., -7.), (7., 4.)]);
                    }
                }
                Symbol::Save => {
                    path(&[(-7., -1.), (-7., 7.), (7., 7.), (7., -1.)]);
                    line(0., -8., 0., 3.);
                    path(&[(-3.5, -0.5), (0., 3.), (3.5, -0.5)]);
                }
                Symbol::Play => path(&[(-5., -7.), (7., 0.), (-5., 7.), (-5., -7.)]),
                Symbol::Pause => {
                    GdipSetPenWidth(pen, 2.5);
                    for x in [-3.5, 3.5] {
                        line(x, -6., x, 6.);
                    }
                }
                Symbol::Timer => {
                    GdipDrawEllipse(g, pen, -7., -5.6, 14., 14.);
                    line(-2., -8.5, 2., -8.5);
                    line(5., -4., 7., -6.);
                    path(&[(0., -2.5), (0., 1.5), (3., 3.)]);
                }
                Symbol::Mic(on) => {
                    GdipDrawArc(g, pen, -3., -9., 6., 6., 180., 180.);
                    GdipDrawArc(g, pen, -3., -1., 6., 6., 0., 180.);
                    for x in [-3., 3.] {
                        line(x, -6., x, -1.);
                    }
                    GdipDrawArc(g, pen, -6., -7., 12., 12., 0., 180.);
                    line(0., 5., 0., 8.);
                    line(-3., 8., 3., 8.);
                    if !on {
                        GdipSetPenColor(pen, 0xff000000 | BAR);
                        GdipSetPenWidth(pen, 3.5);
                        line(-8., -7., 8., 7.);
                        GdipSetPenColor(pen, argb);
                        GdipSetPenWidth(pen, 1.8);
                        line(-8., -7., 8., 7.);
                    }
                }
                Symbol::Speaker(on) => {
                    path(&[
                        (-9., -3.),
                        (-5., -3.),
                        (-1., -7.),
                        (-1., 7.),
                        (-5., 3.),
                        (-9., 3.),
                        (-9., -3.),
                    ]);
                    if on {
                        GdipDrawArc(g, pen, -4., -5., 9., 10., -48., 96.);
                        GdipDrawArc(g, pen, -7., -9., 16., 18., -45., 90.);
                    } else {
                        line(3., -2.5, 8., 2.5);
                        line(3., 2.5, 8., -2.5);
                    }
                }
                Symbol::Record | Symbol::Dot => {
                    if matches!(symbol, Symbol::Record) {
                        GdipDrawEllipse(g, pen, -9., -9., 18., 18.);
                    }
                    let mut brush = null_mut();
                    if GdipCreateSolidFill(argb, &mut brush) == gp::Ok {
                        GdipFillEllipse(g, brush.cast(), -5., -5., 10., 10.);
                        GdipDeleteBrush(brush.cast());
                    }
                }
            }
            GdipDeletePen(pen);
            GdipDeleteGraphics(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_corners_preserve_the_background_at_each_scale() -> Failure<()> {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let width = (352.0 * scale).round() as i32;
            let height = (80.0 * scale).round() as i32;
            let s = Surface::new(width, height, scale)?;
            let button = s.rect(25, 5, 42, 28);
            let row = s.px(ROW);
            s.fill(s.rect(0, 0, 352, 80), 0, BAR);
            s.fill(button, 5, ACTIVE);
            s.prepare_layer(8, true);
            s.pixels(|pixels| {
                let pixel = |x: i32, y: i32| pixels[(y * width + x) as usize];
                let bar = 0xff000000 | BAR;
                let active = 0xff000000 | ACTIVE;
                assert_eq!(pixel(0, 0), 0);
                assert_eq!(pixel(width / 2, 0), bar);
                assert_eq!(pixel(button.left, button.top), bar);
                assert_eq!(pixel(button.left + 12, button.top), active);
                assert!((0..s.px(5)).any(|x| {
                    let color = pixel(button.left + x, button.top);
                    color != bar && color != active
                }));
                assert!((0..s.px(8)).any(|x| (1..255).contains(&(pixel(x, 0) >> 24))));
                for y in 0..s.px(8) {
                    for x in 0..s.px(8) {
                        let p = pixel(x, y);
                        assert_eq!(p, pixel(width - 1 - x, y));
                        assert_eq!(p, pixel(x, row - 1 - y));
                        assert_eq!(p, pixel(width - 1 - x, height - 1 - y));
                        for shift in [0, 8, 16] {
                            assert!(((p >> shift) & 255) <= (p >> 24));
                        }
                    }
                }
                assert!(
                    pixels[(row * width) as usize..((height - row) * width) as usize]
                        .iter()
                        .all(|&p| p == 0)
                );
            });
        }
        Ok(())
    }
}
