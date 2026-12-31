use crate::{Result, layout::Action, screen::Area};
use st_plugin_protocol::interactive::{self, Command, Event};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, Write},
    ptr::null_mut,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::w,
};

const HOST_STOP: u32 = WM_APP + 1;
const HOST_CANCEL: u32 = WM_APP + 2;
const KEYS: &[(u16, u32, Action)] = &[
    (VK_ESCAPE, 0, Action::Cancel),
    (VK_RETURN, 0, Action::Copy),
    (VK_Z, MOD_CONTROL, Action::Undo),
    (VK_S, MOD_CONTROL, Action::Save),
];
pub enum Input {
    Tick,
    Stop,
    Cancel,
    Display,
    Action(Action),
    Down(i32, i32),
    Up(i32, i32),
    Move(i32, i32),
    Leave,
    Wheel(i32),
    LostCapture,
}
thread_local! {
    static QUEUE:RefCell<VecDeque<Input>>=const{RefCell::new(VecDeque::new())};
}
fn push(input: Input) {
    QUEUE.with_borrow_mut(|q| q.push_back(input));
}
pub fn interrupted() -> bool {
    QUEUE.with_borrow(|q| {
        q.iter()
            .any(|i| matches!(i, Input::Stop | Input::Cancel | Input::Display))
    })
}
pub fn next() -> Input {
    loop {
        if let Some(input) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
            return input;
        }
        unsafe {
            let mut msg = MSG::default();
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                return Input::Cancel;
            }
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    unsafe {
        match msg {
            WM_MOUSEACTIVATE
                if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 =>
            {
                return MA_NOACTIVATE as _;
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                push(Input::Down(x, y));
            }
            WM_LBUTTONUP => {
                push(Input::Up(x, y));
                ReleaseCapture();
            }
            WM_CAPTURECHANGED => push(Input::LostCapture),
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
                push(Input::Move(x, y));
            }
            WM_MOUSELEAVE => push(Input::Leave),
            WM_MOUSEWHEEL => push(Input::Wheel((wp >> 16) as i16 as i32)),
            WM_HOTKEY => {
                if let Some(&(_, _, action)) = KEYS.get(wp.wrapping_sub(1)) {
                    push(Input::Action(action));
                }
            }
            WM_KEYDOWN if lp & (1 << 30) == 0 => {
                let ctrl = GetKeyState(VK_CONTROL as _) < 0;
                for &(key, modifier, action) in KEYS {
                    if wp == key as usize && ctrl == (modifier == MOD_CONTROL) {
                        push(Input::Action(action));
                    }
                }
            }
            WM_CLOSE | HOST_CANCEL | HOST_STOP | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                push(match msg {
                    HOST_STOP => Input::Stop,
                    WM_DISPLAYCHANGE | WM_DPICHANGED => Input::Display,
                    _ => Input::Cancel,
                });
                // A native Save As dialog has its own nested message loop.
                let popup = GetLastActivePopup(hwnd);
                if !popup.is_null() && popup != hwnd && GetWindow(popup, GW_OWNER) == hwnd {
                    PostMessageW(popup, WM_CLOSE, 0, 0);
                }
            }
            WM_TIMER if wp == 1 => {
                if IsWindowEnabled(hwnd) != 0 {
                    push(Input::Tick);
                }
            }
            WM_TIMER if wp == 2 => {
                if interactive::emit(Event::Heartbeat).is_err() {
                    push(Input::Cancel);
                }
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

pub struct Window {
    pub hwnd: HWND,
    pub dpi: f32,
    pub excluded: bool,
}
impl Window {
    pub fn open(screen: Area) -> Result<Self> {
        unsafe {
            let class = WNDCLASSW {
                lpszClassName: w!("ST.Scroll"),
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null_mut()),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err("无法注册长截图窗口");
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class.lpszClassName,
                w!("ST 长截图"),
                WS_POPUP,
                screen.x,
                screen.y,
                screen.w,
                screen.h,
                null_mut(),
                null_mut(),
                class.hInstance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err("无法创建长截图窗口");
            }
            let dpi = (GetDpiForWindow(hwnd) as f32 / 96.)
                .max(1.)
                .min(screen.w as f32 / 360.)
                .min(screen.h as f32 / 280.);
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            if !excluded {
                let error = GetLastError();
                let msg = format!(
                    "st.scroll: SetWindowDisplayAffinity failed ({error}), using outside controls"
                );
                let _ = writeln!(io::stderr(), "{msg}");
                let wide: Vec<_> = msg.encode_utf16().chain([0]).collect();
                windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringW(wide.as_ptr());
            }
            Ok(Self {
                hwnd,
                dpi,
                excluded,
            })
        }
    }
    pub fn start(&self) -> Result<()> {
        let target = self.hwnd as usize;
        std::thread::Builder::new()
            .name("st-controls".into())
            .spawn(move || {
                let mut input = io::stdin().lock();
                loop {
                    let msg = match interactive::command(&mut input) {
                        Ok(Command::Stop) => HOST_STOP,
                        _ => HOST_CANCEL,
                    };
                    if unsafe { PostMessageW(target as HWND, msg, 0, 0) } == 0 || msg == HOST_CANCEL
                    {
                        break;
                    }
                }
            })
            .map_err(|_| "无法建立控制通道")?;
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            if SetTimer(self.hwnd, 1, 100, None) == 0 || SetTimer(self.hwnd, 2, 4000, None) == 0 {
                return Err("无法启动采集定时器");
            }
        }
        self.keys(true);
        Ok(())
    }
    pub fn keys(&self, on: bool) {
        unsafe {
            for (i, &(key, modifier, _)) in KEYS.iter().enumerate() {
                if on {
                    RegisterHotKey(self.hwnd, i as i32 + 1, modifier | MOD_NOREPEAT, key as u32);
                } else {
                    UnregisterHotKey(self.hwnd, i as i32 + 1);
                }
            }
        }
    }
    pub fn editor(&self) {
        self.keys(false);
        unsafe {
            KillTimer(self.hwnd, 1);
            if self.excluded {
                SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
            }
            let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                self.hwnd,
                GWL_EXSTYLE,
                ((style & !(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)) | WS_EX_APPWINDOW) as i32,
            );
            SetWindowPos(
                self.hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.keys(false);
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
