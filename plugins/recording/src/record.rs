//! One capture clock for both formats. Keep only one unencoded frame so its
//! duration can include slow captures without extending the recording on pause.
use crate::{
    Area, Failure, Options,
    audio::Mixer,
    capture::Desktop,
    media::{Apartment, Mp4},
};
use image::{RgbaImage, codecs::gif::GifEncoder};
use st_capture_tools::gif;
use std::{
    cell::Cell,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use windows::Win32::System::Com::COINIT_MULTITHREADED;
pub const SECOND: i64 = 10_000_000;

// Only request high-resolution sleeps while actually recording.
struct Precision(bool);
impl Precision {
    fn acquire() -> Self {
        Self(unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) == 0 })
    }
}
impl Drop for Precision {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows_sys::Win32::Media::timeEndPeriod(1);
            }
        }
    }
}

pub enum Action {
    Pause,
    Resume,
    Stop,
    Cancel,
}
pub enum Notice {
    Started,
    Paused(i64),
    Resumed,
    Stopped(i64),
    Finished(Failure<GifIndex>),
}

pub struct Job {
    pub actions: Sender<Action>,
    pub notices: Receiver<Notice>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Job {
    pub fn spawn(area: Area, options: Options, path: &Path) -> Failure<Self> {
        let (actions, rx) = mpsc::channel();
        let (tx, notices) = mpsc::channel();
        let path = path.to_owned();
        let handle = std::thread::Builder::new()
            .name("st-recorder".into())
            .spawn(move || {
                let result = run(area, options, &path, &rx, &tx);
                let _ = tx.send(Notice::Finished(result));
            })
            .map_err(|_| "无法启动录制线程")?;
        Ok(Self {
            actions,
            notices,
            handle: Some(handle),
        })
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.actions.send(Action::Cancel);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

// Every GIF frame we encode is opaque and carries its own palette. Record byte
// offsets while writing so a backward seek never decodes the preceding frames.
pub type GifIndex = Vec<(i64, u64)>;
struct Counted<'a> {
    file: &'a mut BufWriter<File>,
    bytes: &'a Cell<u64>,
}
impl Write for Counted<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(data)?;
        self.bytes.set(self.bytes.get() + n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}
enum Encoder<'a> {
    Gif(GifEncoder<Counted<'a>>, &'a Cell<u64>, GifIndex),
    Movie(Mp4),
}
const WRITE_ERROR: &str = "无法写入录制文件，请检查磁盘空间";
impl<'a> Encoder<'a> {
    fn gif(file: &'a mut BufWriter<File>, bytes: &'a Cell<u64>) -> Failure<Self> {
        Ok(Self::Gif(
            gif::encoder(Counted { file, bytes }).map_err(|_| WRITE_ERROR)?,
            bytes,
            vec![],
        ))
    }
    fn finish(self) -> Failure<GifIndex> {
        match self {
            Self::Movie(video) => video.finish().map(|_| vec![]).map_err(|_| WRITE_ERROR),
            Self::Gif(_, _, index) => Ok(index),
        }
    }

    fn push(&mut self, area: Area, mut pixels: Vec<u8>, pts: i64, end: i64) -> Failure<Vec<u8>> {
        match self {
            Self::Gif(gif, bytes, index) => {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                    pixel[3] = 255;
                }
                let rgba = RgbaImage::from_raw(area.w as u32, area.h as u32, pixels)
                    .ok_or("录制画面尺寸无效")?;
                // Quantize absolute boundaries, not each individual frame interval.
                let centis = |t: i64| (t + 50_000) / 100_000;
                let delay = (centis(end) - centis(pts)).clamp(2, 65535) as u32 * 10;
                let offset = bytes.get();
                gif::encode(gif, rgba, delay).map_err(|_| WRITE_ERROR)?;
                let start = index.last().map_or(0, |&(end, _)| end);
                index.push((start + i64::from(delay) * 10_000, offset));
                Ok(Vec::new())
            }
            Self::Movie(movie) => {
                movie
                    .video(&pixels, pts, (end - pts).max(1))
                    .map_err(|_| "视频编码失败，请降低分辨率或切换 H.264")?;
                Ok(pixels)
            }
        }
    }
}

fn run(
    area: Area,
    options: Options,
    path: &Path,
    rx: &Receiver<Action>,
    tx: &Sender<Notice>,
) -> Failure<GifIndex> {
    let bytes = Cell::new(0);
    let _com = Apartment::new(COINIT_MULTITHREADED).map_err(|_| "无法初始化媒体线程")?;
    let mut file;
    let mut encoder = if options.gif() {
        file = Some(BufWriter::with_capacity(
            128 * 1024,
            File::create(path).map_err(|_| WRITE_ERROR)?,
        ));
        Encoder::gif(file.as_mut().unwrap(), &bytes)?
    } else {
        file = None;
        let movie = Mp4::new(path, area.w as u32, area.h as u32, options).map_err(|_e| {
            #[cfg(debug_assertions)]
            eprintln!("Media Foundation {_e}");
            if options.hevc {
                "当前选区或设备无法使用 H.265，请切换至 H.264"
            } else {
                "无法启动 MP4 编码，请检查系统媒体组件或调整选区"
            }
        })?;
        Encoder::Movie(movie)
    };
    let mut desktop = Desktop::open(area)?;
    let mut mixer = Mixer::open(options)?;
    let result = stream(area, options, &mut encoder, &mut mixer, rx, tx, |buffer| {
        buffer.clear();
        buffer.extend_from_slice(desktop.frame(options.cursor)?);
        Ok(())
    });
    drop(mixer);
    drop(desktop);
    let Some(ticks) = result? else {
        return Ok(vec![]);
    };
    tx.send(Notice::Stopped(ticks)).map_err(|_| "会话断开")?;
    let index = encoder.finish()?;
    if let Some(mut file) = file {
        file.flush().map_err(|_| WRITE_ERROR)?;
    }
    Ok(index)
}

