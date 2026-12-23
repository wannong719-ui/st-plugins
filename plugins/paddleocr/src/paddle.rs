//! Horizontal screenshot text. PP-OCRv6 DB detection + CTC recognition.
use super::{Models, Token};
use image::{
    DynamicImage, GenericImageView, RgbImage,
    imageops::{self, FilterType},
};
use ort::{session::Session, value::Tensor};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug)]
struct Region {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Region {
    fn width(self) -> u32 {
        self.right - self.left
    }
    fn height(self) -> u32 {
        self.bottom - self.top
    }
}

fn session(model: &[u8]) -> Result<Session> {
    let threads = std::thread::available_parallelism().map_or(2, |v| v.get().min(6));
    Ok(Session::builder()?
        .with_intra_threads(threads)?
        .commit_from_memory(model)?)
}

pub fn recognize(models: &Models, image: DynamicImage) -> Result<Vec<Vec<Token>>> {
    let start = Instant::now();
    let rgb = image.into_rgb8();
    let mut boxes = detect(models.detector, &rgb)?;
    if boxes.is_empty() {
        return Ok(vec![]);
    }
    if boxes.len() > 512 {
        return Err("too many lines".into());
    }
    // Align left-to-right labels on the same visual row before recognition.
    boxes.sort_by_key(|r| (r.top + r.bottom, r.left));
    let mut rest = boxes.as_mut_slice();
    while let Some(&first) = rest.first() {
        let n =
            rest.partition_point(|b| b.top + b.bottom <= first.top + first.bottom + first.height());
        rest[..n].sort_by_key(|r| r.left);
        rest = &mut rest[n..];
    }
    let mut rec = session(models.recognizer)?;
    let dict = rec
        .metadata()?
        .custom("character")?
        .ok_or("missing dictionary")?;
    let mut alphabet = vec![""];
    alphabet.extend(dict.lines());
    alphabet.push(" ");
    let mut rows = Vec::new();
    for region in boxes {
        if start.elapsed() > models.budget {
            return Err("recognition budget exceeded".into());
        }
        let line = recognize_line(&mut rec, &alphabet, &rgb, region)?;
        if !line.is_empty() {
            rows.push(line);
        }
    }
    Ok(rows)
}

fn detect(detector: &[u8], image: &RgbImage) -> Result<Vec<Region>> {
    let (w, h) = image.dimensions();
    // Avoid shrinking small desktop fonts too far on full-screen captures.
    let side = (w.max(h) as f32 * 0.75).clamp(832., 1344.);
    let scale = if w.max(h) <= 480 {
        2.
    } else {
        side / w.max(h) as f32
    };
    let dimension = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let (sw, sh) = (dimension(w), dimension(h));
    let width = (sw + 32).next_multiple_of(32) as usize;
    let height = (sh + 32).next_multiple_of(32) as usize;
    let (dx, dy) = ((width - sw as usize) / 2, (height - sh as usize) / 2);
    let scaled = imageops::resize(image, sw, sh, FilterType::Triangle);
    let size = width * height;
    let mut input = vec![0f32; 3 * size];
    for y in 0..height {
        let sy = y.saturating_sub(dy).min(sh as usize - 1);
        for x in 0..width {
            let sx = x.saturating_sub(dx).min(sw as usize - 1);
            let [r, g, b] = scaled.get_pixel(sx as u32, sy as u32).0;
            let i = y * width + x;
            input[i] = (b as f32 / 255. - 0.485) / 0.229;
            input[size + i] = (g as f32 / 255. - 0.456) / 0.224;
            input[2 * size + i] = (r as f32 / 255. - 0.406) / 0.225;
        }
    }
    // Inference only needs the tensor. Release the resized pixels before loading the model.
    drop(scaled);
    let mut det = session(detector)?;
    let x = Tensor::from_array(([1, 3, height, width], input))?;
    let result = det.run(ort::inputs![x])?;
    let (shape, probs) = result[0].try_extract_tensor::<f32>()?;
    if **shape != [1, 1, height as i64, width as i64] {
        return Err("unexpected detector output".into());
    }
    let map = |value: f32, pad: usize, resized: u32, original: u32| {
        ((value - pad as f32) * original as f32 / resized as f32)
            .round()
            .clamp(0., original as f32) as u32
    };
    let mut boxes = Vec::new();
    for [left, top, right, bottom] in components(probs, width, height) {
        let region = Region {
            left: map(left, dx, sw, w),
            right: map(right, dx, sw, w),
            top: map(top, dy, sh, h),
            bottom: map(bottom, dy, sh, h),
        };
        if region.width() >= 3 && region.height() >= 4 {
            boxes.push(region);
        }
    }
    Ok(boxes)
}

// Flood fill the detector mask. Grow each shrunken text core by its area /
// perimeter, as in DB postprocessing, with limited overlap between lines.
fn components(probs: &[f32], w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut mask: Vec<bool> = probs.iter().map(|v| *v > 0.3).collect();
    let mut boxes = Vec::new();
    let mut pending = Vec::new();
    for seed in 0..mask.len() {
        if !mask[seed] {
            continue;
        }
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        let (mut count, mut total) = (0, 0.);
        mask[seed] = false;
        pending.push(seed);
        while let Some(i) = pending.pop() {
            let (x, y) = (i % w, i / w);
            l = l.min(x);
            r = r.max(x + 1);
            t = t.min(y);
            b = b.max(y + 1);
            count += 1;
            total += probs[i];
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let next = ny * w + nx;
                    if mask[next] {
                        mask[next] = false;
                        pending.push(next);
                    }
                }
            }
        }
        let (width, height) = ((r - l) as f32, (b - t) as f32);
        if width < 3. || height < 3. || count < 10 || total / (count as f32) < 0.55 {
            continue;
        }
        let pad = 0.75 * width * height / (width + height);
        // A full stop often extends beyond the detector's text core.
        let horizontal = pad * 1.45;
        boxes.push([
            l as f32 - horizontal,
            t as f32 - pad,
            r as f32 + horizontal,
            b as f32 + pad,
        ]);
    }
    boxes
}

