//! Preview-only controls. The recording toolbar remains a small layered window.
use super::*;
use crate::clipboard;
use std::thread::JoinHandle;

enum Output {
    Image(Vec<u8>),
    File(tempfile::TempPath),
}

#[derive(Default)]
pub(super) struct Controls {
    drag: Option<i64>,
    drag_playing: bool,
    last_seek: Option<Instant>,
    down: Option<(i32, i32, Instant)>,
    click: Option<(Instant, bool)>,
    flash: Option<Instant>,
    over_track: bool,
    message: Option<(&'static str, bool, Instant)>,
    task: Option<JoinHandle<Failure<Output>>>,
}

fn clock(time: i64, duration: i64) -> String {
    let seconds = time / SECOND;
    if duration >= 3600 * SECOND {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!(
            "{:02}:{:02}.{}",
            seconds / 60,
            seconds % 60,
            time / (SECOND / 10) % 10
        )
    }
}

// Match ST's popup::Theme, including its appearance override.
#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub(super) bg: u32,
    pub(super) text: u32,
    pub(super) muted: u32,
    pub(super) line: u32,
    pub(super) hover: u32,
    pub(super) accent: u32,
    pub(super) tint: u32,
    pub(super) danger: u32,
    stage: u32,
}
impl Theme {
    pub(super) fn new(light: bool) -> Self {
        if light {
            Self {
                bg: 0xffffff,
                text: 0x192338,
                muted: 0x5c6880,
                line: 0xe2e7ef,
                hover: 0xf1f4fa,
                accent: 0x4157db,
                tint: 0xe9edff,
                danger: 0xc03347,
                stage: 0xeff2f8,
            }
        } else {
            Self {
                bg: 0x22242a,
                text: 0xf4f5fa,
                muted: 0xb3bbca,
                line: 0x3c404a,
                hover: 0x333740,
                accent: 0xa3b3ff,
                tint: 0x343e64,
                danger: 0xff92a0,
                stage: 0x15171d,
            }
        }
    }
}
const TRACK_PAD: i32 = 20;
impl App {
    pub(super) fn apply_frame(&self) {
        let t = Theme::new(self.options.light);
        Window::frame(self.window.hwnd, self.options.light, t.bg, t.text, t.line);
    }
    pub(super) fn player_buttons(&self) -> Vec<Button> {
        use Key::*;
        let w = self.window.width;
        let bottom = self.window.height - 48;
        let mut b = vec![];
        let mut add = |key, x, y, width| b.push(Button { key, x, y, width });
        add(Minimize, w - 110, 4, STEP);
        add(Zoom, w - 76, 4, STEP);
        add(Close, w - 42, 4, STEP);
        add(Play, 9, bottom, 38);
        let wide = w >= 620;
        add(
            Snapshot,
            w - if wide { 274 } else { 182 },
            bottom,
            if wide { 80 } else { 40 },
        );
        add(
            CopyFile,
            w - if wide { 192 } else { 140 },
            bottom,
            if wide { 90 } else { 40 },
        );
        add(Save, w - 92, bottom, 80);
        b
    }
    fn available(&self) -> bool {
        matches!(self.preview, Some(Preview::Movie(_) | Preview::Gif(_)))
    }
    pub(super) fn player_disabled(&self, key: Key) -> bool {
        use Key::*;
        (matches!(key, Play | Snapshot) && !self.available())
            || (self.player.task.is_some() && matches!(key, Snapshot | CopyFile | Save))
    }
    fn duration(&self) -> i64 {
        self.preview.as_ref().map_or(0, Preview::duration).max(1)
    }
    fn time_at(&self, x: i32) -> i64 {
        let len = self.window.width - 2 * TRACK_PAD;
        self.duration() * i64::from((x - TRACK_PAD).clamp(0, len)) / i64::from(len)
    }
    fn position(&self) -> i64 {
        self.player
            .drag
            .unwrap_or_else(|| self.preview.as_ref().map_or(0, Preview::position))
    }
    pub(super) fn paint_player(&self, s: &Surface, buttons: &[Button]) {
        let (w, h) = (self.window.width, self.window.height);
        let t = Theme::new(self.options.light);
        s.fill(s.rect(0, 0, w, h), 0, t.bg);
        s.logo(15, 13, 20);
        s.left(s.rect(44, 3, 82, 40), "录屏预览", 16, t.text, 600);
        s.fill(s.rect(125, 16, 1, 14), 0, t.line);
        let kind = if self.options.gif() {
            "GIF"
        } else if self.options.hevc {
            "MP4 · H.265"
        } else {
            "MP4 · H.264"
        };
        let fps = if w >= 570 {
            format!("   ·   {} FPS", self.options.rate())
        } else {
            String::new()
        };
        let mut info = format!(
            "{kind}   ·   {} × {}{fps}   ·   {:.2} MB",
            self.area.w,
            self.area.h,
            self.size as f64 / 1_000_000.
        );
        if let Some(key @ (Key::CopyFile | Key::Snapshot | Key::Play | Key::Save)) = self.hover {
            info = self.hint(key);
        }
        s.left(s.rect(139, 3, w - 255, 40), &info, 12, t.muted, 400);
        let stage = s.rect(12, 46, w - 24, h - 124);
        self.window.set_stage(self.available().then_some(stage));
        s.fill(stage, 8, t.stage);
        if self.available() {
            if let Some(p) = &self.preview {
                p.paint(s.dc, self.video_rect());
            }
        } else {
            s.label(
                s.rect(12, 46, w - 24, h - 124),
                "系统无法播放此编码，仍可复制或保存文件",
                14,
                t.muted,
                400,
            );
        }
        let duration = self.duration();
        let pos = self.position().clamp(0, duration);
        let len = w - 2 * TRACK_PAD;
        let progress = (i64::from(len) * pos / duration) as i32;
        let cy = h - 61;
        s.fill(s.rect(TRACK_PAD, cy - 2, len, 4), 2, t.line);
        if self.available() {
            if progress > 0 {
                s.fill(s.rect(TRACK_PAD, cy - 2, progress, 4), 2, t.accent);
            }
            let r = if self.player.drag.is_some() || self.player.over_track {
                7
            } else {
                5
            };
            s.fill(
                s.rect(TRACK_PAD + progress - r, cy - r, 2 * r, 2 * r),
                r,
                t.accent,
            );
        }
        let feedback = self
            .player
            .message
            .filter(|m| m.2.elapsed() < Duration::from_millis(2300));
        let width = buttons.iter().find(|b| b.key == Key::Snapshot).unwrap().x - 58;
        if let Some((msg, err, _)) = feedback {
            s.left(
                s.rect(54, h - 48, width, ROW),
                msg,
                13,
                if err { t.danger } else { t.accent },
                500,
            );
        } else if self.player.task.is_some() {
            s.left(
                s.rect(54, h - 48, width, ROW),
                "正在复制…",
                13,
                t.muted,
                400,
            );
        } else if self.available() {
            let cur = clock(pos, duration);
            let end = clock(duration, duration);
            let slot = if duration >= 3600 * SECOND { 80 } else { 63 };
            s.left(s.rect(53, h - 48, slot, ROW), &cur, 13, t.text, 600);
            s.left(
                s.rect(53 + slot, h - 48, 100, ROW),
                &format!("/   {end}"),
                13,
                t.muted,
                400,
            );
        }
        for b in buttons {
            self.player_button(s, b, t);
        }
    }

