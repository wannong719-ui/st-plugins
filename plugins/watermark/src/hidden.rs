//! Blind watermark. The horizontal (4,0) DCT basis of an 8x8 block
//! is exactly +/-1/8. Compute just this coefficient, scaled by 8.
use super::{Values, mask};
use image::{GrayImage, RgbaImage};
use std::{cell::RefCell, rc::Rc};
struct Cached {
    size: (u32, u32),
    values: Values,
    data: Rc<Vec<u8>>,
}
thread_local! {
    static LAST: RefCell<Option<Cached>> = const { RefCell::new(None) };
}
const BASIS: [i32; 8] = [1, -1, -1, 1, 1, -1, -1, 1];
const SMALL: &str = "图片太小或不透明区域不足，请缩短水印文字或扩大选区";

#[derive(Clone, Copy)]
struct Grid {
    cols: usize,
    rows: usize,
}
impl Grid {
    fn new(n: usize, w: usize, h: usize) -> Option<Self> {
        if w * h < n {
            return None;
        }
        let mut cols = 1usize << n.ilog2().div_ceil(2);
        while cols > w {
            cols /= 2;
        }
        while n / cols > h {
            cols *= 2;
        }
        (cols <= w).then_some(Self {
            cols,
            rows: n / cols,
        })
    }
    fn at(self, x: usize, y: usize) -> usize {
        (y % self.rows) * self.cols + x % self.cols
    }
}

fn coefficient<const BGRA: bool>(block: &[u8], stride: usize) -> Option<i32> {
    // The basis contains only +1 and -1. Accumulate the three channel
    // projections first and convert to luminance once per block. All
    // arithmetic stays integral, including the final truncation toward zero.
    let mut sums = [0i32; 3];
    for y in 0..8 {
        let row = block[y * stride..y * stride + 32].as_chunks::<4>().0;
        let mut alpha = 255;
        for (p, sign) in row.iter().zip(BASIS) {
            alpha &= p[3];
            for (sum, &value) in sums.iter_mut().zip(p) {
                *sum += sign * i32::from(value);
            }
        }
        if alpha != 255 {
            return None;
        }
    }
    let [r, g, b] = if BGRA {
        [sums[2], sums[1], sums[0]]
    } else {
        sums
    };
    Some((77 * r + 150 * g + 29 * b) / 256)
}

// Opposite phases (+/-12) give equal brightness on solid backgrounds.
// Weight repeated bits by distance from the decision boundary.
const STEP: i32 = 24 * 8;
fn vote(sum: i32) -> i32 {
    STEP / 2 - ((sum + STEP / 2).rem_euclid(2 * STEP) - STEP).abs()
}

fn embed<const BGRA: bool>(block: &mut [u8], stride: usize, bit: bool) -> i32 {
    let Some(mut sum) = coefficient::<BGRA>(block, stride) else {
        return 0;
    };
    let target = if bit { STEP / 2 } else { -STEP / 2 };
    // Compensate for clipping on white, black and saturated backgrounds.
    for _ in 0..4 {
        let delta = (target - sum + STEP).rem_euclid(2 * STEP) - STEP;
        if delta.abs() <= 32 {
            break;
        }
        let change = (delta + delta.signum() * 32) / 64;
        for y in 0..8 {
            for (p, s) in block[y * stride..y * stride + 32]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(BASIS)
            {
                for ch in &mut p[..3] {
                    *ch = (i32::from(*ch) + s * change).clamp(0, 255) as u8;
                }
            }
        }
        sum = coefficient::<BGRA>(block, stride).unwrap();
    }
    vote(sum)
}

