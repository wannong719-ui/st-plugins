#![windows_subsystem = "windows"]
mod editor;
mod layout;
mod output;
mod paint;
mod screen;
mod window;
use editor::Editor;
use layout::{Action, Layout};
use screen::{Area, Capture, Dib};
use st_capture_tools::stitch::{Progress, Stitch};
use st_plugin_protocol::interactive::{self, Event};
use std::{io, process::ExitCode};
use window::{Input, Window};
use windows_sys::Win32::{Graphics::Dwm::DwmFlush, UI::HiDpi::*};
type Result<T> = std::result::Result<T, &'static str>;

struct App {
    window: Window,
    frame: Dib,
    layout: Layout,
    light: bool,
    capture: Option<Capture>,
    stitch: Stitch,
    editor: Option<Editor>,
    hover: Option<Action>,
    pressed: Option<Action>,
    warning: Option<&'static str>,
}
impl App {
    fn draw(&mut self) -> Result<()> {
        self.layout = Layout::new(
            self.layout.screen,
            self.layout.hole,
            self.window.dpi,
            self.stitch.dimensions(),
            self.editor.as_ref(),
            self.window.excluded,
        );
        self.present()
    }
    fn present(&mut self) -> Result<()> {
        paint::Panel {
            layout: &self.layout,
            stitch: &self.stitch,
            edit: self.editor.as_ref(),
            light: self.light,
            hover: self.hover,
            warning: self.warning,
        }
        .paint(&mut self.frame)?;
        self.frame.present(self.window.hwnd)
    }
    fn sample(&mut self) -> Result<bool> {
        let Some(capture) = &mut self.capture else {
            return Ok(false);
        };
        let Some(frame) = capture.read()? else {
            return Ok(false);
        };
        let before = self.warning;
        let had_undo = self.stitch.can_undo();
        self.warning = match self.stitch.append(&frame) {
            Ok(Progress::Appended | Progress::Prepended | Progress::Repositioned) => {
                self.warning = None;
                // In compatibility mode a full monitor may have no visible UI.
                return Ok(self.layout.preview.is_some()
                    || (self.layout.bar.is_some() && had_undo != self.stitch.can_undo())
                    || (self.layout.hint.is_some() && before.is_some()));
            }
            Ok(Progress::Unchanged) => None,
            Ok(Progress::NoMatch) => Some("请滚回已截区域，再慢慢滚动"),
            Err(msg) => Some(msg),
        };
        Ok(self.layout.hint.is_some() && before != self.warning)
    }
    fn stop(&mut self) -> Result<()> {
        if self.capture.take().is_some() {
            interactive::emit(Event::Stopped)?;
        }
        Ok(())
    }
    fn edit(&mut self) -> Result<()> {
        if self.editor.is_none() {
            self.window.editor();
            self.stop()?;
            self.editor = Some(Editor::new(
                self.layout.screen,
                self.stitch.dimensions(),
                self.window.dpi,
            ));
            self.hover = None;
            self.warning = None;
        }
        Ok(())
    }
    fn output(&mut self, save: bool) -> Result<bool> {
        let path = if save {
            self.window.keys(false);
            let dialog = output::choose(self.window.hwnd);
            if self.capture.is_some() {
                self.window.keys(true);
            }
            unsafe {
                DwmFlush();
            }
            if window::interrupted() {
                return Ok(false);
            }
            let Some(path) = dialog? else {
                return Ok(false);
            };
            Some(path)
        } else {
            None
        };
        let annotated;
        let pixels = if let Some(e) = &self.editor {
            annotated = e.export(&self.stitch)?;
            &annotated[..]
        } else {
            self.stitch.pixels()
        };
        if let Some(path) = path {
            output::save(&path, self.stitch.dimensions(), pixels)?;
        } else {
            output::copy(self.window.hwnd, self.stitch.dimensions(), pixels)?;
        }
        Ok(true)
    }
    fn run(&mut self) -> Result<bool> {
        loop {
            let action = match window::next() {
                Input::Cancel => return Ok(false),
                Input::Display => return Err("显示器布局已变更，请重新框选"),
                Input::Stop => {
                    self.edit()?;
                    None
                }
                Input::Tick => {
                    match self.sample() {
                        Ok(false) => continue,
                        Ok(true) => (),
                        Err(msg) => {
                            self.edit()?;
                            self.warning = Some(msg);
                        }
                    }
                    None
                }
                Input::Down(x, y) => {
                    self.pressed = self.layout.hit(x, y);
                    if let Some(e) = &mut self.editor
                        && e.view.contains(x, y)
                    {
                        e.begin(x, y);
                    }
                    continue;
                }
                Input::Up(x, y) => {
                    if let Some(e) = &mut self.editor {
                        e.drag(x, y);
                        e.finish();
                    }
                    self.pressed
                        .take()
                        .filter(|&a| Some(a) == self.layout.hit(x, y))
                }
                Input::LostCapture => {
                    self.pressed = None;
                    if let Some(e) = &mut self.editor {
                        e.finish();
                    }
                    continue;
                }
                Input::Move(x, y) => {
                    let hover = self.layout.hit(x, y);
                    let drawing = self.editor.as_mut().is_some_and(|e| e.drag(x, y));
                    if self.hover == hover && !drawing {
                        continue;
                    }
                    self.hover = hover;
                    None
                }
                Input::Leave => {
                    if self.hover.take().is_none() {
                        continue;
                    }
                    None
                }
                Input::Wheel(delta) => {
                    let Some(e) = &mut self.editor else {
                        continue;
                    };
                    e.wheel(delta);
                    None
                }
                Input::Action(action) => Some(action),
            };
            // Include the last scroll even when the user finishes between ticks.
            // A tray stop above must never trigger another desktop read.
            if matches!(action, Some(Action::Edit | Action::Save | Action::Copy))
                && let Err(msg) = self.sample()
            {
                self.edit()?;
                self.warning = Some(msg);
                self.draw()?;
                continue;
            }
            match action {
                Some(Action::Cancel) => return Ok(false),
                Some(Action::Edit) => self.edit()?,
                Some(Action::Draw(tool)) => {
                    if let Some(e) = &mut self.editor {
                        e.tool = tool;
                    }
                }
                Some(Action::Undo) => {
                    if let Some(e) = &mut self.editor {
                        e.undo();
                    } else if self.stitch.undo() {
                        self.warning = Some("已撤销，请回滚到上次拼接处");
                    }
                }
                Some(Action::Save | Action::Copy) => {
                    self.hover = None;
                    match self.output(action == Some(Action::Save)) {
                        Ok(true) => {
                            self.stop()?;
                            return Ok(true);
                        }
                        Ok(false) => (),
                        Err(msg) => self.warning = Some(msg),
                    }
                }
                None => (),
            }
            self.draw()?;
        }
    }
}
fn run() -> Result<bool> {
    let request = interactive::start(io::stdin().lock()).map_err(|_| "长截图选区无效")?;
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (screen, region) = Area::monitor(request.region)?;
    let window = Window::open(screen)?;
    let hole = Area::new(region.x - screen.x, region.y - screen.y, region.w, region.h);
    let mut capture = Capture::new(region)?;
    let frame = Dib::new(screen.w, screen.h)?;
    interactive::emit(Event::Ready)?;
    // The explicit F8 / toolbar action is the user's confirmation.
    unsafe {
        DwmFlush();
    }
    let stitch = Stitch::new(capture.read()?.ok_or("无法读取首帧")?)?;
    let layout = Layout::new(
        screen,
        hole,
        window.dpi,
        stitch.dimensions(),
        None,
        window.excluded,
    );
    let mut app = App {
        window,
        frame,
        layout,
        light: request
            .settings
            .get("st_appearance")
            .is_some_and(|s| s == "light"),
        capture: Some(capture),
        stitch,
        editor: None,
        hover: None,
        pressed: None,
        warning: None,
    };
    app.present()?;
    app.window.start()?;
    interactive::emit(Event::Recording)?;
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