    fn player_button(&self, s: &Surface, b: &Button, t: Theme) {
        use Key::*;
        let (x, y, w, key) = (b.x, b.y, b.width, b.key);
        let hover = Some(key) == self.hover;
        let disabled = self.disabled(key);
        let bg = if disabled {
            t.bg
        } else if hover && self.pressed == Some(key) {
            t.line
        } else if key == Save {
            if hover { t.accent } else { t.tint }
        } else if hover {
            t.hover
        } else {
            t.bg
        };
        let fg = if disabled {
            t.line
        } else if key == Close && hover {
            t.danger
        } else if key == Save {
            if hover { t.bg } else { t.accent }
        } else if key == Play {
            t.accent
        } else {
            t.text
        };
        if bg != t.bg {
            s.fill(s.rect(x + 2, y + 3, w - 4, ROW - 6), 6, bg);
        }
        let (symbol, label) = match key {
            Close => (Symbol::Close, ""),
            Minimize => (Symbol::Minimize, ""),
            Zoom => (Symbol::Maximize(self.window.maximized()), ""),
            Play => (
                if self.playing() {
                    Symbol::Pause
                } else {
                    Symbol::Play
                },
                "",
            ),
            Snapshot => (Symbol::Camera, if w > 40 { "截帧" } else { "" }),
            CopyFile => (Symbol::Copy, if w > 40 { "复制文件" } else { "" }),
            Save => (Symbol::Save, "保存"),
            _ => unreachable!(),
        };
        if label.is_empty() {
            s.symbol(s.rect(x, y, w, ROW), symbol, fg);
        } else {
            let left = x + (w - 24 - 13 * label.chars().count() as i32) / 2;
            s.symbol(s.rect(left, y, 18, ROW), symbol, fg);
            s.left(
                s.rect(left + 24, y, x + w - left - 24, ROW),
                label,
                13,
                fg,
                500,
            );
        }
    }
    pub(super) fn pause_preview(&mut self) {
        if self.playing()
            && let Some(p) = &mut self.preview
        {
            let _ = p.toggle();
        }
    }
    pub(super) fn feedback(&mut self, result: Failure<&'static str>) {
        self.player.message = Some((
            result.unwrap_or_else(|e| e),
            result.is_err(),
            Instant::now(),
        ));
        self.dirty = true;
    }
    pub(super) fn copy(&mut self, snapshot: bool) {
        let path = self.path();
        let area = self.area;
        let ext = self.options.extension();
        let position = self.position().min(self.duration() - 1);
        if snapshot {
            self.pause_preview();
            if let Some(pixels) = self.preview.as_ref().and_then(Preview::gif_pixels) {
                let result = clipboard::image(self.window.hwnd, area, pixels);
                self.feedback(result.map(|_| "当前帧已复制"));
                return;
            }
        }
        self.player.message = None;
        match std::thread::Builder::new()
            .name("st-copy".into())
            .spawn(move || {
                if snapshot {
                    crate::media::frame(&path, position, area)
                        .map(Output::Image)
                        .map_err(|_| "无法读取当前帧")
                } else {
                    clipboard::stage(&path, ext)
                        .map(Output::File)
                        .map_err(|_| "无法复制录制文件")
                }
            }) {
            Ok(task) => self.player.task = Some(task),
            Err(_) => self.feedback(Err("无法启动复制任务")),
        }
    }
    pub(super) fn toggle_playback(&mut self) {
        let playing = self.playing();
        if let Some(p) = &mut self.preview {
            match p.toggle() {
                Ok(()) => {
                    self.window.playback_flash(!playing);
                    self.player.flash = Some(Instant::now());
                }
                Err(e) => self.feedback(Err(e)),
            }
        }
    }

