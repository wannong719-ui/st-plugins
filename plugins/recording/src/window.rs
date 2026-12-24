use crate::{
    Area, Failure,
    draw::{self, Surface},
};
use st_plugin_protocol::interactive::{self, Event};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime},
        UI::{
            Controls::{Dialogs::*, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
pub const HOST_STOP: u32 = WM_APP + 1;
pub const HOST_CANCEL: u32 = WM_APP + 2;

pub enum Input {
    Close,
    Cancel,
    Stop,
    Display,
    Resize,
    Copy(bool),
    LostCapture,
    VideoDoubleClick,
    Move(i32, i32),
    Leave,
    Down(i32, i32),
    Up(i32, i32),
    Key(u16),
}
thread_local! {
    static INPUT: RefCell<VecDeque<Input>>=const {RefCell::new(VecDeque::new())};
    // The native video child is mouse-disabled. Let the parent handle the
    // same client rectangle for both MP4 and GIF, including letterboxing.
    static STAGE:Cell<Option<RECT>>=const {Cell::new(None)};
    static SURFACE:RefCell<Option<Surface>>=const {RefCell::new(None)};
}
pub fn on_stage(x: i32, y: i32) -> bool {
    STAGE
        .get()
        .is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
}

fn post(event: Input) {
    INPUT.with_borrow_mut(|q| {
        if matches!(
            (&event, q.back()),
            (Input::Resize, Some(Input::Resize)) | (Input::Move(..), Some(Input::Move(..)))
        ) {
            q.pop_back();
        }
        q.push_back(event);
    });
}

// Keep native resize, snapping, move and maximize behavior while painting
// the entire client area (including the caption) ourselves.
unsafe extern "system" fn preview_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        let px = |n: i32| (n as f32 * scale).round() as i32;
        match msg {
            WM_NCCALCSIZE => return 0,
            WM_GETMINMAXINFO => {
                let info = &mut *(lp as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: px(480),
                    y: px(320),
                };
                let mut mon = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mon) != 0
                {
                    let r = mon.rcWork;
                    info.ptMaxPosition = POINT {
                        x: r.left - mon.rcMonitor.left,
                        y: r.top - mon.rcMonitor.top,
                    };
                    info.ptMaxSize = POINT {
                        x: r.right - r.left,
                        y: r.bottom - r.top,
                    };
                    info.ptMinTrackSize.x = info.ptMinTrackSize.x.min(info.ptMaxSize.x);
                    info.ptMinTrackSize.y = info.ptMinTrackSize.y.min(info.ptMaxSize.y);
                }
                return 0;
            }
            WM_NCHITTEST => {
                let mut r = RECT::default();
                GetWindowRect(hwnd, &mut r);
                let x = lp as i16 as i32 - r.left;
                let y = (lp >> 16) as i16 as i32 - r.top;
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                if IsZoomed(hwnd) == 0 {
                    let d = px(6);
                    let edge = match (x < d, x >= w - d, y < d, y >= h - d) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => HTCLIENT,
                    };
                    if edge != HTCLIENT {
                        return edge as isize;
                    }
                }
                if y < px(44) && x < w - px(116) {
                    return HTCAPTION as isize;
                }
                return HTCLIENT as isize;
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                post(Input::Resize);
                return 0;
            }
            WM_SIZE if wp != SIZE_MINIMIZED as usize => post(Input::Resize),
            WM_SETCURSOR if lp as u16 == HTCLIENT as u16 => {
                let mut point = POINT::default();
                if GetCursorPos(&mut point) != 0
                    && ScreenToClient(hwnd, &mut point) != 0
                    && on_stage(point.x, point.y)
                {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    return 1;
                }
            }
            WM_LBUTTONDBLCLK if on_stage(lp as i16 as i32, (lp >> 16) as i16 as i32) => {
                post(Input::VideoDoubleClick);
                return 0;
            }
            WM_LBUTTONDBLCLK => return preview_proc(hwnd, WM_LBUTTONDOWN, wp, lp),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
            }
            WM_LBUTTONUP => {
                proc(hwnd, msg, wp, lp);
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return 0;
            }
            WM_CAPTURECHANGED => post(Input::LostCapture),
            WM_KEYDOWN if wp == VK_C as usize && GetKeyState(VK_CONTROL as i32) < 0 => {
                if lp & (1 << 30) == 0 {
                    post(Input::Copy(GetKeyState(VK_SHIFT as i32) < 0));
                }
                return 0;
            }
            _ => {}
        }
        proc(hwnd, msg, wp, lp)
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let x = lp as i16 as i32;
        let y = (lp >> 16) as i16 as i32;
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PRINTCLIENT | WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(hwnd, &mut ps)
                } else {
                    wp as HDC
                };
                SURFACE.with_borrow(|s| {
                    if let Some(s) = s {
                        s.blit(dc)
                    }
                });
                if msg == WM_PAINT {
                    EndPaint(hwnd, &ps);
                }
            }
            WM_CLOSE => post(Input::Close),
            WM_DISPLAYCHANGE => post(Input::Display),
            WM_MOUSEMOVE => {
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                });
                post(Input::Move(x, y));
            }
            WM_MOUSELEAVE => post(Input::Leave),
            WM_LBUTTONDOWN => post(Input::Down(x, y)),
            WM_LBUTTONUP => post(Input::Up(x, y)),
            WM_KEYDOWN if lp & (1 << 30) == 0 => post(Input::Key(wp as u16)),
            WM_TIMER if wp == 1 => {
                if interactive::emit(Event::Heartbeat).is_err() {
                    post(Input::Cancel);
                }
            }
            HOST_CANCEL | HOST_STOP => {
                EndMenu();
                // The host keeps posting to the bar while the preview owns the dialogs.
                let preview = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
                let owner = if preview.is_null() { hwnd } else { preview };
                let popup = GetLastActivePopup(owner);
                if !popup.is_null() && popup != owner {
                    PostMessageW(popup, WM_CLOSE, 0, 0);
                }
                post(if msg == HOST_CANCEL {
                    Input::Cancel
                } else {
                    Input::Stop
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

unsafe extern "system" fn border_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let brush = CreateSolidBrush(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32);
        FillRect(dc, &ps.rcPaint, brush);
        DeleteObject(brush);
        EndPaint(hwnd, &ps);
        0
    }
}

// Shared resources are owned by the module and cached at each DPI.
pub fn logo(size: i32) -> HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            1 as _,
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        )
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[derive(PartialEq, Eq)]
pub enum Anchor {
    Formats,
    Transport,
    Preview,
}

