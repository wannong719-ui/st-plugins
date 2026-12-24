//! Owner-modal, self-drawn prompt. Keep pumping the bar's heartbeat and host commands.
use super::{App, Phase, Surface, Window, player::Theme};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

const WIDTH: i32 = 352;
const HEIGHT: i32 = 154;
const BUTTONS: [(i32, i32); 2] = [(144, 96), (250, 82)];
struct Prompt {
    buffer: Surface,
    theme: Theme,
    preview: bool,
    focus: Cell<usize>,
    hover: Cell<Option<usize>>,
    pressed: Cell<Option<usize>>,
    result: Cell<Option<bool>>,
}

impl Prompt {
    fn paint(&self, dc: HDC) {
        let s = &self.buffer;
        let t = self.theme;
        s.fill(s.rect(0, 0, WIDTH, HEIGHT), 0, t.bg);
        s.logo(21, 22, 20);
        s.left(s.rect(51, 15, 270, 34), "丢弃这段录屏？", 16, t.text, 600);
        s.left(
            s.rect(21, 51, 314, 28),
            "录屏尚未保存，丢弃后无法恢复。",
            14,
            t.muted,
            400,
        );
        for (i, (x, width)) in BUTTONS.into_iter().enumerate() {
            let hover = self.hover.get() == Some(i);
            let focus = self.focus.get() == i;
            let fg = if i == 1 { t.danger } else { t.accent };
            let bg = if hover && self.pressed.get() == Some(i) {
                t.line
            } else if hover {
                t.hover
            } else if i == 0 {
                t.tint
            } else {
                t.bg
            };
            s.fill(
                s.rect(x, 100, width, 34),
                7,
                if focus { fg } else { t.line },
            );
            s.fill(s.rect(x + 1, 101, width - 2, 32), 6, bg);
            let label = if i == 1 {
                "丢弃"
            } else if self.preview {
                "返回预览"
            } else {
                "取消"
            };
            s.label(s.rect(x, 100, width, 34), label, 14, fg, 500);
        }
        s.blit(dc);
    }
}
unsafe extern "system" fn prompt_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Prompt;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        // The owner clears this pointer before leaving its modal loop.
        let dialog = &*ptr;
        let hit = || {
            BUTTONS.iter().position(|&(x, w)| {
                let r = dialog.buffer.rect(x, 100, w, 34);
                (r.left..r.right).contains(&(lp as i16 as i32))
                    && (r.top..r.bottom).contains(&((lp >> 16) as i16 as i32))
            })
        };
        match msg {
            WM_CLOSE => dialog.result.set(Some(false)),
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                dialog.paint(dc);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_MOUSEMOVE => {
                if dialog.hover.replace(hit()) == hit() {
                    return 0;
                }
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                });
            }
            WM_MOUSELEAVE => dialog.hover.set(None),
            WM_LBUTTONDOWN => {
                dialog.pressed.set(hit());
                if hit().is_some() {
                    SetCapture(hwnd);
                }
            }
            WM_LBUTTONUP => {
                let pressed = dialog.pressed.take();
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                if let Some(i) = pressed
                    && hit() == Some(i)
                {
                    dialog.result.set(Some(i == 1));
                }
            }
            WM_CAPTURECHANGED => dialog.pressed.set(None),
            WM_KEYDOWN if lp & (1 << 30) == 0 => match wp as u16 {
                VK_ESCAPE => dialog.result.set(Some(false)),
                VK_TAB => dialog.focus.set(1 - dialog.focus.get()),
                VK_LEFT => dialog.focus.set(0),
                VK_RIGHT => dialog.focus.set(1),
                VK_RETURN | VK_SPACE => dialog.result.set(Some(dialog.focus.get() == 1)),
                _ => return 0,
            },
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        InvalidateRect(hwnd, null(), 0);
        0
    }
}

impl App {
    pub(super) fn confirm_discard(&self) -> bool {
        let win = &self.window;
        win.hide_hint();
        let (w, h) = (win.px(WIDTH), win.px(HEIGHT));
        let Ok(buffer) = Surface::new(w, h, win.scale) else {
            return false;
        };
        let theme = Theme::new(self.options.light);
        let dialog = Prompt {
            buffer,
            theme,
            preview: self.phase == Phase::Preview,
            focus: Cell::new(0),
            hover: Cell::new(None),
            pressed: Cell::new(None),
            result: Cell::new(None),
        };
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpszClassName: w!("ST.Recording.Discard"),
                lpfnWndProc: Some(prompt_proc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return false;
            }
            let mut r = RECT::default();
            GetWindowRect(win.hwnd, &mut r);
            let mut mon = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(win.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut mon,
            ) == 0
            {
                return false;
            }
            let work = mon.rcWork;
            let x = ((r.left + r.right - w) / 2).clamp(work.left, (work.right - w).max(work.left));
            let y = ((r.top + r.bottom - h) / 2).clamp(work.top, (work.bottom - h).max(work.top));
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.lpszClassName,
                w!("丢弃录屏"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                win.hwnd,
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return false;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&raw const dialog) as isize);
            Window::frame(hwnd, self.options.light, theme.bg, theme.text, theme.line);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            EnableWindow(win.hwnd, 0);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            let mut msg = MSG::default();
            while dialog.result.get().is_none() && !win.interrupted() {
                let ret = GetMessageW(&mut msg, null_mut(), 0, 0);
                if ret <= 0 {
                    if ret == 0 {
                        PostQuitMessage(msg.wParam as i32);
                    }
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            EnableWindow(win.hwnd, 1);
            DestroyWindow(hwnd);
            SetActiveWindow(win.hwnd);
        }
        dialog.result.get() == Some(true)
    }
}