fn stream(
    area: Area,
    options: Options,
    encoder: &mut Encoder<'_>,
    mixer: &mut Mixer,
    rx: &Receiver<Action>,
    tx: &Sender<Notice>,
    mut capture: impl FnMut(&mut Vec<u8>) -> Failure<()>,
) -> Failure<Option<i64>> {
    let send = |event| tx.send(event).map_err(|_| "会话断开");
    let rate = i64::from(options.rate());
    let mut total = 0;
    let mut pixels = Vec::with_capacity(area.bytes());
    let mut first = true;
    loop {
        capture(&mut pixels)?;
        let timer = Precision::acquire();
        mixer.start()?;
        let start = Instant::now();
        let elapsed = || (start.elapsed().as_nanos() / 100) as i64;
        send(if first {
            Notice::Started
        } else {
            Notice::Resumed
        })?;
        first = false;
        let mut pts = total;
        let mut index = 1;
        loop {
            let due = index * SECOND / rate;
            let delay = Duration::from_nanos((due - elapsed()).max(0) as u64 * 100);
            let action = match rx.recv_timeout(delay) {
                Ok(Action::Cancel) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                Ok(Action::Resume) => continue,
                Ok(a) => Some(a),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            };
            // Quantize the monotonic clock, instead of letting timer jitter
            // create duplicate output timestamps when players rescale to FPS.
            // A late frame lasts multiple intervals. Never build a catch-up queue.
            index = index.max((elapsed() * rate + SECOND / 2) / SECOND);
            let end = total + index * SECOND / rate;
            if let Encoder::Movie(video) = encoder {
                mixer.write(video, end, action.is_some())?;
            }
            pixels = encoder.push(area, pixels, pts, end)?;
            if let Some(action) = action {
                drop(timer);
                total = end;
                if matches!(action, Action::Stop) {
                    return Ok(Some(total));
                }
                send(Notice::Paused(total))?;
                loop {
                    match rx.recv() {
                        Ok(Action::Cancel) | Err(_) => return Ok(None),
                        Ok(Action::Stop) => return Ok(Some(total)),
                        Ok(Action::Resume) => break,
                        Ok(Action::Pause) => (),
                    }
                }
                break;
            }
            pts = end;
            capture(&mut pixels)?;
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{AnimationDecoder, codecs::gif::GifDecoder};
    use std::io::BufReader;

    #[test]
    fn gif_excludes_pause_and_uses_rgb_order() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("clip.gif");
        let area = Area {
            x: -10,
            y: 0,
            w: 80,
            h: 60,
        };
        let mut options = Options::from_settings(&Default::default());
        options.format = crate::options::Format::Gif;
        options.mic = true;
        options.system = true;
        assert!(!options.audio());
        let mut file = BufWriter::new(File::create(&path).unwrap());
        let bytes = Cell::new(0);
        let mut encoder = Encoder::gif(&mut file, &bytes).unwrap();
        let (actions, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let controls = std::thread::spawn(move || {
            assert!(matches!(events.recv().unwrap(), Notice::Started));
            std::thread::sleep(Duration::from_millis(220));
            actions.send(Action::Pause).unwrap();
            let Notice::Paused(t) = events.recv().unwrap() else {
                panic!()
            };
            std::thread::sleep(Duration::from_millis(400));
            actions.send(Action::Resume).unwrap();
            assert!(matches!(events.recv().unwrap(), Notice::Resumed));
            std::thread::sleep(Duration::from_millis(130));
            actions.send(Action::Stop).unwrap();
            t
        });
        let mut count = 0;
        let total = stream(
            area,
            options,
            &mut encoder,
            &mut Mixer::open(options).unwrap(),
            &rx,
            &tx,
            |pixels| {
                *pixels = [10, 20, 230 - count, 0].repeat(4800);
                count += 1;
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
        let paused = controls.join().unwrap();
        assert!(total - paused < SECOND * 4 / 10);
        let index = encoder.finish().unwrap();
        file.flush().unwrap();
        let frames = GifDecoder::new(BufReader::new(File::open(&path).unwrap()))
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert!(frames.len() >= 2);
        let mut preview = crate::preview::Preview::gif(&path, index).unwrap();
        preview.toggle().unwrap();
        preview.seek(preview.duration() - 1).unwrap();
        assert_eq!(
            preview.gif_pixels().unwrap()[2],
            frames.last().unwrap().buffer().as_raw()[0]
        );
        preview.seek(0).unwrap();
        assert_eq!(preview.gif_pixels().unwrap()[2], 230);
        assert_eq!(frames[0].buffer().get_pixel(0, 0).0, [230, 20, 10, 255]);
        let duration: i64 = frames
            .iter()
            .map(|f| f.delay().numer_denom_ms().0 as i64)
            .sum();
        assert!((duration - total / 10000).abs() < 50);
    }
}