    pub(super) fn poll_player(&mut self) {
        if self
            .player
            .flash
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(400))
        {
            self.window.hide_hint();
            self.player.flash = None;
        }
        // Windows sends the first button-up before it knows about a double
        // click. Don't start audio or pause playback on the way to maximizing.
        if let Some((due, was_playing)) = self.player.click
            && Instant::now() >= due
        {
            self.player.click = None;
            if self.available() && self.playing() == was_playing {
                self.toggle_playback();
                self.dirty = true;
            }
        }
        if self
            .player
            .message
            .is_some_and(|m| m.2.elapsed() >= Duration::from_millis(2300))
        {
            self.player.message = None;
            self.dirty = true;
        }
        if self
            .player
            .task
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            let task = self.player.task.take().unwrap();
            let hwnd = self.window.hwnd;
            let result =
                task.join()
                    .unwrap_or(Err("无法完成复制"))
                    .and_then(|output| match output {
                        Output::File(file) => clipboard::file(hwnd, file).map(|_| "文件已复制"),
                        Output::Image(image) => {
                            clipboard::image(hwnd, self.area, &image).map(|_| "当前帧已复制")
                        }
                    });
            self.feedback(result);
        }
    }
    fn seek(&mut self, time: i64) {
        if let Some(p) = &mut self.preview {
            if let Err(e) = p.seek(time) {
                self.feedback(Err(e));
            }
            self.dirty = true;
        }
    }
    fn finish_seek(&mut self, time: i64) {
        self.player.drag = None;
        self.seek(time);
        // If the video reached its end during a long drag, restore playback.
        if self.player.drag_playing
            && !self.playing()
            && let Some(p) = &mut self.preview
            && let Err(e) = p.toggle()
        {
            self.feedback(Err(e));
        }
    }
    pub(super) fn player_input(&mut self, input: &Input) -> Failure<bool> {
        if matches!(
            input,
            Input::Down(..)
                | Input::VideoDoubleClick
                | Input::Key(_)
                | Input::Copy(_)
                | Input::Close
                | Input::Resize
        ) {
            self.player.click = None;
            self.player.down = None;
        }
        let logical = |x| self.window.logical(x);
        let available = self.available();
        let track = |x, y| {
            available
                && (logical(y) - (self.window.height - 61)).abs() <= 11
                && (9..self.window.width - 9).contains(&logical(x))
        };
        match *input {
            Input::Resize => {
                self.window.sync_size()?;
                if let Some(p) = &self.preview {
                    p.resize(self.video_rect());
                }
                self.dirty = true;
            }
            Input::Key(VK_SPACE) if self.player.drag.is_some() => {}
            Input::Copy(snapshot) if self.player.drag.is_none() => {
                self.choose(if snapshot {
                    Key::Snapshot
                } else {
                    Key::CopyFile
                })?;
            }
            Input::Key(VK_LEFT | VK_RIGHT) if self.available() => {
                let delta = if matches!(input, Input::Key(VK_LEFT)) {
                    -SECOND
                } else {
                    SECOND
                };
                self.seek(self.position() + delta);
            }
            Input::VideoDoubleClick => {
                self.pressed = None;
                self.window.hide_hint();
                self.window.zoom();
            }
            Input::Down(x, y) if crate::window::on_stage(x, y) => {
                self.window.hide_hint();
                self.pressed = None;
                self.player.down = Some((x, y, Instant::now()));
            }
            Input::Up(x, y) if self.player.down.is_some() => {
                let (sx, sy, start) = self.player.down.take().unwrap();
                if crate::window::on_stage(x, y)
                    && (sx - x).abs().max((sy - y).abs()) <= self.window.px(5)
                {
                    let delay = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
                    self.player.click = Some((start + delay, self.playing()));
                }
            }
            Input::Down(x, y) if track(x, y) => {
                let time = self.time_at(logical(x));
                self.player.drag = Some(time);
                self.player.drag_playing = self.playing();
                self.player.last_seek = None;
                self.window.hide_hint();
                self.pressed = None;
                self.hover = None;
                self.dirty = true;
            }
            Input::Move(x, _) if self.player.drag.is_some() => {
                let time = self.time_at(logical(x));
                self.player.drag = Some(time);
                // Coalesce asynchronous MFPlay seeks while the pointer moves.
                if self.options.gif()
                    || self
                        .player
                        .last_seek
                        .is_none_or(|last| last.elapsed() >= Duration::from_millis(100))
                {
                    self.player.last_seek = Some(Instant::now());
                    self.seek(time);
                }
                self.dirty = true;
            }
            Input::Up(x, _) if self.player.drag.is_some() => {
                let time = self.time_at(logical(x));
                self.finish_seek(time);
            }
            Input::LostCapture => {
                self.player.down = None;
                if let Some(time) = self.player.drag {
                    self.finish_seek(time);
                }
                self.pressed = None;
            }
            Input::Move(x, y) => {
                if let Some((sx, sy, _)) = self.player.down
                    && (sx - x).abs().max((sy - y).abs()) > self.window.px(5)
                {
                    self.player.down = None;
                }
                let over = track(x, y);
                if self.player.over_track != over {
                    self.player.over_track = over;
                    self.dirty = true;
                }
                return Ok(false);
            }
            Input::Leave => {
                self.player.over_track = false;
                return Ok(false);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
