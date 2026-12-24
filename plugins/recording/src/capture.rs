//! Reuse a cropped staging texture on a single unrotated DXGI output.
//! Spanning/rotated regions use a top-down GDI DIB in virtual desktop coordinates.
use crate::{Area, Failure};
use std::ptr::null_mut;
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

struct Duplication {
    output: IDXGIOutputDuplication,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    crop: D3D11_BOX,
    first: bool,
}

impl Duplication {
    fn open(area: Area) -> Result<Option<Self>> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            for index in 0.. {
                let adapter = match factory.EnumAdapters1(index) {
                    Ok(a) => a,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => return Err(e),
                };
                for i in 0.. {
                    let output = match adapter.EnumOutputs(i) {
                        Ok(o) => o,
                        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                        Err(e) => return Err(e),
                    };
                    let desc = output.GetDesc()?;
                    let b = desc.DesktopCoordinates;
                    if !desc.AttachedToDesktop.as_bool()
                        || !matches!(
                            desc.Rotation,
                            DXGI_MODE_ROTATION_IDENTITY | DXGI_MODE_ROTATION_UNSPECIFIED
                        )
                        || area.x < b.left
                        || area.y < b.top
                        || area.right() > b.right
                        || area.bottom() > b.bottom
                    {
                        continue;
                    }
                    let (mut device, mut context) = (None, None);
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )?;
                    let device = device.unwrap();
                    let output = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
                    let texture = D3D11_TEXTURE2D_DESC {
                        Width: area.w as u32,
                        Height: area.h as u32,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    };
                    let mut staging = None;
                    device.CreateTexture2D(&texture, None, Some(&mut staging))?;
                    let crop = D3D11_BOX {
                        left: (area.x - b.left) as u32,
                        top: (area.y - b.top) as u32,
                        front: 0,
                        right: (area.right() - b.left) as u32,
                        bottom: (area.bottom() - b.top) as u32,
                        back: 1,
                    };
                    return Ok(Some(Self {
                        output,
                        context: context.unwrap(),
                        staging: staging.unwrap(),
                        crop,
                        first: true,
                    }));
                }
            }
        }
        Ok(None)
    }

    fn read(&mut self, dst: &mut [u8]) -> Result<()> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match self.output.AcquireNextFrame(
                if self.first { 500 } else { 0 },
                &mut info,
                &mut resource,
            ) {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT && !self.first => return Ok(()),
                result => result?,
            }
            let copied = (|| {
                if info.LastPresentTime == 0 {
                    return if self.first {
                        Err(windows::core::Error::from_hresult(DXGI_ERROR_WAIT_TIMEOUT))
                    } else {
                        Ok(false)
                    };
                }
                let src: ID3D11Texture2D = resource
                    .as_ref()
                    .ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?
                    .cast()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut desc);
                if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                    || desc.Width < self.crop.right
                    || desc.Height < self.crop.bottom
                {
                    return Err(windows::core::Error::from_hresult(E_FAIL));
                }
                self.context.CopySubresourceRegion(
                    &self.staging,
                    0,
                    0,
                    0,
                    0,
                    &src,
                    0,
                    Some(&self.crop),
                );
                Ok(true)
            })();
            self.output.ReleaseFrame()?;
            if !copied? {
                return Ok(());
            }
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let row_size = (self.crop.right - self.crop.left) as usize * 4;
            for (i, row) in dst.chunks_exact_mut(row_size).enumerate() {
                let ptr = map.pData.cast::<u8>().add(i * map.RowPitch as usize);
                std::ptr::copy_nonoverlapping(ptr, row.as_mut_ptr(), row_size);
            }
            self.context.Unmap(&self.staging, 0);
            self.first = false;
            Ok(())
        }
    }
}

pub struct Desktop {
    area: Area,
    dxgi: Option<Duplication>,
    cache: Vec<u8>,
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
}
impl Desktop {
    pub fn open(area: Area) -> Failure<Self> {
        let dxgi = match Duplication::open(area) {
            Ok(d) => d,
            Err(e)
                if matches!(
                    e.code(),
                    DXGI_ERROR_UNSUPPORTED
                        | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE
                        | windows::Win32::Foundation::E_NOINTERFACE
                ) =>
            {
                None
            }
            Err(_) => return Err("无法启动屏幕采集，请检查显示器状态和录屏权限"),
        };
        unsafe {
            let mut result = Self {
                area,
                dxgi,
                cache: vec![0; area.bytes()],
                screen: GetDC(null_mut()),
                dc: null_mut(),
                bitmap: null_mut(),
                previous: null_mut(),
                bits: null_mut(),
            };
            if result.screen.is_null() {
                return Err("无法读取桌面");
            }
            result.dc = CreateCompatibleDC(result.screen);
            let info = bitmap(area.w, area.h);
            let mut bits = null_mut();
            result.bitmap = CreateDIBSection(
                result.screen,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            if result.dc.is_null() || result.bitmap.is_null() || bits.is_null() {
                return Err("无法分配录制画面，请缩小选区");
            }
            result.bits = bits.cast();
            result.previous = SelectObject(result.dc, result.bitmap);
            if result.previous.is_null() {
                return Err("创建录制画面失败");
            }
            Ok(result)
        }
    }
    pub fn frame(&mut self, cursor: bool) -> Failure<&[u8]> {
        let a = self.area;
        if let Some(d) = &mut self.dxgi {
            match d.read(&mut self.cache) {
                Ok(()) => unsafe {
                    std::ptr::copy_nonoverlapping(self.cache.as_ptr(), self.bits, a.bytes())
                },
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => self.dxgi = None,
                Err(_) => return Err("显示设备发生变化，屏幕采集已中断"),
            }
        }
        unsafe {
            if self.dxgi.is_none()
                && BitBlt(
                    self.dc,
                    0,
                    0,
                    a.w,
                    a.h,
                    self.screen,
                    a.x,
                    a.y,
                    SRCCOPY | CAPTUREBLT,
                ) == 0
            {
                return Err("无法读取所选屏幕区域");
            }
            if cursor {
                self.draw_cursor();
            }
            GdiFlush();
            Ok(std::slice::from_raw_parts(self.bits, a.bytes()))
        }
    }

    fn draw_cursor(&self) {
        unsafe {
            let mut c = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            let mut icon = ICONINFO::default();
            if GetCursorInfo(&mut c) == 0
                || c.flags != CURSOR_SHOWING
                || GetIconInfo(c.hCursor, &mut icon) == 0
            {
                return;
            }
            let x = c.ptScreenPos.x - self.area.x - icon.xHotspot as i32;
            let y = c.ptScreenPos.y - self.area.y - icon.yHotspot as i32;
            DrawIconEx(self.dc, x, y, c.hCursor, 0, 0, 0, null_mut(), DI_NORMAL);
            DeleteObject(icon.hbmMask);
            if !icon.hbmColor.is_null() {
                DeleteObject(icon.hbmColor);
            }
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.screen.is_null() {
                ReleaseDC(null_mut(), self.screen);
            }
        }
    }
}

pub fn bitmap(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}
