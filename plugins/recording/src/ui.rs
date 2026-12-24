mod discard;
mod player;
use crate::{
    Area, Failure, Options,
    draw::*,
    options::{Format, GIF_RATES, QUALITY, RATES},
    preview::Preview,
    record::{Action, Job, Notice, SECOND},
    window::{Anchor, Input, Window},
};
use st_plugin_protocol::interactive::{Event, emit};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::RECT, UI::Input::KeyboardAndMouse::*};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Setup,
    Countdown,
    Opening,
    Recording,
    Paused,
    Closing,
    Preview,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Mp4,
    Gif,
    Settings,
    Edit(Field),
    Select(usize),
    Back,
    System,
    Mic,
    Record,
    Pause,
    Stop,
    Play,
    CopyFile,
    Snapshot,
    Minimize,
    Zoom,
    Save,
    Close,
    Cursor,
    Countdown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Codec,
    Rate,
    Quality,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Panel {
    #[default]
    Closed,
    Settings,
    Choices(Field),
}

#[derive(Clone, Copy)]
struct Button {
    key: Key,
    x: i32,
    y: i32,
    width: i32,
}
impl Button {
    fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + ROW).contains(&y)
    }
    fn center(&self) -> i32 {
        self.x + self.width / 2
    }
}

const PAD: i32 = 5;
const GRIP: i32 = 18;
const FORMATS: i32 = 86;
const GAP: i32 = 4;

pub struct App {
    // Release worker and playback handles before the temporary directory or HWND.
    job: Option<Job>,
    preview: Option<Preview>,
    player: player::Controls,
    temp: tempfile::TempDir,
    window: Window,
    area: Area,
    options: Options,
    mp4: bool,
    hevc: bool,
    phase: Phase,
    since: Instant,
    ticks: i64,
    size: u64,
    panel: Panel,
    hover: Option<Key>,
    pressed: Option<Key>,
    pending: bool,
    discard_on_pause: bool,
    stopping: bool,
    dirty: bool,
}

impl App {
    pub fn new(
        window: Window,
        area: Area,
        options: Options,
        mp4: bool,
        hevc: bool,
    ) -> Failure<Self> {
        let temp = tempfile::Builder::new()
            .prefix("st-recording-")
            .tempdir()
            .map_err(|_| "无法创建录屏临时目录")?;
        Ok(Self {
            window,
            area,
            options,
            mp4,
            hevc,
            phase: Phase::Setup,
            since: Instant::now(),
            ticks: 0,
            size: 0,
            job: None,
            preview: None,
            player: Default::default(),
            temp,
            panel: Panel::Closed,
            hover: None,
            pressed: None,
            pending: false,
            discard_on_pause: false,
            stopping: false,
            dirty: true,
        })
    }
    fn path(&self) -> PathBuf {
        self.temp
            .path()
            .join(format!("recording.{}", self.options.extension()))
    }
    fn video_rect(&self) -> RECT {
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        let s = (self.window.px(self.window.width - 24) as f32 / w)
            .min(self.window.px(self.window.height - 124) as f32 / h);
        let (w, h) = ((s * w).round() as i32, (s * h).round() as i32);
        rect(
            (self.window.px(self.window.width) - w) / 2,
            self.window.px(46) + (self.window.px(self.window.height - 124) - h) / 2,
            w,
            h,
        )
    }
    fn resize(&mut self) -> Failure<()> {
        if self.phase != Phase::Setup {
            self.panel = Panel::Closed;
        }
        let (width, height) = match self.phase {
            Phase::Setup => {
                let count = if self.options.gif() { 5 } else { 7 };
                let width = PAD * 2 + GRIP + FORMATS + count * STEP;
                (
                    width,
                    if self.panel == Panel::Closed {
                        ROW
                    } else {
                        ROW * 2 + GAP
                    },
                )
            }
            Phase::Preview => (760, 538),
            Phase::Recording | Phase::Paused => (PAD * 2 + GRIP + 104 + STEP * 3, ROW),
            _ => (212, ROW),
        };
        let anchor = match self.phase {
            Phase::Setup => Anchor::Formats,
            Phase::Preview => Anchor::Preview,
            _ => Anchor::Transport,
        };
        self.window.resize(width, height, anchor)?;
        self.hover = None;
        self.pressed = None;
        self.dirty = true;
        Ok(())
    }