pub struct Window {
    _drawing: draw::Drawing,
    pub hwnd: HWND,
    border: HWND,
    hint: HWND,
    pub bar_y: i32,
    bar: HWND,
    area: Area,
    work: RECT,
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub excluded: bool,
}
impl Window {
    fn create_window(preview: bool) -> Failure<HWND> {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpszClassName: if preview {
                    w!("ST.Recording.Preview")
                } else {
                    w!("ST.Recording.Bar")
                },
                hIcon: logo(32),
                style: if preview { CS_DBLCLKS } else { 0 },
                lpfnWndProc: if preview {
                    Some(preview_proc)
                } else {
                    Some(proc)
                },
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err("无法创建录屏窗口");
            }
            let hwnd = CreateWindowExW(
                if preview {
                    0
                } else {
                    WS_EX_TOPMOST | WS_EX_LAYERED
                },
                class.lpszClassName,
                if preview {
                    w!("录屏预览 · ST")
                } else {
                    w!("屏幕录制 · ST")
                },
                WS_POPUP
                    | WS_CLIPCHILDREN
                    | if preview {
                        WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX | WS_SYSMENU
                    } else {
                        0
                    },
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err("无法创建录屏窗口");
            }
            Ok(hwnd)
        }
    }

    pub fn new(area: Area) -> Failure<Self> {
        let drawing = draw::Drawing::start()?;
        unsafe {
            let selection = draw::rect(area.x, area.y, area.w, area.h);
            let monitor = MonitorFromRect(&selection, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
                return Err("屏幕选区已失效，请重新框选");
            }
            let work = info.rcWork;
            let (mut x, mut y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let scale = (x as f32 / 96.)
                .min((work.right - work.left - 12) as f32 / 648.)
                .min((work.bottom - work.top - 12) as f32 / 432.);
            let instance = GetModuleHandleW(null());
            let border_class = WNDCLASSW {
                lpszClassName: w!("ST.Recording.Outline"),
                lpfnWndProc: Some(border_proc),
                hInstance: instance,
                ..Default::default()
            };
            if RegisterClassW(&border_class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err("无法创建录屏边框");
            }
            let hint_class = WNDCLASSW {
                lpszClassName: w!("ST.Recording.Hint"),
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                ..Default::default()
            };
            if RegisterClassW(&hint_class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err("无法创建录屏提示");
            }
            let hwnd = Self::create_window(false)?;
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            let d = (2. * scale).round() as i32;
            let (bw, bh) = (area.w + 2 * d, area.h + 2 * d);
            let border = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                border_class.lpszClassName,
                null(),
                WS_POPUP,
                area.x - d,
                area.y - d,
                bw,
                bh,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            let hint = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                hint_class.lpszClassName,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                hwnd,
                null_mut(),
                instance,
                null(),
            );
            let window = Self {
                _drawing: drawing,
                hint,
                bar_y: 0,
                bar: hwnd,
                hwnd,
                border,
                area,
                work,
                scale,
                width: 0,
                height: 0,
                excluded,
            };
            if hint.is_null() || border.is_null() {
                return Err("无法标记录屏选区");
            }
            let outer = CreateRectRgn(0, 0, bw, bh);
            let inner = CreateRectRgn(d, d, bw - d, bh - d);
            let ok = CombineRgn(outer, outer, inner, RGN_DIFF) > 1;
            DeleteObject(inner);
            if !ok || SetWindowRgn(border, outer, 0) == 0 {
                DeleteObject(outer);
                return Err("无法标记录屏选区");
            }
            SetLayeredWindowAttributes(border, 0, 215, LWA_ALPHA);
            SetWindowDisplayAffinity(border, WDA_EXCLUDEFROMCAPTURE);
            SetWindowDisplayAffinity(hint, WDA_EXCLUDEFROMCAPTURE);
            window.outline(draw::ACCENT);
            if SetTimer(hwnd, 1, 4000, None) == 0 {
                return Err("录屏计时器不可用");
            }
            Ok(window)
        }
    }

    pub fn outline(&self, color: u32) {
        unsafe {
            SetWindowLongPtrW(self.border, GWLP_USERDATA, draw::rgb(color) as isize);
            ShowWindow(self.border, SW_SHOWNOACTIVATE);
            InvalidateRect(self.border, null(), 0);
            UpdateWindow(self.border);
        }
    }
    pub fn hide_outline(&self) {
        unsafe {
            ShowWindow(self.border, SW_HIDE);
        }
    }
    pub fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    pub fn logical(&self, n: i32) -> i32 {
        (n as f32 / self.scale) as i32
    }
    pub fn resize(&mut self, width: i32, height: i32, anchor: Anchor) -> Failure<()> {
        let preview = anchor == Anchor::Preview;
        let a = self.area;
        let r = self.work;
        let (width, height) = if preview {
            (
                width.min(self.logical(r.right - r.left) - 12),
                height.min(self.logical(r.bottom - r.top) - 12),
            )
        } else {
            (width, height)
        };
        let (w, h) = (self.px(width), self.px(height));
        self.hide_hint();
        let gap = self.px(8);
        let margin = self.px(6);
        let row = self.px(draw::ROW);
        let (x, y) = if preview {
            ((r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2)
        } else if self.width > 0 {
            let mut old = RECT::default();
            unsafe {
                GetWindowRect(self.hwnd, &mut old);
            }
            // Keep format tabs in place during setup and transport buttons
            // in place from countdown through stopping.
            let x = if anchor == Anchor::Formats {
                old.left
            } else {
                old.right - w
            };
            (x, old.top + self.px(self.bar_y))
        } else {
            let y = if a.bottom() + gap + row <= r.bottom - margin {
                a.bottom() + gap
            } else if a.y - gap - row >= r.top + margin {
                a.y - gap - row
            } else {
                a.bottom() - gap - row
            };
            (a.right() - w, y)
        };
        // Keep the main row stationary when the settings row opens upwards.
        self.bar_y = if !preview
            && height > draw::ROW
            && (y + h > r.bottom - margin || (y < a.y && y - (h - row) >= r.top + margin))
        {
            height - draw::ROW
        } else {
            0
        };
        let y = y - self.px(self.bar_y);
        self.width = width;
        self.height = height;
        unsafe {
            if preview && self.hwnd == self.bar {
                // Give the result a fresh, unowned HWND that has never been
                // excluded from capture. Keep the bar for host commands and heartbeat.
                let hwnd = Self::create_window(true)?;
                ShowWindow(self.bar, SW_HIDE);
                SetWindowLongPtrW(self.bar, GWLP_USERDATA, hwnd as isize);
                SetWindowLongPtrW(self.hint, GWLP_HWNDPARENT, hwnd as isize);
                self.hwnd = hwnd;
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                    size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
                );
            }
            SetWindowPos(
                self.hwnd,
                if preview {
                    HWND_NOTOPMOST
                } else {
                    HWND_TOPMOST
                },
                x.clamp(r.left + margin, (r.right - w - margin).max(r.left + margin)),
                y.clamp(r.top + margin, (r.bottom - h - margin).max(r.top + margin)),
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
        let surface = Surface::new(w, h, self.scale)?;
        SURFACE.with_borrow_mut(|s| *s = Some(surface));
        Ok(())
    }
    pub fn frame(hwnd: HWND, light: bool, bg: u32, text: u32, line: u32) {
        for (attr, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light)),
            (DWMWA_CAPTION_COLOR, draw::rgb(bg)),
            (DWMWA_TEXT_COLOR, draw::rgb(text)),
            (DWMWA_BORDER_COLOR, draw::rgb(line)),
        ] {
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    attr as u32,
                    (&raw const value).cast(),
                    size_of_val(&value) as u32,
                );
            }
        }
    }
    pub fn sync_size(&mut self) -> Failure<()> {
        if self.hwnd == self.bar {
            return Ok(());
        }
        unsafe {
            let mut client = RECT::default();
            if GetClientRect(self.hwnd, &mut client) == 0 || client.right <= 0 || client.bottom <= 0
            {
                return Ok(());
            }
            let scale = (GetDpiForWindow(self.hwnd).max(96) as f32 / 96.)
                .min(client.right as f32 / 480.)
                .min(client.bottom as f32 / 320.);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) != 0
            {
                self.work = info.rcWork;
            }
            self.scale = scale;
            self.width = (client.right as f32 / scale).ceil() as i32;
            self.height = (client.bottom as f32 / scale).ceil() as i32;
            let surface = Surface::new(self.px(self.width), self.px(self.height), scale)?;
            SURFACE.with_borrow_mut(|s| *s = Some(surface));
        }
        self.hide_hint();
        Ok(())
    }
    pub fn maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd) != 0 }
    }
    pub fn zoom(&self) {
        unsafe {
            ShowWindow(
                self.hwnd,
                if self.maximized() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
        }
    }
    pub fn minimize(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_MINIMIZE);
        }
    }
    pub fn render(&self, draw: impl FnOnce(&Surface)) -> Failure<()> {
        SURFACE.with_borrow(|s| {
            let surface = s.as_ref().unwrap();
            draw(surface);
            if self.hwnd == self.bar {
                return surface.present(self.hwnd, 8, self.height > draw::ROW);
            }
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
                UpdateWindow(self.hwnd);
            }
            Ok(())
        })
    }
    pub fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
    }
    pub fn drag(&self) {
        unsafe {
            SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
        }
    }
    pub fn interrupted(&self) -> bool {
        INPUT.with_borrow(|q| q.iter().any(|i| matches!(i, Input::Cancel | Input::Stop)))
    }
    pub fn next(&self) -> Option<Input> {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Some(Input::Cancel);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        INPUT.with_borrow_mut(|q| q.pop_front())
    }
    pub fn wait(&self, ms: u32) {
        unsafe {
            MsgWaitForMultipleObjects(0, null(), 0, ms, QS_ALLINPUT);
        }
    }
    pub fn set_stage(&self, stage: Option<RECT>) {
        STAGE.set(stage);
    }
    pub fn playback_flash(&self, playing: bool) {
        // Reuse the click-through, capture-excluded hint above MFPlay's child.
        let Some(r) = STAGE.get() else { return };
        let size = self.px(54);
        let Ok(surface) = Surface::new(size, size, self.scale * 1.6) else {
            return;
        };
        let bounds = draw::rect(0, 0, size, size);
        surface.fill(bounds, 0, 0x131620);
        surface.symbol(
            bounds,
            if playing {
                draw::Symbol::Play
            } else {
                draw::Symbol::Pause
            },
            0xffffff,
        );
        if surface.present_alpha(self.hint, 16, false, 200).is_err() {
            return;
        }
        unsafe {
            let mut p = POINT {
                x: (r.left + r.right - size) / 2,
                y: (r.top + r.bottom - size) / 2,
            };
            if IsIconic(self.hwnd) == 0 && ClientToScreen(self.hwnd, &mut p) != 0 {
                SetWindowPos(
                    self.hint,
                    HWND_NOTOPMOST,
                    p.x,
                    p.y,
                    size,
                    size,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
    pub fn hide_hint(&self) {
        unsafe {
            ShowWindow(self.hint, SW_HIDE);
        }
    }
    pub fn hint(&self, centre: i32, below: bool, label: &str) {
        let width = 16
            + label
                .chars()
                .map(|c| if c.is_ascii() { 8 } else { 14 })
                .sum::<i32>();
        let (w, h, gap) = (self.px(width.min(self.width)), self.px(27), self.px(5));
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(self.hwnd, &mut r);
            let x = (r.left + self.px(centre) - w / 2).clamp(r.left, (r.right - w).max(r.left));
            let y = if (below && r.bottom + h + gap <= self.work.bottom)
                || r.top - h - gap < self.work.top
            {
                r.bottom + gap
            } else {
                r.top - gap - h
            };
            let Ok(surface) = Surface::new(w, h, self.scale) else {
                return;
            };
            let bounds = draw::rect(0, 0, w, h);
            surface.fill(bounds, 0, draw::BAR);
            surface.label(bounds, label, 13, draw::TEXT, 400);
            if surface.present(self.hint, 4, false).is_err() {
                self.hide_hint();
                return;
            }
            SetWindowPos(
                self.hint,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    pub fn confirm_visible_bar(&self) -> bool {
        self.confirm("系统无法隐藏控制栏，选区内的控制栏也会被录入。确定要继续吗？")
    }
    fn confirm(&self, message: &str) -> bool {
        unsafe {
            MessageBoxW(
                self.hwnd,
                wide(message).as_ptr(),
                w!("屏幕录制"),
                MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) == IDOK
        }
    }
    pub fn error(&self, message: &str) {
        unsafe {
            MessageBoxW(
                self.hwnd,
                wide(message).as_ptr(),
                w!("屏幕录制"),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
    pub fn save_path(&self, ext: &str) -> Failure<Option<PathBuf>> {
        unsafe {
            let mut now = SYSTEMTIME::default();
            GetLocalTime(&mut now);
            let name = wide(&format!(
                "ST-{:04}{:02}{:02}-{:02}{:02}{:02}.{ext}",
                now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
            ));
            let mut file = vec![0u16; 32768];
            file[..name.len()].copy_from_slice(&name);
            let filter = wide(&format!("{} (*.{ext})\0*.{ext}\0", ext.to_uppercase()));
            let def = wide(ext);
            let mut dialog = OPENFILENAMEW {
                lStructSize: size_of::<OPENFILENAMEW>() as u32,
                hwndOwner: self.hwnd,
                lpstrTitle: w!("保存录制文件"),
                lpstrFile: file.as_mut_ptr(),
                nMaxFile: file.len() as u32,
                lpstrDefExt: def.as_ptr(),
                lpstrFilter: filter.as_ptr(),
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
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
            {
                return Err("扩展名与录制格式不匹配");
            }
            Ok(Some(path))
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.bar, 1);
            DestroyWindow(self.hint);
            DestroyWindow(self.border);
            if self.hwnd != self.bar {
                DestroyWindow(self.hwnd);
            }
            DestroyWindow(self.bar);
        }
        STAGE.set(None);
        SURFACE.with_borrow_mut(|s| *s = None);
    }
}

#[cfg(test)]
#[test]
#[ignore = "captures a synthetic preview on an unobstructed Windows desktop"]
fn preview_is_capturable_and_not_topmost() -> Failure<()> {
    let mut window = Window::new(Area {
        x: 20,
        y: 20,
        w: 640,
        h: 360,
    })?;
    window.resize(352, 38, Anchor::Formats)?;
    window.render(|s| s.fill(s.rect(0, 0, 352, 38), 0, draw::BAR))?;
    window.show();
    let bar = window.hwnd;
    let style = |hwnd| unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
    assert_ne!(style(bar) & WS_EX_TOPMOST, 0);
    window.hide_outline();
    window.resize(648, 432, Anchor::Preview)?;
    window.render(|s| {
        s.fill(s.rect(0, 0, 648, 362), 0, 0x15203a);
        s.fill(s.rect(0, 362, 648, 70), 0, draw::ACCENT);
    })?;
    window.show();
    unsafe {
        assert_ne!(window.hwnd, bar);
        assert_eq!(IsWindowVisible(bar), 0);
        assert_ne!(IsWindowVisible(window.hwnd), 0);
        assert!(GetWindow(window.hwnd, GW_OWNER).is_null());
        assert_eq!(GetWindow(window.hint, GW_OWNER), window.hwnd);
        assert_eq!(style(window.hwnd) & (WS_EX_TOPMOST | WS_EX_LAYERED), 0);
        let mut affinity = u32::MAX;
        assert_ne!(GetWindowDisplayAffinity(window.hwnd, &mut affinity), 0);
        assert_eq!(affinity, WDA_NONE);
        if window.excluded {
            assert_ne!(GetWindowDisplayAffinity(bar, &mut affinity), 0);
            assert_ne!(affinity, WDA_NONE);
        }
        // Exercise desktop composition, not just the window's reported affinity.
        let mut bounds = RECT::default();
        assert_ne!(GetWindowRect(window.hwnd, &mut bounds), 0);
        let area = Area {
            x: bounds.left,
            y: bounds.top,
            w: bounds.right - bounds.left,
            h: bounds.bottom - bounds.top,
        };
        let mut desktop = crate::capture::Desktop::open(area)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            DwmFlush();
            let frame = desktop.frame(false)?;
            let matches = |x, y, color: u32| {
                let i = ((window.px(y) * area.w + window.px(x)) * 4) as usize;
                frame[i..i + 3]
                    .iter()
                    .zip(color.to_le_bytes())
                    .all(|(&v, c)| v.abs_diff(c) <= 8)
            };
            if [32, 324, 615].into_iter().all(|x| {
                matches(x, 45, 0x15203a)
                    && matches(x, 340, 0x15203a)
                    && matches(x, 393, draw::ACCENT)
            }) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "preview or controls missing from desktop"
            );
            window.next();
            window.wait(20);
        }
        let preview = window.hwnd;
        drop(window);
        assert_eq!(IsWindow(bar), 0);
        assert_eq!(IsWindow(preview), 0);
    }
    Ok(())
}
#[cfg(test)]
impl Window {
    pub fn hint_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hint) != 0 }
    }
    pub fn snapshot(&self, name: &str) {
        SURFACE.with_borrow(|s| s.as_ref().unwrap().snapshot(name, self.hwnd == self.bar));
    }
}
