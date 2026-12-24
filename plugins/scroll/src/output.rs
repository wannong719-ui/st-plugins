use crate::Result;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use std::{
    ffi::OsString,
    io::{BufWriter, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{DataExchange::*, Memory::*, Ole::CF_DIB, SystemInformation::GetLocalTime},
        UI::Controls::Dialogs::*,
    },
    core::w,
};

pub fn choose(hwnd: HWND) -> Result<Option<PathBuf>> {
    unsafe {
        let mut now = SYSTEMTIME::default();
        GetLocalTime(&mut now);
        let name = format!(
            "ST-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
        );
        let mut file = vec![0u16; 32768];
        for (dst, ch) in file.iter_mut().zip(name.encode_utf16()) {
            *dst = ch;
        }
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: hwnd,
            lpstrTitle: w!("保存长截图"),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as _,
            lpstrDefExt: w!("png"),
            lpstrFilter: w!("PNG (*.png)\0*.png\0"),
            nFilterIndex: 1,
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut dialog) == 0 {
            return if CommDlgExtendedError() == 0 {
                Ok(None)
            } else {
                Err("无法打开保存窗口")
            };
        }
        let end = file.iter().position(|&ch| ch == 0).ok_or("文件名过长")?;
        let path = PathBuf::from(OsString::from_wide(&file[..end]));
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png"))
        {
            return Err("请选择 PNG 文件");
        }
        Ok(Some(path))
    }
}

pub fn save(path: &Path, (w, h): (u32, u32), pixels: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("目录无效")?)
        .map_err(|_| "无法创建文件，请更换目录")?;
    {
        let mut writer = BufWriter::new(tmp.as_file_mut());
        PngEncoder::new(&mut writer)
            .write_image(pixels, w, h, ExtendedColorType::Rgba8)
            .map_err(|_| "无法写入 PNG")?;
        writer.flush().map_err(|_| "写入失败，请检查磁盘空间")?;
    }
    tmp.persist(path).map_err(|_| "保存失败，请检查文件权限")?;
    Ok(())
}

// CF_DIB uses bottom-up BGRA. Write straight into the movable clipboard block.
fn dib(out: &mut [u8], (w, h): (u32, u32), pixels: &[u8]) {
    for (word, value) in out[..40].as_chunks_mut::<4>().0.iter_mut().zip([
        40,
        w,
        h,
        1 | (32 << 16),
        0,
        pixels.len() as u32,
        0,
        0,
        0,
        0,
    ]) {
        word.copy_from_slice(&value.to_le_bytes());
    }
    let stride = w as usize * 4;
    for (dest, row) in out[40..]
        .chunks_exact_mut(stride)
        .zip(pixels.rchunks_exact(stride))
    {
        for (d, p) in dest
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(row.as_chunks::<4>().0)
        {
            d.copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
}
pub fn copy(hwnd: HWND, size: (u32, u32), pixels: &[u8]) -> Result<()> {
    unsafe {
        let n = 40 + pixels.len();
        let mem = GlobalAlloc(GMEM_MOVEABLE, n);
        if mem.is_null() {
            return Err("剪贴板内存不足");
        }
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            GlobalFree(mem);
            return Err("无法写入剪贴板");
        }
        dib(std::slice::from_raw_parts_mut(ptr.cast(), n), size, pixels);
        GlobalUnlock(mem);
        for _ in 0..8 {
            if OpenClipboard(hwnd) != 0 {
                let ok = EmptyClipboard() != 0 && !SetClipboardData(CF_DIB.into(), mem).is_null();
                CloseClipboard();
                if ok {
                    return Ok(());
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        GlobalFree(mem);
        Err("剪贴板忙，请重试")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_and_clipboard_rows() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("长截图.png");
        let pixels = [1, 2, 3, 255, 4, 5, 6, 255];
        save(&path, (1, 2), &pixels)?;
        assert_eq!(image::open(&path).unwrap().into_rgba8().as_raw(), &pixels);
        let mut out = [0; 48];
        dib(&mut out, (1, 2), &pixels);
        assert_eq!(&out[40..], &[6, 5, 4, 255, 3, 2, 1, 255]);
        Ok(())
    }
}