    fn buttons(&self) -> Vec<Button> {
        use Key::*;
        let mut b = Vec::with_capacity(16);
        let mut row = |mut x: i32, y, items: &[(Key, i32)]| {
            for &(key, width) in items {
                b.push(Button { key, x, y, width });
                x += width;
            }
        };
        let w = self.window.width;
        let y = self.window.bar_y;
        match self.phase {
            Phase::Setup => {
                row(PAD + GRIP, y, &[(Mp4, 46), (Gif, FORMATS - 46)]);
                if !self.options.gif() {
                    row(PAD + GRIP + FORMATS, y, &[(System, STEP), (Mic, STEP)]);
                }
                row(
                    w - PAD - 5 * STEP,
                    y,
                    &[
                        (Cursor, STEP),
                        (Countdown, STEP),
                        (Settings, STEP),
                        (Close, STEP),
                        (Record, STEP),
                    ],
                );
                let second = ROW + GAP - y;
                match self.panel {
                    Panel::Closed => (),
                    Panel::Settings => {
                        let third = (w - 2 * PAD) / 3;
                        row(
                            PAD,
                            second,
                            &[
                                (Edit(Field::Codec), third),
                                (Edit(Field::Rate), third),
                                (Edit(Field::Quality), third),
                            ],
                        );
                    }
                    Panel::Choices(field) => {
                        let count = match field {
                            Field::Codec => 2,
                            Field::Rate => self.rates().len(),
                            Field::Quality => QUALITY.len(),
                        };
                        let mut left = PAD;
                        if !self.options.gif() {
                            row(left, second, &[(Back, STEP)]);
                            left += STEP;
                        }
                        let slot = (w - left - PAD) / count as i32;
                        for i in 0..count {
                            row(left + i as i32 * slot, second, &[(Select(i), slot)]);
                        }
                    }
                }
            }
            Phase::Paused | Phase::Recording => row(
                w - PAD - 3 * STEP,
                y,
                &[(Pause, STEP), (Close, STEP), (Stop, STEP)],
            ),
            Phase::Preview => return self.player_buttons(),
            _ => row(w - PAD - STEP, y, &[(Close, STEP)]),
        }
        b
    }

