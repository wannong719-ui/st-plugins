//! One per-monitor layered surface. Zero-alpha pixels pass input to the page.
use crate::Result;
use image::RgbaImage;
use st_plugin_protocol::interactive::Region;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Area {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
    pub fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
    pub fn monitor(r: Region) -> Result<(Area, Area)> {
        let area = Self::new(r.x, r.y, r.width, r.height);
        if r.width < 24 || r.height < 48 || r.width > 16384 || r.height > 16384 {
            return Err("请框选至少 24 × 48 像素的可滚动内容");
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        unsafe {
            let m = MonitorFromRect(&area.rect(), MONITOR_DEFAULTTONULL);
            if m.is_null() || GetMonitorInfoW(m, &mut info) == 0 {
                return Err("选区不可用，请重新框选");
            }
        }
        let a = info.rcMonitor;
        if area.x < a.left || area.y < a.top || area.right() > a.right || area.bottom() > a.bottom {
            return Err("请在同一块显示器内框选滚动区域");
        }
        let screen = Self::new(a.left, a.top, a.right - a.left, a.bottom - a.top);
        if screen.w < 400
            || screen.h < 320
            || i64::from(screen.w) * i64::from(screen.h) > 40_000_000
        {
            return Err("当前屏幕尺寸不支持长截图");
        }
        Ok((screen, area))
    }
}

pub struct Dib {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
}
impl Dib {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err("无法创建绘图上下文");
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(dc, bitmap);
            if old.is_null() || bits.is_null() {
                DeleteDC(dc);
                DeleteObject(bitmap);
                return Err("无法创建像素缓冲区");
            }
            SetBkMode(dc, TRANSPARENT as _);
            Ok(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        // Top-down 32-bit DIBs are tightly packed. Finish pending GDI writes.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }
    pub fn present(&self, hwnd: HWND) -> Result<()> {
        let mode = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        let size = SIZE {
            cx: self.w,
            cy: self.h,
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
            return Err("无法更新长截图预览");
        }
        Ok(())
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct Capture {
    region: Area,
    buffer: Dib,
    last: Vec<u8>,
}
impl Capture {
    pub fn new(region: Area) -> Result<Self> {
        Ok(Self {
            region,
            buffer: Dib::new(region.w, region.h)?,
            last: Vec::new(),
        })
    }
    pub fn read(&mut self) -> Result<Option<RgbaImage>> {
        let a = self.region;
        unsafe {
            let dc = GetDC(null_mut());
            if dc.is_null() {
                return Err("无法读取屏幕");
            }
            let ok = BitBlt(self.buffer.dc, 0, 0, a.w, a.h, dc, a.x, a.y, SRCCOPY);
            ReleaseDC(null_mut(), dc);
            if ok == 0 {
                return Err("采集失败，请检查显示器");
            }
        }
        // Keep the last *observed* frame independent of the last good stitch.
        // A stationary page must never reinsert a strip immediately after undo.
        let bytes = self.buffer.bytes();
        if self.last == bytes {
            return Ok(None);
        }
        self.last.clear();
        self.last.extend_from_slice(bytes);
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(RgbaImage::from_raw(a.w as _, a.h as _, bytes.to_vec()))
    }
}
