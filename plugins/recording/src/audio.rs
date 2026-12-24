//! WASAPI converts each shared device to stereo PCM. Use the device clock to
//! align the two sources and represent loopback gaps as silence, not time cuts.
use crate::{Failure, Options, media::Mp4};
use std::collections::VecDeque;
use windows::{
    Win32::{
        Media::Audio::*,
        System::{Com::*, Performance::*},
    },
    core::Result,
};

const RATE: u64 = 48_000;
const TICKS: u64 = 10_000_000;
fn qpc() -> Result<u64> {
    let (mut now, mut freq) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut now)?;
        QueryPerformanceFrequency(&mut freq)?;
    }
    Ok((now as u128 * TICKS as u128 / freq as u128) as u64)
}

struct Source {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    pending: VecDeque<[i16; 2]>,
}
impl Source {
    fn open(loopback: bool) -> Result<Self> {
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices
                .GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 2,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 4,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                | if loopback {
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                } else {
                    0
                };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 5_000_000, 0, &format, None)?;
            let capture = client.GetService()?;
            Ok(Self {
                client,
                capture,
                pending: VecDeque::new(),
            })
        }
    }

    fn collect(&mut self, origin: u64, emitted: u64) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut ptr = std::ptr::null_mut();
                let (mut n, mut flags, mut stamp) = (0, 0, 0);
                self.capture
                    .GetBuffer(&mut ptr, &mut n, &mut flags, None, Some(&mut stamp))?;
                let end = emitted + self.pending.len() as u64;
                let position = if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 {
                    end
                } else {
                    stamp.saturating_sub(origin).saturating_mul(RATE) / TICKS
                };
                // Bound driver timestamp discontinuities, and tolerate small clock jitter.
                let pos = if position.abs_diff(end) < 48 || position.abs_diff(end) > RATE {
                    end
                } else {
                    position
                };
                if pos > end {
                    self.pending.resize((pos - emitted) as usize, [0; 2]);
                }
                let skip = end.saturating_sub(pos).min(n as u64) as usize;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || ptr.is_null() {
                    self.pending
                        .resize(self.pending.len() + n as usize - skip, [0; 2]);
                } else {
                    let frames = std::slice::from_raw_parts(ptr.cast::<[i16; 2]>(), n as usize);
                    self.pending.extend(&frames[skip..]);
                }
                self.capture.ReleaseBuffer(n)?;
            }
            Ok(())
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

pub struct Mixer {
    sources: Vec<Source>,
    origin: u64,
    emitted: u64,
}
const DEVICE_ERROR: &str = "音频设备已断开或不可用，请检查声音设置";
impl Mixer {
    pub fn open(options: Options) -> Failure<Self> {
        let mut sources = Vec::new();
        if options.audio() {
            if options.system {
                sources.push(
                    Source::open(true)
                        .map_err(|_| "无法读取系统声音，请检查默认播放设备或关闭系统声音")?,
                );
            }
            if options.mic {
                sources.push(
                    Source::open(false)
                        .map_err(|_| "无法打开麦克风，请检查系统权限或关闭麦克风")?,
                );
            }
        }
        Ok(Self {
            sources,
            origin: 0,
            emitted: 0,
        })
    }
    pub fn start(&mut self) -> Failure<()> {
        self.origin = qpc()
            .map_err(|_| DEVICE_ERROR)?
            .saturating_sub(self.emitted * TICKS / RATE);
        for source in &self.sources {
            unsafe {
                source.client.Start().map_err(|_| DEVICE_ERROR)?;
            }
        }
        Ok(())
    }

    pub fn write(&mut self, video: &Mp4, time: i64, flush: bool) -> Failure<()> {
        if self.sources.is_empty() {
            return Ok(());
        }
        for source in &mut self.sources {
            if flush {
                unsafe {
                    source.client.Stop().map_err(|_| DEVICE_ERROR)?;
                }
            }
            source
                .collect(self.origin, self.emitted)
                .map_err(|_| DEVICE_ERROR)?;
        }
        // Keep 80 ms pending so packets arriving at different times still overlap.
        let target = (time as u64 * RATE / TICKS).saturating_sub(if flush { 0 } else { 3840 });
        let mut block = [0i16; 2048];
        while self.emitted < target {
            let count = (target - self.emitted).min(1024) as usize;
            if count < 1024 && !flush {
                break;
            }
            mix(
                &mut block[..count * 2],
                self.sources.iter_mut().map(|src| &mut src.pending),
            );
            video
                .audio(&block[..count * 2], self.emitted)
                .map_err(|_| "音轨写入失败，请检查磁盘空间")?;
            self.emitted += count as u64;
        }
        if flush {
            for src in &mut self.sources {
                unsafe {
                    src.client.Reset().map_err(|_| DEVICE_ERROR)?;
                }
                src.pending.clear();
            }
        }
        Ok(())
    }
}

fn mix<'a>(pcm: &mut [i16], sources: impl Iterator<Item = &'a mut VecDeque<[i16; 2]>>) {
    pcm.fill(0);
    for source in sources {
        for pair in pcm.as_chunks_mut::<2>().0 {
            let Some(frame) = source.pop_front() else {
                break;
            };
            for i in 0..2 {
                pair[i] = pair[i].saturating_add(frame[i]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mix_preserves_channels_clamps_peaks_and_fills_silence() {
        let mut sources = [
            VecDeque::from([[30_000, -30_000], [110, -20], [0, 0]]),
            VecDeque::from([[4_000, -4_000], [-100, 10], [500, 200], [7, 2]]),
        ];
        let mut pcm = [42; 6];
        mix(&mut pcm, sources.iter_mut());
        assert_eq!(pcm, [i16::MAX, i16::MIN, 10, -10, 500, 200]);
        mix(&mut pcm, sources.iter_mut());
        assert_eq!(pcm, [7, 2, 0, 0, 0, 0]);
    }

    #[test]
    #[ignore = "check default audio endpoint format without starting capture"]
    fn loopback_format() -> Result<()> {
        let _com = crate::media::Apartment::new(COINIT_MULTITHREADED)?;
        let _device = Source::open(true)?;
        Ok(())
    }
}
