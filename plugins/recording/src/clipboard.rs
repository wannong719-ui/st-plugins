//! Standard Explorer file drops and opaque, bottom-up 32-bit DIBs.
use crate::{Area, Failure};
use std::{
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_DIB, CF_HDROP},
    },
    UI::Shell::DROPFILES,
};

fn cache() -> PathBuf {
    std::env::temp_dir().join("ST-Recording-Clipboard")
}
pub fn cleanup() {
    let Ok(files) = fs::read_dir(cache()) else {
        return;
    };
    for file in files.flatten() {
        let path = file.path();
        if file.file_name().to_string_lossy().starts_with("ST-")
            && matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("gif" | "mp4")
            )
            && file.file_type().is_ok_and(|t| t.is_file())
            && file.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
                t.elapsed()
                    .is_ok_and(|age| age > Duration::from_secs(86400))
            })
        {
            let _ = fs::remove_file(path);
        }
    }
}

// The clipboard contains a path, not the file bytes. Keep a separate copy
// after the recording session (and its private temporary directory) exits.
pub fn stage(source: &Path, ext: &str) -> io::Result<tempfile::TempPath> {
    let dir = cache();
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::Builder::new()
        .prefix("ST-")
        .suffix(&format!(".{ext}"))
        .tempfile_in(dir)?;
    io::copy(&mut fs::File::open(source)?, &mut file)?;
    Ok(file.into_temp_path())
}

fn drop_bytes(path: &Path) -> Vec<u8> {
    // DROPFILES consists of five 32-bit fields, followed by a double-NUL list.
    let mut data = Vec::new();
    for value in [size_of::<DROPFILES>() as u32, 0, 0, 0, 1] {
        data.extend(value.to_le_bytes());
    }
    for ch in path.as_os_str().encode_wide().chain([0, 0]) {
        data.extend(ch.to_le_bytes());
    }
    data
}
pub fn file(hwnd: HWND, path: tempfile::TempPath) -> Failure<()> {
    let path = path.keep().map_err(|_| "无法保留文件副本")?;
    let result = publish(hwnd, CF_HDROP, &drop_bytes(&path));
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn dib(area: Area, bgra: &[u8]) -> Failure<Vec<u8>> {
    if bgra.len() != area.bytes() {
        return Err("帧尺寸无效");
    }
    let mut data = Vec::with_capacity(40 + bgra.len());
    for value in [
        40,
        area.w,
        area.h,
        1 | (32 << 16),
        0,
        area.bytes() as i32,
        0,
        0,
        0,
        0,
    ] {
        data.extend(value.to_le_bytes());
    }
    for row in bgra.rchunks_exact(area.w as usize * 4) {
        data.extend_from_slice(row);
    }
    Ok(data)
}
pub fn image(hwnd: HWND, area: Area, bgra: &[u8]) -> Failure<()> {
    publish(hwnd, CF_DIB, &dib(area, bgra)?)
}

fn publish(hwnd: HWND, format: u16, data: &[u8]) -> Failure<()> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if mem.is_null() {
            return Err("剪贴板内存不足");
        }
        let dst = GlobalLock(mem);
        if dst.is_null() {
            GlobalFree(mem);
            return Err("无法写入剪贴板");
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), dst.cast(), data.len());
        GlobalUnlock(mem);
        for _ in 0..8 {
            if OpenClipboard(hwnd) != 0 {
                let ok = EmptyClipboard() != 0 && !SetClipboardData(format.into(), mem).is_null();
                CloseClipboard();
                if ok {
                    return Ok(());
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        GlobalFree(mem);
        Err("剪贴板忙，请重试")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_recognizes_unicode_path_and_bitmap_rows_are_bottom_up() {
        use windows_sys::Win32::UI::Shell::DragQueryFileW;
        let path = Path::new(r"C:\测试\录屏.mp4");
        let data = drop_bytes(path);
        assert_eq!(&data[data.len() - 4..], &[0; 4]);
        // Test the exact payload using Explorer's API without replacing the
        // user's clipboard.
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
            assert!(!mem.is_null());
            let ptr = GlobalLock(mem).cast::<u8>();
            assert!(!ptr.is_null());
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            GlobalUnlock(mem);
            assert_eq!(DragQueryFileW(mem, u32::MAX, std::ptr::null_mut(), 0), 1);
            let mut actual = [0u16; 256];
            let n = DragQueryFileW(mem, 0, actual.as_mut_ptr(), actual.len() as u32);
            GlobalFree(mem);
            assert_eq!(
                String::from_utf16(&actual[..n as usize]).unwrap(),
                path.to_str().unwrap()
            );
        }
        let data = dib(
            Area {
                x: 0,
                y: 0,
                w: 1,
                h: 2,
            },
            &[1, 2, 3, 255, 4, 5, 6, 255],
        )
        .unwrap();
        assert_eq!(&data[40..], &[4, 5, 6, 255, 1, 2, 3, 255]);
        use windows_sys::Win32::Graphics::Gdi::*;
        unsafe {
            let bits = data.as_ptr().add(40);
            let header = std::ptr::read_unaligned(data.as_ptr().cast::<BITMAPINFOHEADER>());
            let info = BITMAPINFO {
                bmiHeader: header,
                ..Default::default()
            };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut ptr = std::ptr::null_mut();
            let bmp =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, std::ptr::null_mut(), 0);
            assert!(!bmp.is_null());
            let old = SelectObject(dc, bmp);
            assert_eq!(
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    1,
                    2,
                    0,
                    0,
                    0,
                    2,
                    bits.cast(),
                    &info,
                    DIB_RGB_COLORS
                ),
                2
            );
            let colors = [GetPixel(dc, 0, 0), GetPixel(dc, 0, 1)];
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            assert_eq!(colors, [0x010203, 0x040506]);
        }
    }
}