pub fn write<const BGRA: bool>(img: &mut RgbaImage, values: &Values) -> Result<(), &'static str> {
    let size = img.dimensions();
    let (w, h) = (size.0 as usize / 8, size.1 as usize / 8);
    if w * h < 256 {
        return Err(SMALL);
    }
    let data = LAST.with(|last| {
        if let Some(c) = last
            .borrow()
            .as_ref()
            .filter(|c| c.size == size && &c.values == values)
        {
            return Ok::<_, &'static str>(c.data.clone());
        }
        let data = Rc::new(mask::packet(size, values, w * h / 8)?);
        last.replace(Some(Cached {
            size,
            values: values.clone(),
            data: data.clone(),
        }));
        Ok(data)
    })?;
    let grid =
        Grid::new((data.len() * 8).next_power_of_two(), w, h).unwrap_or(Grid { cols: w, rows: h });
    let data = data.as_slice();
    let n = grid.cols * grid.rows;
    let stride = img.width() as usize * 4;
    let process = |pixels: &mut [u8], first: usize| {
        let mut scores = vec![0i32; n];
        for (offset, row) in pixels.chunks_exact_mut(stride * 8).enumerate() {
            let y = first + offset;
            for x in 0..w {
                let i = grid.at(x, y);
                let bit = data[i / 8 % data.len()] & (1 << (i % 8)) != 0;
                let score = embed::<BGRA>(&mut row[32 * x..], stride, bit);
                scores[i] += if bit { score } else { -score };
            }
        }
        scores
    };
    let scores = if w * h < 16384 {
        process(img.as_mut(), 0)
    } else {
        let rows = h.div_ceil(4);
        std::thread::scope(|scope| {
            let jobs: Vec<_> = img
                .as_mut()
                .chunks_mut(rows * stride * 8)
                .enumerate()
                .map(|(i, part)| scope.spawn(move || process(part, i * rows)))
                .collect();
            let mut total = vec![0i32; n];
            for job in jobs {
                for (dst, add) in total.iter_mut().zip(job.join().unwrap()) {
                    *dst += add;
                }
            }
            total
        })
    };
    if scores[..data.len() * 8].iter().any(|&s| s <= 0) {
        return Err(SMALL);
    }
    Ok(())
}

pub enum Extracted {
    Bitmap(GrayImage),
    LegacyText(String),
}

fn decode(g: Grid, votes: &[i32], x: usize, y: usize) -> Option<Extracted> {
    let bit = |i: usize| votes[g.at(x + i % g.cols, y + i / g.cols)] > 0;
    for i in 0..8 {
        if bit(i) != (mask::MAGIC[0] & (1 << i) != 0) {
            return None;
        }
    }
    let byte = |k: usize| (0..8).fold(0u8, |v, j| v | ((bit(k * 8 + j) as u8) << j));
    let tag = [byte(0), byte(1), byte(2)];
    // Early development builds stored only text. Keep read-only access to
    // those screenshots without inventing a font or layout for them.
    let (prefix, len) = match &tag {
        mask::MAGIC => (
            mask::PREFIX,
            u32::from_le_bytes([byte(3), byte(4), byte(5), byte(6)]) as usize,
        ),
        b"SW1" if byte(3) <= 192 => (4, byte(3) as usize),
        _ => return None,
    };
    if len == 0 || len + prefix + 4 > votes.len() / 8 {
        return None;
    }
    let data: Vec<u8> = (0..prefix + len).map(byte).collect();
    let crc = crc32fast::hash(&data).to_le_bytes();
    if !(0..4).all(|i| byte(data.len() + i) == crc[i]) {
        return None;
    }
    if tag == *mask::MAGIC {
        return mask::unpack(&data[prefix..]).map(Extracted::Bitmap);
    }
    let text = std::str::from_utf8(&data[prefix..]).ok()?;
    (!text.trim().is_empty() && text.chars().count() <= 48 && !text.contains(char::is_control))
        .then(|| Extracted::LegacyText(text.into()))
}