    fn rates(&self) -> &'static [u32] {
        if self.options.gif() { GIF_RATES } else { RATES }
    }
    fn selected(&self, key: Key) -> bool {
        let o = self.options;
        match key {
            Key::Mp4 => !o.gif(),
            Key::Gif => o.gif(),
            Key::Mic => o.mic,
            Key::System => o.system,
            Key::Cursor => o.cursor,
            Key::Countdown => o.countdown,
            Key::Settings => self.panel != Panel::Closed,
            Key::Select(i) => match self.panel {
                Panel::Choices(Field::Codec) => o.hevc as usize == i,
                Panel::Choices(Field::Rate) => self.rates()[i] == o.rate(),
                Panel::Choices(Field::Quality) => o.quality == i,
                _ => false,
            },
            _ => false,
        }
    }
    fn disabled(&self, key: Key) -> bool {
        (self.phase == Phase::Preview && self.player_disabled(key))
            || (key == Key::Mp4 && !self.mp4)
            || (key == Key::Select(1) && self.panel == Panel::Choices(Field::Codec) && !self.hevc)
    }

    fn hint(&self, key: Key) -> String {
        use Key::*;
        let toggle = |label: &str| {
            format!(
                "{label} · {}",
                if self.selected(key) {
                    "已开启"
                } else {
                    "已关闭"
                }
            )
        };
        let o = self.options;
        match key {
            Mp4 if !self.mp4 => "需要 Windows 媒体功能包".into(),
            Mp4 => "录制 MP4 视频".into(),
            Gif => "录制 GIF 动图（无声）".into(),
            System => toggle("系统声音"),
            Mic => toggle("麦克风"),
            Cursor => toggle("录制鼠标"),
            Countdown => toggle("倒计时 3 秒"),
            Settings if self.selected(key) => "收起设置".into(),
            Settings if o.gif() => format!("帧率设置 · {} FPS", o.rate()),
            Settings => format!(
                "视频设置 · {} · {} FPS · {}",
                if o.hevc { "H.265" } else { "H.264" },
                o.rate(),
                QUALITY[o.quality]
            ),
            Edit(Field::Codec) => "视频编码".into(),
            Edit(Field::Rate) => "视频帧率".into(),
            Edit(Field::Quality) => "视频画质".into(),
            Select(_) if self.disabled(key) => "此设备不支持 H.265 硬件编码".into(),
            Select(i) => match self.panel {
                Panel::Choices(Field::Rate) => format!("{} FPS", self.rates()[i]),
                Panel::Choices(Field::Codec) => if i == 0 {
                    "H.264 · 兼容性好"
                } else {
                    "H.265 · 文件更小"
                }
                .into(),
                _ => format!("{}画质", QUALITY[i]),
            },
            Back => "返回视频设置".into(),
            Record => format!("开始录制（空格） · {} × {}", self.area.w, self.area.h),
            Pause if self.phase == Phase::Paused => "继续录制（空格）".into(),
            Pause => "暂停录制（空格）".into(),
            Stop => "停止并预览（Enter）".into(),
            Play if self.playing() => "暂停播放（空格）".into(),
            Play => "播放（空格）".into(),
            Save => "另存为（Enter）".into(),
            CopyFile => "复制文件（Ctrl+C）".into(),
            Snapshot => "复制当前帧（Ctrl+Shift+C）".into(),
            Zoom if self.window.maximized() => "还原".into(),
            Zoom => "最大化".into(),
            Minimize => "最小化".into(),
            Close if self.phase == Phase::Preview => "关闭预览（Esc）".into(),
            Close if matches!(self.phase, Phase::Setup | Phase::Opening | Phase::Countdown) => {
                "取消（Esc）".into()
            }
            Close => "丢弃录制（Esc）".into(),
        }
    }
    fn show_hint(&self) {
        if let Some(b) = self.buttons().iter().find(|b| Some(b.key) == self.hover) {
            if self.phase != Phase::Preview {
                self.window.hint(b.center(), b.y > 0, &self.hint(b.key));
            }
        } else {
            self.window.hide_hint();
        }
    }

    fn playing(&self) -> bool {
        self.preview.as_ref().is_some_and(Preview::playing)
    }
    fn clock(&self) -> String {
        let mut ticks = self.ticks;
        if self.phase == Phase::Recording {
            ticks += (self.since.elapsed().as_nanos() / 100) as i64;
        }
        let seconds = ticks / SECOND;
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }

    fn paint(&self) -> Failure<()> {
        let w = self.window.width;
        let h = self.window.height;
        let buttons = self.buttons();
        if self.phase == Phase::Preview {
            return self.window.render(|s| self.paint_player(s, &buttons));
        }
        self.window.render(|s| {
            s.fill(s.rect(0, 0, w, h), 0, BAR);
            let y = self.window.bar_y;
            let separator = |x| s.fill(s.rect(x, y + 8, 1, 22), 0, DIVIDER);
            if self.phase != Phase::Preview {
                for x in [10, 14] {
                    for dy in [14, 18, 22] {
                        s.fill(s.rect(x, y + dy, 2, 2), 1, DISABLED);
                    }
                }
            }
            match self.phase {
                Phase::Setup => {
                    separator(PAD + GRIP + FORMATS);
                    separator(w - PAD - STEP * 2);
                }
                Phase::Paused | Phase::Recording => {
                    let paused = self.phase == Phase::Paused;
                    if paused {
                        for x in [30, 35] {
                            s.fill(s.rect(x, 14, 3, 10), 1, AMBER);
                        }
                    } else {
                        s.symbol(s.rect(29, 14, 10, 10), Symbol::Dot, RED);
                    }
                    s.label(
                        s.rect(41, 0, 82, ROW),
                        &self.clock(),
                        15,
                        if paused { AMBER } else { TEXT },
                        600,
                    );
                    separator(w - PAD - STEP * 3);
                }
                _ => {
                    let title = match self.phase {
                        Phase::Countdown => format!(
                            "{} 秒后开始录制",
                            3u64.saturating_sub(self.since.elapsed().as_secs())
                        ),
                        Phase::Opening => "正在准备录制…".into(),
                        _ => "正在生成预览…".into(),
                    };
                    s.icon(s.rect(24, 0, 26, ROW), "\u{e916}", 16, RED);
                    s.label(s.rect(50, 0, w - 92, ROW), &title, 14, TEXT, 500);
                }
            }
            for b in &buttons {
                self.paint_button(s, b);
            }
        })
    }

    fn paint_button(&self, s: &Surface, b: &Button) {
        use Key::*;
        let (key, x, y, w) = (b.key, b.x, b.y, b.width);
        let selected = self.selected(key);
        let disabled = self.disabled(key);
        let hovered = self.hover == Some(key);
        let primary = matches!(key, Record | Stop | Save);
        let bg = if self.pressed == Some(key) && hovered {
            PRESSED
        } else if selected {
            ACTIVE
        } else if hovered || primary {
            HOVER
        } else {
            BAR
        };
        if bg != BAR && !disabled {
            s.fill(s.rect(x + 2, y + 5, w - 4, ROW - 10), 5, bg);
        }
        let fg = match key {
            _ if disabled => DISABLED,
            Close | Record | Stop => RED,
            _ if selected || key == Save => ACCENT,
            _ => ICON,
        };
        let r = s.rect(x, y, w, ROW);
        let glyph = match key {
            Mp4 | Gif => {
                s.label(r, if key == Mp4 { "MP4" } else { "GIF" }, 12, fg, 600);
                return;
            }
            Edit(field) => {
                let value = match field {
                    Field::Codec => if self.options.hevc { "H.265" } else { "H.264" }.into(),
                    Field::Rate => format!("{} FPS", self.options.rate()),
                    Field::Quality => QUALITY[self.options.quality].into(),
                };
                s.label(s.rect(x + 4, y, w - 20, ROW), &value, 13, fg, 500);
                s.icon(s.rect(x + w - 28, y, 18, ROW), "\u{e76c}", 10, MUTED);
                return;
            }
            Select(i) => {
                let label = match self.panel {
                    Panel::Choices(Field::Codec) => ["H.264", "H.265"][i].into(),
                    Panel::Choices(Field::Rate) => self.rates()[i].to_string(),
                    Panel::Choices(Field::Quality) => QUALITY[i].into(),
                    _ => return,
                };
                s.label(r, &label, 13, fg, 500);
                return;
            }
            Record => Symbol::Record,
            Stop => {
                s.fill(s.rect(b.center() - 6, y + 13, 12, 12), 2, RED);
                return;
            }
            System => Symbol::Speaker(selected),
            Mic => Symbol::Mic(selected),
            Cursor => Symbol::Cursor,
            Countdown => Symbol::Timer,
            Settings | Back => {
                s.icon(
                    r,
                    if key == Settings {
                        "\u{e713}"
                    } else {
                        "\u{e72b}"
                    },
                    16,
                    fg,
                );
                return;
            }
            Pause if self.phase == Phase::Recording => Symbol::Pause,
            Play if self.playing() => Symbol::Pause,
            Pause | Play => Symbol::Play,
            Save => Symbol::Save,
            CopyFile | Snapshot | Zoom | Minimize => unreachable!(),
            Close => Symbol::Close,
        };
        s.symbol(r, glyph, fg);
    }

    fn start(&mut self) -> Failure<()> {
        let job = Job::spawn(self.area, self.options, &self.path())?;
        self.job = Some(job);
        self.phase = Phase::Opening;
        self.resize()?;
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(job) = &self.job
            && !self.stopping
        {
            let _ = job.actions.send(Action::Stop);
            self.stopping = true;
            self.discard_on_pause = false;
        }
    }

    fn notices(&mut self) -> Failure<()> {
        while let Some(job) = &self.job {
            match job.notices.try_recv() {
                Ok(Notice::Started) => {
                    self.phase = Phase::Recording;
                    self.since = Instant::now();
                    self.options.remember();
                    self.window.outline(RED);
                    self.resize()?;
                    emit(Event::Recording)?;
                }
                Ok(Notice::Paused(ticks)) => {
                    self.ticks = ticks;
                    self.phase = Phase::Paused;
                    self.pending = false;
                    self.window.outline(AMBER);
                    self.dirty = true;
                    emit(Event::Paused)?;
                }
                Ok(Notice::Resumed) => {
                    self.phase = Phase::Recording;
                    self.since = Instant::now();
                    self.pending = false;
                    self.window.outline(RED);
                    self.dirty = true;
                    emit(Event::Resumed)?;
                }
                Ok(Notice::Stopped(ticks)) => {
                    self.ticks = ticks;
                    self.phase = Phase::Closing;
                    self.window.hide_outline();
                    self.resize()?;
                    emit(Event::Stopped)?;
                }
                Ok(Notice::Finished(result)) => {
                    self.job = None;
                    let index = match result {
                        Ok(index) => index,
                        Err(msg) => {
                            if self.phase != Phase::Opening {
                                return Err(msg);
                            }
                            self.phase = Phase::Setup;
                            self.resize()?;
                            self.window.error(msg);
                            self.stopping = false;
                            return Ok(());
                        }
                    };
                    let path = self.path();
                    self.size = path.metadata().map_err(|_| "找不到临时录制文件")?.len();
                    if self.size == 0 {
                        return Err("录制文件为空，请重新录制");
                    }
                    self.phase = Phase::Preview;
                    self.resize()?;
                    self.apply_frame();
                    self.preview = Some(if self.options.gif() {
                        Preview::gif(&path, index).unwrap_or(Preview::Unavailable)
                    } else {
                        Preview::movie(self.window.hwnd, self.video_rect(), &path, self.ticks)
                    });
                    self.paint()?;
                    self.dirty = false;
                    self.window.show();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err("录制线程异常退出"),
            }
        }
        Ok(())
    }

    fn choose(&mut self, key: Key) -> Failure<Option<bool>> {
        use Key::*;
        if !self.buttons().iter().any(|b| b.key == key) || self.disabled(key) {
            return Ok(None);
        }
        self.hover = None;
        self.window.hide_hint();
        self.dirty = true;
        match key {
            Mp4 | Gif => {
                self.options.format = if key == Mp4 { Format::Mp4 } else { Format::Gif };
                self.panel = Panel::Closed;
                self.resize()?;
            }
            Settings => {
                self.panel = if self.panel != Panel::Closed {
                    Panel::Closed
                } else if self.options.gif() {
                    Panel::Choices(Field::Rate)
                } else {
                    Panel::Settings
                };
                self.resize()?;
            }
            Edit(field) => self.panel = Panel::Choices(field),
            Back => self.panel = Panel::Settings,
            Select(i) => {
                match self.panel {
                    Panel::Choices(Field::Codec) => self.options.hevc = i == 1,
                    Panel::Choices(Field::Rate) if self.options.gif() => {
                        self.options.gif_fps = GIF_RATES[i]
                    }
                    Panel::Choices(Field::Rate) => self.options.fps = RATES[i],
                    Panel::Choices(Field::Quality) => self.options.quality = i,
                    _ => return Ok(None),
                }
                if !self.options.gif() {
                    self.panel = Panel::Settings;
                }
            }
            Mic => self.options.mic ^= true,
            System => self.options.system ^= true,
            Cursor => self.options.cursor ^= true,
            Countdown => self.options.countdown ^= true,
            Record => {
                if !self.window.excluded && !self.window.confirm_visible_bar() {
                    return Ok(None);
                }
                if self.options.countdown {
                    self.phase = Phase::Countdown;
                    self.since = Instant::now();
                    self.resize()?;
                } else {
                    self.start()?;
                }
            }
            Pause if !self.pending && !self.stopping => {
                let action = if self.phase == Phase::Paused {
                    Action::Resume
                } else {
                    Action::Pause
                };
                if let Some(job) = &self.job {
                    self.pending = true;
                    let _ = job.actions.send(action);
                }
            }
            Pause => (),
            Stop => self.stop(),
            CopyFile | Snapshot => self.copy(key == Snapshot),
            Zoom => self.window.zoom(),
            Minimize => self.window.minimize(),
            Play => self.toggle_playback(),
            Save => {
                if self.playing()
                    && let Some(preview) = &mut self.preview
                {
                    let _ = preview.toggle();
                }
                let path = match self.window.save_path(self.options.extension()) {
                    Ok(Some(path)) => path,
                    Ok(None) => return Ok(None),
                    Err(message) => {
                        self.feedback(Err(message));
                        return Ok(None);
                    }
                };
                return self.save(path);
            }
            Close if self.phase == Phase::Recording && !self.stopping => {
                // Never capture the confirmation dialog or keep recording behind it.
                self.discard_on_pause = true;
                if !self.pending {
                    self.choose(Pause)?;
                }
            }
            Close if self.phase == Phase::Paused && self.pending => {
                if let Some(job) = &self.job
                    && !self.stopping
                {
                    self.discard_on_pause = true;
                    let _ = job.actions.send(Action::Pause);
                }
            }
            Close => {
                self.pause_preview();
                if matches!(self.phase, Phase::Setup | Phase::Countdown | Phase::Opening)
                    || self.confirm_discard()
                {
                    return Ok(Some(false));
                }
            }
        }
        Ok(None)
    }
    fn save(&mut self, target: PathBuf) -> Failure<Option<bool>> {
        let source = self.path();
        let cancelled = AtomicBool::new(false);
        let staged = std::thread::scope(|scope| {
            let task = std::thread::Builder::new()
                .name("st-save".into())
                .spawn_scoped(scope, || stage(&source, &target, &cancelled))
                .ok()?;
            loop {
                while let Some(input) = self.window.next() {
                    if matches!(input, Input::Cancel) {
                        cancelled.store(true, Ordering::Relaxed);
                    }
                }
                if task.is_finished() {
                    break;
                }
                self.window.wait(35);
            }
            task.join().ok()?.ok()
        });
        if cancelled.load(Ordering::Relaxed) {
            return Ok(Some(false));
        }
        if let Some(file) = staged
            && file.persist(target).is_ok()
        {
            return Ok(Some(true));
        }
        self.feedback(Err("保存失败，请检查目标位置及剩余空间"));
        Ok(None)
    }

    fn input(&mut self, input: Input) -> Failure<Option<bool>> {
        if self.phase == Phase::Preview && self.player_input(&input)? {
            return Ok(None);
        }
        let hit = |x, y| {
            self.buttons()
                .into_iter()
                .find(|b| b.contains(self.window.logical(x), self.window.logical(y)))
                .map(|b| b.key)
        };
        let key = match input {
            Input::Cancel => return Ok(Some(false)),
            Input::Stop => {
                if matches!(self.phase, Phase::Setup | Phase::Countdown) {
                    return Ok(Some(false));
                }
                self.stop();
                None
            }
            Input::Display if !matches!(self.phase, Phase::Preview | Phase::Closing) => {
                if self.job.is_some() {
                    self.stop();
                } else {
                    return Err("显示布局发生变化，请重新框选");
                }
                None
            }
            Input::Move(x, y) => {
                let hovered = hit(x, y);
                if self.hover != hovered {
                    self.hover = hovered;
                    self.dirty = true;
                    if self.pressed.is_none() {
                        self.show_hint();
                    }
                }
                None
            }
            Input::Leave => {
                self.hover = None;
                self.pressed = None;
                self.window.hide_hint();
                self.dirty = true;
                None
            }
            Input::Down(x, y) => {
                self.window.hide_hint();
                self.pressed = hit(x, y);
                self.dirty = true;
                if self.pressed.is_none() && self.phase != Phase::Preview {
                    self.window.drag();
                }
                None
            }
            Input::Up(x, y) => {
                let current = hit(x, y);
                self.dirty = true;
                self.pressed.take().filter(|&key| current == Some(key))
            }
            Input::Key(VK_ESCAPE) if self.panel != Panel::Closed => Some(Key::Settings),
            Input::Close | Input::Key(VK_ESCAPE) => Some(Key::Close),
            Input::Key(VK_SPACE | VK_RETURN) if self.phase == Phase::Setup => Some(Key::Record),
            Input::Key(VK_SPACE) if self.phase == Phase::Preview => Some(Key::Play),
            Input::Key(VK_RETURN) if self.phase == Phase::Preview => Some(Key::Save),
            Input::Key(VK_SPACE) => Some(Key::Pause),
            Input::Key(VK_RETURN) => Some(Key::Stop),
            _ => None,
        };
        if let Some(key) = key {
            self.choose(key)
        } else {
            Ok(None)
        }
    }

    pub fn run(&mut self) -> Failure<bool> {
        self.resize()?;
        self.paint()?;
        self.window.show();
        let mut repaint = Instant::now();
        loop {
            while let Some(input) = self.window.next() {
                if let Some(saved) = self.input(input)? {
                    return Ok(saved);
                }
            }
            if self.phase == Phase::Countdown && self.since.elapsed() >= Duration::from_secs(3) {
                self.start()?;
            }
            self.notices()?;
            if self.phase == Phase::Paused && self.discard_on_pause {
                self.discard_on_pause = false;
                self.paint()?;
                if self.confirm_discard() {
                    return Ok(false);
                }
            }
            if self.phase == Phase::Preview {
                self.poll_player();
            }
            if let Some(preview) = &mut self.preview
                && preview.tick()
            {
                self.dirty = true;
            }
            if self.dirty
                || (matches!(self.phase, Phase::Recording | Phase::Countdown)
                    && repaint.elapsed() >= Duration::from_millis(240))
                || (self.phase == Phase::Preview
                    && repaint.elapsed()
                        >= Duration::from_millis(if self.playing() { 60 } else { 240 }))
            {
                self.paint()?;
                self.dirty = false;
                repaint = Instant::now();
            }
            self.window
                .wait(if self.phase == Phase::Preview && self.options.gif() {
                    12
                } else {
                    40
                });
        }
    }
}