fn recognize_line(
    rec: &mut Session,
    alphabet: &[&str],
    image: &RgbImage,
    region: Region,
) -> Result<Vec<Token>> {
    let crop = image.view(region.left, region.top, region.width(), region.height());
    let content = (48 * region.width())
        .div_ceil(region.height())
        .clamp(8, 2048);
    let width = content.next_multiple_of(8).max(64) as usize;
    let scaled = imageops::resize(&*crop, content, 48, FilterType::Triangle);
    let size = width * 48;
    let mut input = vec![0f32; 3 * size];
    for (x, y, pixel) in scaled.enumerate_pixels() {
        let i = y as usize * width + x as usize;
        for c in 0..3 {
            input[c * size + i] = pixel[2 - c] as f32 / 127.5 - 1.;
        }
    }
    drop(scaled);
    let x = Tensor::from_array(([1, 3, 48, width], input))?;
    let outputs = rec.run(ort::inputs![x])?;
    let (shape, probs) = outputs[0].try_extract_tensor::<f32>()?;
    if shape.len() != 3 || shape[0] != 1 || shape[2] as usize != alphabet.len() {
        return Err("unexpected recognizer output".into());
    }
    let peaks = decode(probs, alphabet);
    let steps = shape[1] as usize;
    let pixel = |pos: f32| {
        region.left
            + (pos * width as f32 / steps as f32 * region.width() as f32 / content as f32)
                .round()
                .clamp(0., region.width() as f32) as u32
    };
    let mut words: Vec<Token> = Vec::new();
    let mut space = false;
    let mut left = region.left;
    for (index, &(step, ch)) in peaks.iter().enumerate() {
        let mut right = region.right;
        if let Some(&(next, suffix)) = peaks.get(index + 1) {
            right = pixel((step + next + 1) as f32 / 2.);
            if super::joins_cjk(ch, suffix) {
                // CTC peaks mark ink, so a left-aligned punctuation mark can
                // pull the midpoint inside the preceding Chinese character.
                let radius = (pixel(next as f32) - pixel(step as f32)) / 3;
                right = gap(image, region, right, radius);
            }
        }
        if ch.trim().is_empty() {
            space = true;
        } else if right > left {
            if !space
                && ch.is_ascii()
                && let Some(last) = words.last_mut()
                && last.5.is_ascii()
            {
                last.2 = right;
                last.5.push_str(ch);
            } else {
                words.push((
                    left,
                    region.top,
                    right,
                    region.bottom,
                    space && !words.is_empty(),
                    ch.to_string(),
                ));
            }
            space = false;
        }
        left = right;
    }
    Ok(words)
}

