use image::{DynamicImage, GrayImage, RgbImage};

// Bound both the OCR workload and the allocation, even on multi-monitor captures.
fn zoom(width: u32, height: u32, max: u32) -> u32 {
    let pixels = u64::from(width) * u64::from(height);
    let factor = match pixels {
        ..=1_000_000 => 3,
        1_000_001..=3_700_000 => 2,
        _ => 1,
    };
    factor.min(max / width.max(height))
}

// With RGB ClearType, the blue sample of one pixel is closer to the next
// red sample than their two green samples. Check both orders before using
// the extra horizontal detail. Color alone is not evidence of subpixel text.
fn analyze(rgb: &RgbImage) -> (bool, bool) {
    let (mut green, mut forward, mut reverse) = (0u64, 0u64, 0u64);
    let mut run = 0;
    let mut shortest = u32::MAX;
    for row in rgb.rows() {
        let mut edges = 0;
        let mut prev: Option<[u8; 3]> = None;
        for p in row {
            let [r, g, b] = p.0;
            if let Some([pr, pg, pb]) = prev {
                let edge = g.abs_diff(pg);
                if edge >= 24 {
                    edges += 1;
                    green += u64::from(edge);
                    forward += u64::from(r.abs_diff(pb));
                    reverse += u64::from(b.abs_diff(pr));
                }
            }
            prev = Some(p.0);
        }
        // Avoid magnifying already large, isolated text. Ignore thin rules
        // and long uninterrupted bands from photos or window chrome.
        if edges >= 4 {
            run += 1;
        } else {
            if (7..=72).contains(&run) {
                shortest = shortest.min(run);
            }
            run = 0;
        }
    }
    if (7..=72).contains(&run) {
        shortest = shortest.min(run);
    }
    let subpixel = green > 512 && forward * 3 < green * 2 && reverse > green;
    (subpixel, (20..=72).contains(&shortest))
}

// A flat colored button must not turn into a striped grayscale pattern.
// Only keep RGB detail on edges, smoothing the reconstructed samples.
fn recover_edges(rgb: &mut RgbImage) {
    let width = rgb.width() as usize;
    let mut row = vec![0; width * 3];
    for line in rgb.as_mut().chunks_exact_mut(width * 3) {
        row.copy_from_slice(line);
        for (i, p) in line.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let j = i * 3;
            let left = j.saturating_sub(3);
            let right = (j + 3).min(row.len() - 3);
            let [r, g, b] = [row[j], row[j + 1], row[j + 2]];
            if g.abs_diff(row[left + 1]).max(g.abs_diff(row[right + 1])) < 16 {
                p.fill(g);
            } else {
                let smooth = |a: u8, b: u8, c: u8| {
                    ((u16::from(a) + 6 * u16::from(b) + u16::from(c) + 4) / 8) as u8
                };
                p[0] = smooth(row[left + 2], r, g);
                p[1] = smooth(r, g, b);
                p[2] = smooth(g, b, row[right]);
            }
        }
    }
}

// Stretch low-contrast labels without letting a few outliers set the range.
fn contrast(data: &mut [u8]) {
    let mut bins = [0usize; 256];
    for &v in data.iter() {
        bins[v as usize] += 1;
    }
    let cutoff = data.len() / 400;
    let mut n = 0;
    let low = bins
        .iter()
        .position(|count| {
            n += count;
            n > cutoff
        })
        .unwrap_or(0);
    n = 0;
    let high = bins
        .iter()
        .rposition(|count| {
            n += count;
            n > cutoff
        })
        .unwrap_or(255);
    let range = high - low;
    if !(24..224).contains(&range) {
        return;
    }
    let table: [u8; 256] = std::array::from_fn(|i| {
        ((i.saturating_sub(low).min(range) * 255 + range / 2) / range) as u8
    });
    for v in data {
        *v = table[*v as usize];
    }
}

fn blend(center: u8, adjacent: u8, scale: usize) -> u8 {
    let (a, b) = (u16::from(center), u16::from(adjacent));
    if scale == 3 {
        ((2 * a + b + 1) / 3) as u8
    } else {
        ((3 * a + b + 2) / 4) as u8
    }
}

