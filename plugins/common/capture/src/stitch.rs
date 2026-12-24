//! Adapted from ST src/scroll_capture.rs (Apache-2.0). Uses RGBA images without desktop access.
use image::RgbaImage;
type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_HEIGHT: u32 = 16384;
const SAMPLES: usize = 32;

pub struct Stitch {
    size: (u32, u32),
    height: u32,
    pixels: Vec<u8>,
    previous: Vec<[u8; SAMPLES]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Appended,
    Unchanged,
    NoMatch,
}

impl Stitch {
    pub fn new(first: RgbaImage) -> Result<Self> {
        let (width, height) = first.dimensions();
        if width < 24 || !(48..=MAX_HEIGHT).contains(&height) || first.as_raw().len() > MAX_BYTES {
            return Err("滚动区域尺寸无效");
        }
        Ok(Self {
            size: (width, height),
            height,
            previous: samples(&first),
            pixels: first.into_raw(),
        })
    }

    pub fn append(&mut self, next: &RgbaImage) -> Result<Progress> {
        if next.dimensions() != self.size {
            return Err("连续截图的选区已变更");
        }
        let current = samples(next);
        let score = |shift| score(&self.previous, &current, shift);
        if score(0) <= 0.5 {
            return Ok(Progress::Unchanged);
        }
        let max_shift = current.len() * 2 / 3;
        let best = (1..=max_shift)
            .map(|shift| (shift, score(shift)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((shift, error)) = best else {
            return Ok(Progress::NoMatch);
        };
        if error > 3.0
            || error * 1.7 + 0.65 >= score(0)
            || (1..=max_shift)
                .filter(|&other| other.abs_diff(shift) > 2)
                .any(|other| score(other) <= error + 0.30)
        {
            return Ok(Progress::NoMatch);
        }
        let extra = self.size.0 as usize * 4 * shift;
        if self.height + shift as u32 > MAX_HEIGHT || self.pixels.len() + extra > MAX_BYTES {
            return Err("已达到长截图尺寸上限，请保存当前结果");
        }
        self.pixels
            .try_reserve_exact(extra)
            .map_err(|_| "无法为长截图分配内存")?;
        let bytes = next.as_raw();
        let end = self.size.0 as usize * self.size.1 as usize * 4;
        self.pixels.extend_from_slice(&bytes[end - extra..end]);
        self.height += shift as u32;
        self.previous = current;
        Ok(Progress::Appended)
    }

    pub fn into_image(self) -> RgbaImage {
        RgbaImage::from_raw(self.size.0, self.height, self.pixels).expect("whole image rows")
    }
}

fn samples(frame: &RgbaImage) -> Vec<[u8; SAMPLES]> {
    frame
        .as_raw()
        .chunks_exact(frame.width() as usize * 4)
        .take(frame.height() as usize)
        .map(|row| {
            std::array::from_fn(|index| {
                let x = 4 * ((index + 1) * frame.width() as usize / (SAMPLES + 2));
                let luminance = u32::from(row[x]) * 77
                    + u32::from(row[x + 1]) * 150
                    + u32::from(row[x + 2]) * 29;
                (luminance >> 8) as u8
            })
        })
        .collect()
}

fn score(previous: &[[u8; SAMPLES]], current: &[[u8; SAMPLES]], shift: usize) -> f64 {
    let overlap = current.len() - shift;
    let step = (overlap / 72).max(1);
    let total: u64 = (0..overlap)
        .step_by(step)
        .map(|y| {
            previous[shift + y]
                .iter()
                .zip(&current[y])
                .map(|(&a, &b)| u64::from(a.abs_diff(b)))
                .sum::<u64>()
        })
        .sum();
    total as f64 / (overlap.div_ceil(step) * SAMPLES) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(start: u32, band: u32) -> RgbaImage {
        let (width, height) = (64, 120);
        let mut pixels = Vec::new();
        for y in start..start + height {
            for x in 0..width {
                let value = ((y * y + x * y * 7 + x * x + band) % 251) as u8;
                pixels.extend([value, value, value, 255]);
            }
        }
        RgbaImage::from_raw(width, height, pixels).unwrap()
    }

    #[test]
    fn appends_only_new_rows_and_preserves_last_good_frame() -> Result<()> {
        let first = page(0, 0);
        let mut stitch = Stitch::new(first)?;
        assert_eq!(stitch.append(&page(0, 0))?, Progress::Unchanged);
        assert_eq!(stitch.append(&page(200, 15))?, Progress::NoMatch);
        assert_eq!(stitch.append(&page(48, 0))?, Progress::Appended);
        assert_eq!(stitch.append(&page(101, 0))?, Progress::Appended);
        assert_eq!(stitch.height, 221);
        assert_eq!(
            stitch.into_image().as_raw()[101 * 256..],
            *page(101, 0).as_raw()
        );
        Ok(())
    }
}