// Find the nearest low-contrast column between glyphs on light or dark
// backgrounds. Limit the search to a fraction of the peak interval.
fn gap(image: &RgbImage, region: Region, x: u32, radius: u32) -> u32 {
    let lo = x.saturating_sub(radius).max(region.left);
    let hi = (x + radius).min(region.right - 1);
    (lo..=hi)
        .min_by_key(|&col| {
            let (mut min, mut max) = (765, 0);
            for y in region.top..region.bottom {
                let [r, g, b] = image[(col, y)].0;
                let value = r as u32 + g as u32 + b as u32;
                min = min.min(value);
                max = max.max(value);
            }
            max - min + col.abs_diff(x) * 12
        })
        .unwrap_or(x)
}

fn decode<'a>(probs: &[f32], alphabet: &[&'a str]) -> Vec<(usize, &'a str)> {
    let mut peaks = Vec::new();
    let mut previous = 0;
    let mut confidence = 0.;
    for (i, step) in probs.chunks_exact(alphabet.len()).enumerate() {
        let mut best = 0;
        for j in 1..step.len() {
            if step[j] > step[best] {
                best = j;
            }
        }
        if best != 0 && previous != best {
            peaks.push((i, alphabet[best]));
            confidence += step[best];
        }
        previous = best;
    }
    if !peaks.is_empty() && confidence / peaks.len() as f32 >= 0.55 {
        peaks
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_models_run_without_sidecar_files() {
        for models in [
            Models {
                budget: std::time::Duration::from_secs(14),
                detector: include_bytes!("../target/paddle/PP-OCRv6_det_tiny.onnx"),
                recognizer: include_bytes!("../target/paddle/PP-OCRv6_rec_tiny.onnx"),
            },
            Models {
                budget: std::time::Duration::from_secs(14),
                detector: include_bytes!("../target/paddle/PP-OCRv6_det_small.onnx"),
                recognizer: include_bytes!("../target/paddle/PP-OCRv6_rec_small.onnx"),
            },
            Models {
                budget: std::time::Duration::from_secs(14),
                detector: include_bytes!("../target/paddle/PP-OCRv6_det_medium.onnx"),
                recognizer: include_bytes!("../target/paddle/PP-OCRv6_rec_medium.onnx"),
            },
        ] {
            let blank =
                DynamicImage::ImageRgb8(RgbImage::from_pixel(240, 64, image::Rgb([255; 3])));
            assert!(recognize(&models, blank).unwrap().is_empty());
            let rec = session(models.recognizer).unwrap();
            let dictionary = rec
                .metadata()
                .unwrap()
                .custom("character")
                .unwrap()
                .unwrap();
            assert!(dictionary.lines().any(|s| s == "字"));
        }
    }

    #[test]
    fn ctc_repeats_require_a_blank() {
        let scores = [0., 1., 0., 1., 1., 0., 0., 1.];
        assert_eq!(decode(&scores, &["", "人"]), [(0, "人"), (3, "人")]);
        assert!(decode(&[0.49, 0.51], &["", "人"]).is_empty());
    }

    #[test]
    fn character_boundary_moves_to_gap_in_both_themes() {
        let region = Region {
            left: 0,
            top: 0,
            right: 30,
            bottom: 20,
        };
        for bg in [0, 255] {
            let img = RgbImage::from_fn(30, 20, |x, y| {
                image::Rgb([if x == 16 || y < 3 { bg } else { 255 - bg }; 3])
            });
            assert_eq!(gap(&img, region, 13, 4), 16);
        }
    }
}