pub fn extract<const BGRA: bool>(img: &RgbaImage) -> Result<Extracted, &'static str> {
    let (w, h) = (img.width() as usize / 8, img.height() as usize / 8);
    let stride = img.width() as usize * 4;
    let pixels = img.as_raw();
    let mut observations = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            observations.push(
                coefficient::<BGRA>(&pixels[8 * y * stride + 32 * x..], stride).map_or(0, vote),
            );
        }
    }
    if w * h >= 128
        && let Some(mask) = decode(Grid { cols: w, rows: h }, &observations, 0, 0)
    {
        return Ok(mask);
    }
    // Try repeated tiles. Only search for a shifted origin after checking the
    // ordinary position, and bound the work for large or unmarked images.
    let mut n = 128;
    while n <= w * h {
        if let Some(g) = Grid::new(n, w, h) {
            let mut votes = vec![0i32; n];
            for (y, row) in observations.chunks(w).enumerate() {
                for (x, &v) in row.iter().enumerate() {
                    votes[g.at(x, y)] += v;
                }
            }
            if let Some(mask) = decode(g, &votes, 0, 0) {
                return Ok(mask);
            }
            if n <= 65536 {
                for i in 1..n {
                    if let Some(mask) = decode(g, &votes, i % g.cols, i / g.cols) {
                        return Ok(mask);
                    }
                }
            }
        }
        n *= 2;
    }
    Err("未检测到完整的隐藏水印，请使用未缩放的原始 PNG 图片")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgba, codecs::jpeg::JpegEncoder};
    fn read<const BGRA: bool>(img: &RgbaImage) -> Result<GrayImage, &'static str> {
        match extract::<BGRA>(img)? {
            Extracted::Bitmap(mask) => Ok(mask),
            Extracted::LegacyText(_) => Err("unexpected legacy text"),
        }
    }

    fn settings() -> Values {
        let mut v = crate::tests::defaults();
        v.insert("hidden".into(), "true".into());
        v
    }
    fn sample(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, (x * y) as u8, 255]))
    }

    #[test]
    fn bitmap_roundtrip_does_not_require_text_or_fonts_to_decode() {
        let mut v = settings();
        let size = (848, 600);
        for pos in [
            "五点分布",
            "居中",
            "交错分布",
            "平铺",
            "三点分布",
            "左上角",
            "右下角",
        ] {
            v.insert("position".into(), pos.into());
            let mut img = RgbaImage::from_pixel(size.0, size.1, Rgba([255; 4]));
            write::<false>(&mut img, &v).unwrap();
            assert!(
                img.pixels()
                    .all(|p| p[0] >= 252 && p[0] == p[1] && p[1] == p[2] && p[3] == 255)
            );
            LAST.with(|last| last.take());
            let out = read::<false>(&img).unwrap();
            let mut expected = GrayImage::from_pixel(size.0, size.1, image::Luma([255]));
            let layer = crate::layer(size, &v).unwrap();
            for (x, y) in layer.positions {
                for (i, j, p) in layer.stamp.enumerate_pixels() {
                    if p[3] >= 112 {
                        expected.put_pixel(x + i, y + j, image::Luma([0]));
                    }
                }
            }
            assert!(out == expected, "{pos}");
        }
    }

    #[test]
    fn projection_matches_per_pixel_luminance() {
        // Include row padding and both positive and negative sums.
        let mut block = [255u8; 8 * 44];
        let mut seed = 17u32;
        for _ in 0..128 {
            let mut expected = [0i32; 2];
            for row in block.as_chunks_mut::<44>().0 {
                for (p, sign) in row.as_chunks_mut::<4>().0.iter_mut().zip(BASIS) {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    p[..3].copy_from_slice(&seed.to_le_bytes()[1..]);
                    let [a, g, b] = [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
                    expected[0] += sign * (77 * a + 150 * g + 29 * b);
                    expected[1] += sign * (29 * a + 150 * g + 77 * b);
                }
            }
            assert_eq!(coefficient::<false>(&block, 44), Some(expected[0] / 256));
            assert_eq!(coefficient::<true>(&block, 44), Some(expected[1] / 256));
        }
        block[7 * 44 + 31] = 254;
        assert_eq!(coefficient::<true>(&block, 44), None);
    }

    #[test]
    fn native_pixels_match_png_and_preserve_colors() {
        let mut rgba = sample(848, 600);
        let mut bgra = rgba.clone();
        crate::swap_rb(bgra.as_mut());
        let mut v = settings();
        write::<false>(&mut rgba, &v).unwrap();
        v.insert("color".into(), "蓝色".into());
        v.insert("opacity".into(), "15%".into());
        write::<true>(&mut bgra, &v).unwrap();
        assert!(read::<false>(&rgba).unwrap() == read::<true>(&bgra).unwrap());
        crate::swap_rb(bgra.as_mut());
        assert!(rgba == bgra);
    }

    #[test]
    fn read_legacy_text_only() {
        let mut data = b"SW1\x03old".to_vec();
        data.extend_from_slice(&crc32fast::hash(&data).to_le_bytes());
        let grid = Grid::new(128, 16, 8).unwrap();
        let mut scores = vec![0; 128];
        for i in 0..data.len() * 8 {
            scores[i] = if data[i / 8] & (1 << (i % 8)) != 0 {
                1
            } else {
                -1
            };
        }
        assert!(matches!(decode(grid,&scores,0,0),Some(Extracted::LegacyText(t)) if t=="old"));
    }

    #[test]
    fn large_diagonal_stamp_fits_the_sample_and_changes_direction() {
        let mut v = settings();
        v.insert("position".into(), "居中".into());
        v.insert("size".into(), "128".into());
        for (angle, up) in [("向右上倾斜", true), ("向右下倾斜", false)] {
            v.insert("angle".into(), angle.into());
            let mut img = sample(848, 600);
            write::<false>(&mut img, &v).unwrap();
            let out = read::<false>(&img).unwrap();
            let mut score = 0i64;
            for (x, y, p) in out.enumerate_pixels() {
                if p[0] < 128 {
                    score += (x as i64 - 424) * (y as i64 - 300);
                }
            }
            assert!(score != 0 && (score < 0) == up);
        }
    }

    #[test]
    fn reject_empty_transparent_damaged_and_undersized() {
        assert!(read::<false>(&sample(848, 600)).is_err());
        assert!(read::<false>(&RgbaImage::new(7, 2)).is_err());
        let v = settings();
        assert!(write::<false>(&mut RgbaImage::new(1024, 512), &v).is_err());
        assert!(write::<false>(&mut sample(32, 24), &v).is_err());
        let mut img = sample(848, 600);
        write::<false>(&mut img, &v).unwrap();
        for p in img.pixels_mut().take(848 * 96) {
            *p = Rgba([255; 4]);
        }
        assert!(read::<false>(&img).is_err());
    }

    #[test]
    fn image_survives_aligned_crop_and_st_jpeg() {
        let v = settings();
        let mut img = sample(1280, 800);
        write::<false>(&mut img, &v).unwrap();
        let original = read::<false>(&img).unwrap();
        let cropped = image::imageops::crop_imm(&img, 24, 16, 1200, 720).to_image();
        assert!(read::<false>(&cropped).unwrap() == original);
        let rgb = DynamicImage::ImageRgba8(img).into_rgb8();
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 92)
            .encode_image(&rgb)
            .unwrap();
        let decoded = image::load_from_memory(&jpeg).unwrap().into_rgba8();
        assert!(read::<false>(&decoded).unwrap() == original);
    }

    #[test]
    #[ignore = "opt-in timing on synthetic screenshots"]
    fn bitmap_timing() {
        use std::{hint::black_box, time::Instant};
        let v = settings();
        for (w, h) in [(800, 600), (1920, 1080), (2560, 1440), (3840, 2160)] {
            let src = sample(w, h);
            let mut img = src.clone();
            LAST.with(|cache| cache.take());
            let mut times = Vec::new();
            for _ in 0..12 {
                img.copy_from_slice(&src);
                let start = Instant::now();
                write::<false>(black_box(&mut img), &v).unwrap();
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            let cold = times.remove(0);
            times.sort_by(f64::total_cmp);
            let start = Instant::now();
            black_box(read::<false>(&img).unwrap());
            eprintln!(
                "{w}x{h} write first {cold:.2}ms median {:.2}ms, read {:.2}ms",
                times[5],
                start.elapsed().as_secs_f64() * 1000.
            );
        }
    }
}
