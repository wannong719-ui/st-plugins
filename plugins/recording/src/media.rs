//! Windows Media Foundation muxes NV12 and optional 48 kHz PCM to MP4.
use crate::Options;
use std::path::Path;
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::*},
    core::{GUID, HSTRING, Result},
};

pub struct Apartment;
impl Apartment {
    pub fn new(model: COINIT) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, model).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub struct Foundation;
impl Foundation {
    pub fn new() -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        Ok(Self)
    }
}
impl Drop for Foundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

pub fn hevc_available() -> bool {
    unsafe {
        let ty = |subtype| MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: subtype,
        };
        let mut ptr = std::ptr::null_mut();
        let mut count = 0;
        if MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&ty(MFVideoFormat_NV12)),
            Some(&ty(MFVideoFormat_HEVC)),
            &mut ptr,
            &mut count,
        )
        .is_err()
        {
            return false;
        }
        if !ptr.is_null() {
            for i in 0..count {
                drop(ptr.add(i as usize).read());
            }
            CoTaskMemFree(Some(ptr.cast()));
        }
        count > 0
    }
}

fn video_type(subtype: GUID, width: u32, height: u32, options: Options) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        let pair = |a: u32, b: u32| (u64::from(a) << 32) | u64::from(b);
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(options.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        if subtype == MFVideoFormat_NV12 {
            t.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
            t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        } else {
            t.SetUINT32(&MF_MT_AVG_BITRATE, options.bitrate(width, height))?;
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, if options.hevc { 1 } else { 77 })?;
        }
        Ok(t)
    }
}

fn audio_type(aac: bool) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(
            &MF_MT_SUBTYPE,
            if aac {
                &MFAudioFormat_AAC
            } else {
                &MFAudioFormat_PCM
            },
        )?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            if aac { 20_000 } else { 192_000 },
        )?;
        if aac {
            t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        } else {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        }
        Ok(t)
    }
}

pub struct Mp4 {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    width: usize,
    height: usize,
}

