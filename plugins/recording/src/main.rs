#![windows_subsystem = "windows"]
mod audio;
mod capture;
mod clipboard;
mod draw;
mod media;
mod options;
mod preview;
mod record;
mod ui;
mod window;
use options::Options;
type Failure<T> = Result<T, &'static str>;
#[derive(Debug, Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Area {
    fn right(self) -> i32 {
        self.x + self.w
    }
    fn bottom(self) -> i32 {
        self.y + self.h
    }
    fn bytes(self) -> usize {
        self.w as usize * self.h as usize * 4
    }
}
use st_plugin_protocol::interactive::{self, Command, Event, Region};
use std::{io, process::ExitCode};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

impl Area {
    fn check(r: Region) -> Failure<Self> {
        let a = Self {
            x: r.x,
            y: r.y,
            w: r.width,
            h: r.height,
        };
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        if a.w < 16 || a.h < 16 || a.w > 8192 || a.h > 8192 || a.w * a.h > 16_777_216 {
            return Err("录制区域应至少为 16 × 16 像素，最多约 1677 万像素");
        }
        if a.x < x || a.y < y || a.right() > x + w || a.bottom() > y + h {
            return Err("选区已超出屏幕，请重新框选");
        }
        Ok(a)
    }
}

fn listen(hwnd: HWND) -> Failure<()> {
    let target = hwnd as usize;
    std::thread::Builder::new()
        .name("st-controls".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let msg = match interactive::command(&mut input) {
                    Ok(Command::Stop) => window::HOST_STOP,
                    Ok(Command::Cancel) | Err(_) => window::HOST_CANCEL,
                };
                if unsafe { PostMessageW(target as HWND, msg, 0, 0) } == 0
                    || msg == window::HOST_CANCEL
                {
                    break;
                }
            }
        })
        .map_err(|_| "无法建立录屏控制通道")?;
    Ok(())
}

fn run() -> Failure<bool> {
    let request = interactive::start(io::stdin().lock()).map_err(|_| "录屏选区无效")?;
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let area = Area::check(request.region)?;
    clipboard::cleanup();
    let _com = media::Apartment::new(windows::Win32::System::Com::COINIT_APARTMENTTHREADED)
        .map_err(|_| "媒体组件初始化失败")?;
    let foundation = media::Foundation::new().ok();
    let mut options = Options::from_settings(&request.settings);
    if foundation.is_none() {
        options.format = options::Format::Gif;
    }
    let hevc = foundation.is_some() && media::hevc_available();
    options.hevc &= hevc;
    let window = window::Window::new(area)?;
    listen(window.hwnd)?;
    let mut app = ui::App::new(window, area, options, foundation.is_some(), hevc)?;
    interactive::emit(Event::Ready)?;
    app.run()
}

fn main() -> ExitCode {
    if std::env::args_os().skip(1).ne(["--st-v3"]) {
        return ExitCode::FAILURE;
    }
    let result = run();
    let event = match result {
        Ok(true) => Event::Completed,
        Ok(false) => Event::Cancelled,
        Err(msg) => Event::Error(msg),
    };
    if interactive::emit(event).is_ok() && result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
