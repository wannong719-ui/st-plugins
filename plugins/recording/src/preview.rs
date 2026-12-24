//! Stream the finished file, keeping only the current GIF frame in memory.
use crate::{Failure, capture::bitmap, record::GifIndex};
use image::{AnimationDecoder, RgbaImage, codecs::gif::GifDecoder};
use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
    ptr::null_mut,
    time::Instant,
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{Com::StructuredStorage::*, Variant::VT_I8},
    },
    core::HSTRING,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

pub enum Preview {
    Movie(Player),
    Gif(Animation),
    Unavailable,
}

pub struct Player {
    player: IMFPMediaPlayer,
    window: HWND,
    start: Instant,
    duration: i64,
    started: bool,
    ended: bool,
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.player.Shutdown();
            DestroyWindow(self.window);
        }
    }
}

pub struct Animation {
    file: File,
    header: Vec<u8>,
    compressed: Vec<u8>,
    index: GifIndex,
    which: usize,
    current: RgbaImage,
    base: i64,
    since: Option<Instant>,
}

impl Animation {
    fn position(&self) -> i64 {
        let elapsed = self
            .since
            .map_or(0, |t| (t.elapsed().as_nanos() / 100) as i64);
        (self.base + elapsed) % self.index.last().unwrap().0
    }
    fn decode(&mut self, time: i64) -> Option<bool> {
        let i = self.index.partition_point(|&(end, _)| end <= time);
        if self.which == i {
            return Some(false);
        }
        let offset = self.index.get(i)?.1;
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        // The first frame includes the GIF header. Supply it for later frames.
        let prefix = if offset == 0 {
            &[][..]
        } else {
            &self.header[..]
        };
        self.compressed.clear();
        self.compressed.extend_from_slice(prefix);
        let n = self
            .index
            .get(i + 1)
            .map_or(u64::MAX, |entry| entry.1 - offset);
        (&mut self.file)
            .take(n)
            .read_to_end(&mut self.compressed)
            .ok()?;
        self.compressed.push(0x3b);
        let input = Cursor::new(&self.compressed);
        let mut image = GifDecoder::new(input)
            .ok()?
            .into_frames()
            .next()?
            .ok()?
            .into_buffer();
        for px in image.pixels_mut() {
            px.0.swap(0, 2);
        }
        self.current = image;
        self.which = i;
        Some(true)
    }
}

pub fn timestamp(ticks: i64) -> PROPVARIANT {
    let mut value = PROPVARIANT::default();
    unsafe {
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_I8;
        inner.Anonymous.hVal = ticks;
    }
    value
}
impl Preview {
    pub fn gif(path: &Path, index: GifIndex) -> Option<Self> {
        if index.last()?.0 <= 0 {
            return None;
        }
        let mut file = File::open(path).ok()?;
        let mut header = vec![0u8; 13];
        file.read_exact(&mut header).ok()?;
        if header[10] & 0x80 != 0 {
            header.resize(13 + (6 << (header[10] & 7)), 0);
            file.read_exact(&mut header[13..]).ok()?;
        }
        let mut g = Animation {
            file,
            header,
            compressed: vec![],
            index,
            which: usize::MAX,
            current: RgbaImage::new(0, 0),
            base: 0,
            since: None,
        };
        g.decode(0)?;
        g.since = Some(Instant::now());
        Some(Self::Gif(g))
    }