impl Mp4 {
    pub fn new(path: &Path, w: u32, h: u32, options: Options) -> Result<Self> {
        let (width, height) = (w.next_multiple_of(2), h.next_multiple_of(2));
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;
            let codec = if options.hevc {
                MFVideoFormat_HEVC
            } else {
                MFVideoFormat_H264
            };
            let video = writer.AddStream(&video_type(codec, width, height, options)?)?;
            let audio = if options.audio() {
                Some(writer.AddStream(&audio_type(true)?)?)
            } else {
                None
            };
            // Avoid reordered HEVC pictures on drivers that omit composition timestamps.
            let mut params = None;
            MFCreateAttributes(&mut params, 2)?;
            let params = params.unwrap();
            params.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
            params.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            writer.SetInputMediaType(
                video,
                &video_type(MFVideoFormat_NV12, width, height, options)?,
                &params,
            )?;
            if let Some(id) = audio {
                writer.SetInputMediaType(id, &audio_type(false)?, None)?;
            }
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                video,
                audio,
                width: w as usize,
                height: h as usize,
            })
        }
    }

    pub fn video(&self, bgra: &[u8], time: i64, duration: i64) -> Result<()> {
        let size = self.width.next_multiple_of(2) * self.height.next_multiple_of(2) * 3 / 2;
        self.sample(self.video, time, duration, size, |dst| {
            nv12(bgra, self.width, self.height, dst)
        })
    }

    pub fn audio(&self, pcm: &[i16], start: u64) -> Result<()> {
        let Some(track) = self.audio else {
            return Ok(());
        };
        let ticks = |frames: u64| (frames * 10_000_000 / 48_000) as i64;
        let time = ticks(start);
        let end = ticks(start + pcm.len() as u64 / 2);
        self.sample(track, time, end - time, std::mem::size_of_val(pcm), |dst| {
            // PCM on Windows is interleaved little-endian i16.
            unsafe {
                std::ptr::copy_nonoverlapping(pcm.as_ptr().cast(), dst.as_mut_ptr(), dst.len());
            }
        })
    }

    fn sample(
        &self,
        stream: u32,
        time: i64,
        duration: i64,
        size: usize,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<()> {
        unsafe {
            let buffer = MFCreateMemoryBuffer(size as u32)?;
            let mut ptr = std::ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            fill(std::slice::from_raw_parts_mut(ptr, size));
            buffer.Unlock()?;
            buffer.SetCurrentLength(size as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(duration)?;
            self.writer.WriteSample(stream, &sample)
        }
    }

    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

// BT.709 limited range. Pad odd dimensions with the selected edge pixel,
// never with pixels outside the user's selection.
fn nv12(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    let stride = w.next_multiple_of(2);
    let rows = h.next_multiple_of(2);
    let (y, uv) = dst.split_at_mut(stride * rows);
    for row in (0..rows).step_by(2) {
        for col in (0..stride).step_by(2) {
            let (mut r, mut g, mut b) = (0, 0, 0);
            for j in 0..2 {
                for i in 0..2 {
                    let offset = 4 * ((row + j).min(h - 1) * w + (col + i).min(w - 1));
                    let (bb, gg, rr) = (
                        src[offset] as i32,
                        src[offset + 1] as i32,
                        src[offset + 2] as i32,
                    );
                    b += bb;
                    g += gg;
                    r += rr;
                    y[(row + j) * stride + col + i] =
                        (16 + ((47 * rr + 157 * gg + 16 * bb + 128) >> 8)) as u8;
                }
            }
            let offset = row / 2 * stride + col;
            uv[offset] = (128 + ((-26 * r - 86 * g + 112 * b + 512) >> 10)) as u8;
            uv[offset + 1] = (128 + ((112 * r - 102 * g - 10 * b + 512) >> 10)) as u8;
        }
    }
}

// A silent MP4 may round its duration down to a whole millisecond. MF can
// reject the final tick even though the last video sample is still readable.
// Back up the seek only; frame selection must still use the original time.
fn seek_frame(at: i64, mut seek: impl FnMut(i64) -> Result<()>) -> Result<()> {
    match seek(at) {
        Err(e) if e.code() == MF_E_INVALID_POSITION && at > 0 => {
            seek((at - crate::record::SECOND / 1000).max(0))
        }
        result => result,
    }
}

// Decode the paused presentation timestamp at source resolution. Never sample
// the preview window, which may be scaled, occluded or on another monitor.
pub fn frame(path: &Path, at: i64, area: crate::Area) -> Result<Vec<u8>> {
    use windows::core::Interface;
    let _apt = Apartment::new(COINIT_MULTITHREADED)?;
    let invalid = || windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL);
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(stream, true)?;
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        reader.SetCurrentMediaType(stream, None, &ty)?;
        seek_frame(at, |pos| {
            reader.SetCurrentPosition(&GUID::zeroed(), &crate::preview::timestamp(pos))
        })?;
        // A seek may return the preceding keyframe. Advance to the sample
        // containing the requested time, including variable frame durations.
        let mut selected = None;
        loop {
            let (mut sample, mut flags, mut t) = (None, 0, 0);
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut t),
                Some(&mut sample),
            )?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(invalid());
            }
            if let Some(sample) = sample {
                if t > at && selected.is_some() {
                    break;
                }
                let end = t + sample.GetSampleDuration().unwrap_or(0);
                selected = Some(sample);
                if t >= at || end > at {
                    break;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        let buffer = selected.ok_or_else(invalid)?.ConvertToContiguousBuffer()?;
        let ty = reader.GetCurrentMediaType(stream)?;
        // The decoder can switch to macroblock-aligned dimensions on the first sample.
        let dim = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (stride, rows) = ((dim >> 32) as usize, dim as u32 as usize);
        if !(area.w as usize..=area.w as usize + 256).contains(&stride)
            || !(area.h as usize..=area.h as usize + 256).contains(&rows)
            || (stride | rows) & 1 != 0
        {
            return Err(invalid());
        }

        let mut data = vec![0u8; stride * rows * 3 / 2];
        if let Ok(plane) = buffer.cast::<IMF2DBuffer>() {
            plane.ContiguousCopyTo(&mut data)?;
        } else {
            if buffer.GetCurrentLength()? as usize != data.len() {
                return Err(invalid());
            }
            let mut ptr = std::ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(ptr, data.as_mut_ptr(), data.len());
            buffer.Unlock()?;
        }
        let (y, uv) = data.split_at(stride * rows);
        let mut out = Vec::with_capacity(area.bytes());
        for row in 0..area.h as usize {
            for col in 0..area.w as usize {
                let l = 298 * (y[row * stride + col] as i32 - 16) + 128;
                let i = row / 2 * stride + (col & !1);
                let u = uv[i] as i32 - 128;
                let v = uv[i + 1] as i32 - 128;
                let channel = |c: i32| ((l + c) >> 8).clamp(0, 255) as u8;
                out.extend_from_slice(&[
                    channel(541 * u),
                    channel(-55 * u - 136 * v),
                    channel(459 * v),
                    255,
                ]);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_retries_only_invalid_positions_once_and_never_before_zero() {
        use windows::{Win32::Foundation::E_FAIL, core::Error};
        for (at, code, expected) in [
            (
                19_999_999,
                MF_E_INVALID_POSITION,
                vec![19_999_999, 19_989_999],
            ),
            (1, MF_E_INVALID_POSITION, vec![1, 0]),
            (0, MF_E_INVALID_POSITION, vec![0]),
            (20_000, E_FAIL, vec![20_000]),
        ] {
            let mut calls = Vec::new();
            let err = seek_frame(at, |pos| {
                calls.push(pos);
                Err(Error::from_hresult(code))
            })
            .unwrap_err();
            assert_eq!(err.code(), code);
            assert_eq!(calls, expected);
        }
    }

    #[test]
    fn odd_selection_is_padded_without_sampling_the_desktop() {
        let mut yuv = [0; 6];
        nv12(&[0, 0, 255, 255], 1, 1, &mut yuv);
        assert_eq!(yuv, [63, 63, 63, 63, 102, 240]);
    }

    #[test]
    #[ignore = "requires Windows Media Foundation codecs"]
    fn synthetic_movies() -> Result<()> {
        check_movies(&std::env::current_dir()?.join("target"), true)
    }

    #[test]
    #[ignore = "requires Windows Media Foundation codecs"]
    fn silent_movies_preserve_last_frame() -> Result<()> {
        let dir = tempfile::tempdir()?;
        check_movies(dir.path(), false)
    }

    fn check_movies(dir: &Path, audio: bool) -> Result<()> {
        let _apt = Apartment::new(COINIT_MULTITHREADED)?;
        let _mf = Foundation::new()?;
        let supported = hevc_available();
        eprintln!("HEVC hardware available = {supported}");
        for hevc in [false, true] {
            if hevc && !supported {
                continue;
            }
            let mut options = Options::from_settings(&Default::default());
            options.hevc = hevc;
            options.system = audio;
            let path = dir.join(if hevc { "hevc.mp4" } else { "avc.mp4" });
            let video = Mp4::new(&path, 641, 359, options)?;
            for n in 0..60i64 {
                let mut pixels = vec![0; 641 * 359 * 4];
                for (k, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    p.copy_from_slice(&[
                        (k % 641 / 3) as u8,
                        (k / 641 / 2) as u8,
                        if (k % 641).abs_diff(n as usize * 10) < 25 {
                            255
                        } else {
                            20
                        },
                        255,
                    ]);
                }
                video.video(
                    &pixels,
                    n * 10_000_000 / 30,
                    (n + 1) * 10_000_000 / 30 - n * 10_000_000 / 30,
                )?;
                if !audio {
                    continue;
                }
                let samples: Vec<_> = (n * 1600..(n + 1) * 1600)
                    .flat_map(|i| {
                        [(4000. * (i as f32 * 440. * std::f32::consts::TAU / 48000.).sin()) as i16;
                            2]
                    })
                    .collect();
                video.audio(&samples, n as u64 * 1600)?;
            }
            video.finish()?;
            let pic = frame(
                &path,
                10_010_000,
                crate::Area {
                    x: 0,
                    y: 0,
                    w: 641,
                    h: 359,
                },
            )?;
            assert_eq!(pic.len(), 641 * 359 * 4);
            let pixel = |x, y| &pic[4 * (641 * y + x)..4 * (641 * y + x) + 4];
            assert!(pixel(300usize, 100usize)[2] > 180 && pixel(100, 100)[2] < 80);
            assert!(pixel(200, 300)[1] > pixel(200, 40)[1] + 80);
            let last = frame(
                &path,
                19_999_999,
                crate::Area {
                    x: 0,
                    y: 0,
                    w: 641,
                    h: 359,
                },
            )?;
            // Only the last frame's moving stripe reaches x=610.
            assert!(last[4 * (641 * 100 + 610) + 2] > 180);
        }
        Ok(())
    }
}