// Separable interpolation keeps the intermediate buffers in Gray8. Keep
// the sample centers aligned so the inverse coordinate map stays exact.
fn enlarge(input: &[u8], width: usize, height: usize, scale: usize, rgb: bool) -> Vec<u8> {
    let stride = width * scale;
    let mut rows = vec![0; stride * height];
    for (out, row) in rows
        .chunks_exact_mut(stride)
        .zip(input.chunks_exact(input.len() / height))
    {
        if rgb && scale == 3 {
            out.copy_from_slice(row);
        } else if rgb {
            for (pair, p) in out
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<3>().0)
            {
                pair[0] = blend(p[0], p[1], 3);
                pair[1] = blend(p[2], p[1], 3);
            }
        } else {
            for (i, block) in out.chunks_exact_mut(scale).enumerate() {
                block[0] = blend(row[i], row[i.saturating_sub(1)], scale);
                if scale == 3 {
                    block[1] = row[i];
                }
                block[scale - 1] = blend(row[i], row[(i + 1).min(width - 1)], scale);
            }
        }
    }
    let mut pixels = vec![0; rows.len() * scale];
    for (i, out) in pixels.chunks_exact_mut(stride).enumerate() {
        let y = i / scale;
        let row = &rows[y * stride..(y + 1) * stride];
        if scale == 3 && i % scale == 1 {
            out.copy_from_slice(row);
            continue;
        }
        let adjacent = if i % scale == 0 {
            y.saturating_sub(1)
        } else {
            (y + 1).min(height - 1)
        };
        for ((v, a), b) in out.iter_mut().zip(row).zip(&rows[adjacent * stride..]) {
            *v = blend(*a, *b, scale);
        }
    }
    pixels
}

pub(super) fn prepare(image: DynamicImage, max: u32) -> GrayImage {
    let (w, h) = (image.width(), image.height());
    let scale = zoom(w, h, max);
    if scale == 0 {
        return image
            .resize(max, max, image::imageops::FilterType::Triangle)
            .into_luma8();
    }
    if scale == 1 {
        return image.into_luma8();
    }
    let mut rgb = image.into_rgb8();
    let (subpixel, large) = analyze(&rgb);
    if large {
        return DynamicImage::ImageRgb8(rgb).into_luma8();
    }
    let mut bytes = if subpixel {
        recover_edges(&mut rgb);
        rgb.into_raw()
    } else {
        DynamicImage::ImageRgb8(rgb).into_luma8().into_raw()
    };
    contrast(&mut bytes);
    let pixels = enlarge(&bytes, w as usize, h as usize, scale as usize, subpixel);
    GrayImage::from_raw(w * scale, h * scale, pixels).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn zoom_caps_ocr_pixels_and_dimension() {
        assert_eq!(zoom(580, 44, 4096), 3);
        assert_eq!(zoom(1920, 1080, 4096), 2);
        assert_eq!(zoom(2560, 1440, 4096), 1);
        assert_eq!(zoom(3840, 2160, 10000), 1);
        assert_eq!(zoom(4200, 70, 4096), 0);
    }

    #[test]
    fn clear_type_edges_and_solid_colors_are_distinct() {
        let stripe = RgbImage::from_fn(72, 14, |x, _| {
            Rgb(match x % 4 {
                0 => [0, 0, 0],
                1 => [10, 100, 240],
                2 => [255, 255, 255],
                _ => [240, 100, 10],
            })
        });
        assert_eq!(analyze(&stripe), (true, false));
        let mut blue = RgbImage::from_pixel(60, 12, Rgb([20, 50, 195]));
        assert_eq!(analyze(&blue), (false, false));
        recover_edges(&mut blue);
        assert!(blue.as_raw().iter().all(|v| *v == 50));
        let large = RgbImage::from_fn(48, 26, |x, _| Rgb([if x % 8 < 4 { 0 } else { 255 }; 3]));
        assert_eq!(prepare(large.into(), 4096).dimensions(), (48, 26));
    }

    #[test]
    fn gray_labels_get_contrast_and_flat_background_stays_flat() {
        let mut levels = [140, 190, 240];
        contrast(&mut levels);
        assert_eq!(levels, [0, 128, 255]);
        let mut blank = [190; 50];
        contrast(&mut blank);
        assert_eq!(blank, [190; 50]);
        for factor in [2, 3] {
            assert_eq!(
                enlarge(&[85; 3], 1, 3, factor, false),
                vec![85; 3 * factor * factor]
            );
            assert_eq!(
                enlarge(&[85; 9], 1, 3, factor, true),
                vec![85; 3 * factor * factor]
            );
        }
    }
}