    pub fn movie(parent: HWND, rect: RECT, path: &Path, duration: i64) -> Self {
        unsafe {
            let window = CreateWindowExW(
                0,
                w!("STATIC"),
                null_mut(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_DISABLED
                    | windows_sys::Win32::System::SystemServices::SS_BLACKRECT,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                parent,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if window.is_null() {
                return Self::Unavailable;
            }
            let mut player = None;
            let hwnd = windows::Win32::Foundation::HWND(window);
            let result = MFPCreateMediaPlayer(
                &HSTRING::from(path.as_os_str()),
                true,
                MFP_OPTION_NONE,
                None,
                Some(hwnd),
                Some(&mut player),
            );
            if let (Ok(()), Some(player)) = (result, player) {
                Self::Movie(Player {
                    player,
                    window,
                    start: Instant::now(),
                    duration,
                    started: false,
                    ended: false,
                })
            } else {
                DestroyWindow(window);
                Self::Unavailable
            }
        }
    }

    pub fn playing(&self) -> bool {
        match self {
            Self::Movie(p) => unsafe {
                p.player.GetState().ok() == Some(MFP_MEDIAPLAYER_STATE_PLAYING)
            },
            Self::Gif(g) => g.since.is_some(),
            Self::Unavailable => false,
        }
    }

    pub fn toggle(&mut self) -> Failure<()> {
        match self {
            Self::Movie(p) => unsafe {
                if p.player.GetState().ok() == Some(MFP_MEDIAPLAYER_STATE_PLAYING) {
                    p.player.Pause()
                } else {
                    p.ended = false;
                    p.player.Play()
                }
                .map_err(|_| "无法播放预览，仍可以保存文件")?;
            },
            Self::Gif(g) => {
                g.base = g.position();
                g.since = if g.since.is_none() {
                    Some(Instant::now())
                } else {
                    None
                };
            }
            Self::Unavailable => (),
        }
        Ok(())
    }

    pub fn duration(&self) -> i64 {
        match self {
            Self::Gif(g) => g.index.last().unwrap().0,
            Self::Movie(p) => p.duration,
            Self::Unavailable => 0,
        }
    }
    pub fn position(&self) -> i64 {
        match self {
            Self::Gif(g) => g.position(),
            Self::Movie(p) if p.ended => p.duration,
            Self::Movie(p) => unsafe {
                p.player
                    .GetPosition(&MFP_POSITIONTYPE_100NS)
                    .and_then(|v| PropVariantToInt64(&v))
                    .unwrap_or(0)
                    .clamp(0, p.duration)
            },
            Self::Unavailable => 0,
        }
    }
    pub fn seek(&mut self, time: i64) -> Failure<()> {
        let time = time.clamp(0, (self.duration() - 1).max(0));
        match self {
            Self::Movie(p) => unsafe {
                p.player
                    .SetPosition(&MFP_POSITIONTYPE_100NS, &timestamp(time))
                    .map_err(|_| "无法跳转播放位置")?;
                p.ended = false;
                p.started = false;
            },
            Self::Gif(g) => {
                g.decode(time).ok_or("无法读取动图帧")?;
                g.base = time;
                if g.since.is_some() {
                    g.since = Some(Instant::now());
                }
            }
            Self::Unavailable => return Err("预览不可用"),
        }
        Ok(())
    }
    pub fn resize(&self, r: RECT) {
        if let Self::Movie(p) = self {
            unsafe {
                SetWindowPos(
                    p.window,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = p.player.UpdateVideo();
            }
        }
    }
    pub fn gif_pixels(&self) -> Option<&[u8]> {
        if let Self::Gif(g) = self {
            Some(g.current.as_raw())
        } else {
            None
        }
    }
    pub fn tick(&mut self) -> bool {
        match self {
            Self::Gif(g) if g.since.is_some() => {
                if let Some(changed) = g.decode(g.position()) {
                    return changed;
                }
                *self = Self::Unavailable;
                true
            }
            Self::Movie(p)
                if p.start.elapsed().as_secs() >= 4
                    && unsafe {
                        p.player.GetState().unwrap_or(MFP_MEDIAPLAYER_STATE_EMPTY)
                            == MFP_MEDIAPLAYER_STATE_EMPTY
                    } =>
            {
                *self = Self::Unavailable;
                true
            }
            Self::Movie(p) => unsafe {
                let state = p.player.GetState().ok();
                if state == Some(MFP_MEDIAPLAYER_STATE_PLAYING) {
                    p.started = true;
                }
                // MFPlay reports position zero after the final sample.
                if p.started && state == Some(MFP_MEDIAPLAYER_STATE_STOPPED) {
                    p.started = false;
                    p.ended = true;
                    return true;
                }
                false
            },
            _ => false,
        }
    }
    pub fn paint(&self, dc: HDC, r: RECT) {
        if let Self::Gif(g) = self {
            let (w, h) = (g.current.width() as i32, g.current.height() as i32);
            if w == 0 || h == 0 {
                return;
            }
            unsafe {
                SetStretchBltMode(dc, HALFTONE);
                StretchDIBits(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    0,
                    0,
                    w,
                    h,
                    g.current.as_ptr().cast(),
                    &bitmap(w, h),
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Area,
        media::{Apartment, Foundation},
        window::Window,
    };
    use std::time::Duration;
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
    #[test]
    #[ignore = "run after synthetic_movies on a Windows desktop"]
    fn play_local_movie() {
        let _apt = Apartment::new(COINIT_APARTMENTTHREADED).unwrap();
        let _mf = Foundation::new().unwrap();
        let mut win = Window::new(Area {
            x: 0,
            y: 0,
            w: 640,
            h: 360,
        })
        .unwrap();
        win.hide_outline();
        win.resize(648, 432, crate::window::Anchor::Preview)
            .unwrap();
        win.show();
        for file in ["avc.mp4", "hevc.mp4"] {
            let path = std::env::current_dir().unwrap().join("target").join(file);
            if !path.exists() && file == "hevc.mp4" {
                continue;
            }
            assert!(path.exists());
            let mut preview = Preview::movie(
                win.hwnd,
                crate::draw::rect(12, 12, 624, 350),
                &path,
                20_000_000,
            );
            if let Preview::Movie(p) = &preview {
                unsafe {
                    let _ = p.player.SetMute(true);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while !preview.playing() && Instant::now() < deadline {
                win.next();
                win.wait(30);
                preview.tick();
            }
            eprintln!("{file} playback = {}", preview.playing());
            if file == "avc.mp4" {
                assert!(preview.playing());
            }
            if preview.playing() {
                // A quick click can post pause and seek before MFPlay acknowledges either.
                preview.toggle().unwrap();
                preview.seek(10_000_000).unwrap();
                let deadline = Instant::now() + Duration::from_secs(2);
                while (preview.playing() || (preview.position() - 10_000_000).abs() > 500_000)
                    && Instant::now() < deadline
                {
                    win.next();
                    win.wait(20);
                }
                let until = Instant::now() + Duration::from_millis(300);
                while Instant::now() < until {
                    win.next();
                    win.wait(20);
                }
                assert!(!preview.playing());
                assert!(
                    (preview.position() - 10_000_000).abs() < 500_000,
                    "position {}",
                    preview.position()
                );
            }
        }
    }
}