// Keep any existing destination intact until the new file is fully copied.
fn stage(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
) -> std::io::Result<tempfile::NamedTempFile> {
    let mut file =
        tempfile::NamedTempFile::new_in(target.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    let mut input = File::open(source)?;
    let mut block = vec![0u8; 1024 * 1024];
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        let n = input.read(&mut block)?;
        if n == 0 {
            break;
        }
        file.write_all(&block[..n])?;
    }
    file.as_file().sync_all()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staging_never_replaces_a_destination_until_commit() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("temp.mp4");
        let dest = dir.path().join("saved.mp4");
        std::fs::write(&dest, b"old")?;
        let cancelled = AtomicBool::new(true);
        assert!(stage(&source, &dest, &cancelled).is_err());
        std::fs::write(&source, b"movie")?;
        assert_eq!(
            stage(&source, &dest, &cancelled).unwrap_err().kind(),
            std::io::ErrorKind::Interrupted
        );
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
        assert_eq!(std::fs::read(&dest)?, b"old");
        cancelled.store(false, Ordering::Relaxed);
        let staged = stage(&source, &dest, &cancelled)?;
        assert_eq!(std::fs::read(&dest)?, b"old");
        staged.persist(&dest)?;
        assert_eq!(std::fs::read(&dest)?, b"movie");
        Ok(())
    }

    #[test]
    #[ignore = "exercises toolbar clicks on a Windows desktop without recording"]
    fn toolbar_input() -> Failure<()> {
        use Key::*;
        let area = Area {
            x: 20,
            y: 30,
            w: 640,
            h: 360,
        };
        let options = Options::from_settings(&Default::default());
        let mut app = App::new(Window::new(area)?, area, options, true, false)?;
        app.resize()?;
        let click = |app: &mut App, key| -> Failure<()> {
            let b = app.buttons().into_iter().find(|b| b.key == key).unwrap();
            let x = app.window.px(b.center());
            let y = app.window.px(b.y + ROW / 2);
            app.input(Input::Down(x, y))?;
            app.input(Input::Up(x, y))?;
            Ok(())
        };
        assert_eq!(app.window.height, ROW);
        click(&mut app, Settings)?;
        click(&mut app, Edit(Field::Codec))?;
        click(&mut app, Select(1))?;
        assert!(!app.options.hevc);
        click(&mut app, Back)?;
        click(&mut app, Edit(Field::Rate))?;
        click(&mut app, Select(3))?;
        assert_eq!(app.options.fps, 60);
        click(&mut app, Edit(Field::Quality))?;
        click(&mut app, Select(2))?;
        assert_eq!(app.options.quality, 2);
        app.input(Input::Key(VK_ESCAPE))?;
        assert_eq!(app.window.height, ROW);
        click(&mut app, Mic)?;
        click(&mut app, Gif)?;
        assert!(!app.options.audio());
        assert!(!app.buttons().iter().any(|b| matches!(b.key, System | Mic)));
        click(&mut app, Settings)?;
        click(&mut app, Select(5))?;
        assert_eq!(app.options.rate(), 20);
        click(&mut app, Mp4)?;
        assert!(app.options.mic);
        assert_eq!(app.options.rate(), 60);
        Ok(())
    }

    #[test]
    #[ignore = "renders the control bar on a Windows desktop without recording"]
    fn toolbar_layout() -> Failure<()> {
        let area = Area {
            x: 20,
            y: 30,
            w: 640,
            h: 360,
        };
        let options = Options::from_settings(&Default::default());
        let window = Window::new(area)?;
        let mut app = App::new(window, area, options, true, true)?;
        let path = app.temp.path().join("layout.gif");
        {
            let file = File::create(&path).unwrap();
            let mut gif = st_capture_tools::gif::encoder(file).unwrap();
            let frame = image::RgbaImage::from_pixel(640, 360, image::Rgba([21, 32, 58, 255]));
            st_capture_tools::gif::encode(&mut gif, frame, 1000).unwrap();
        }
        for name in [
            "movie",
            "sounds",
            "settings",
            "codec",
            "gif",
            "rates",
            "recording",
            "paused",
            "preview",
        ] {
            match name {
                "sounds" => {
                    app.choose(Key::Mic)?;
                    app.choose(Key::System)?;
                    assert!(app.options.audio());
                }
                "settings" => {
                    app.choose(Key::System)?;
                    app.choose(Key::Mic)?;
                    assert!(!app.options.audio());
                    app.choose(Key::Settings)?;
                }
                "codec" => {
                    app.choose(Key::Edit(Field::Codec))?;
                }
                "rates" => {
                    app.choose(Key::Settings)?;
                }
                "recording" => {
                    app.phase = Phase::Recording;
                    app.ticks = SECOND * 23;
                }
                "gif" => {
                    app.choose(Key::Gif)?;
                }
                "paused" => app.phase = Phase::Paused,
                "preview" => {
                    app.phase = Phase::Preview;
                    app.size = path.metadata().unwrap().len();
                    app.ticks = SECOND;
                }
                _ => (),
            }
            app.resize()?;
            if app.phase == Phase::Preview {
                app.preview = Preview::gif(&path, vec![(SECOND, 0)]);
            }
            for (i, button) in app.buttons().iter().enumerate() {
                assert!(button.x + button.width <= app.window.width);
                assert!(button.y + ROW <= app.window.height);
                let x = app.window.px(button.center());
                let y = app.window.px(button.y + ROW / 2);
                app.input(Input::Move(x, y))?;
                assert!(app.hover == Some(button.key));
                if app.phase != Phase::Preview {
                    assert!(app.window.hint_visible());
                }
                app.input(Input::Leave)?;
                assert!(!app.window.hint_visible());
                for other in app.buttons().iter().skip(i + 1) {
                    assert!(
                        button.y != other.y
                            || button.x + button.width <= other.x
                            || button.x >= other.x + other.width
                    );
                }
            }
            app.paint()?;
            app.window.snapshot(name);
        }
        assert!(app.playing());
        let y = app.window.px(app.window.height - 61);
        app.input(Input::Down(app.window.px(20), y))?;
        app.input(Input::Move(app.window.px(app.window.width / 2), y))?;
        app.input(Input::Up(app.window.px(app.window.width / 2), y))?;
        assert!((app.preview.as_ref().unwrap().position() - SECOND / 2).abs() < SECOND / 100);
        assert!(app.playing());
        app.choose(Key::Play)?;
        let x = app.window.px(40);
        app.input(Input::Down(x, y))?;
        app.input(Input::Up(x, y))?;
        assert!(!app.playing());
        app.options.light = false;
        app.window.resize(480, 320, Anchor::Preview)?;
        app.paint()?;
        app.window.snapshot("compact");
        Ok(())
    }
}
