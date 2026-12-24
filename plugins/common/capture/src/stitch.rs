//! Vertical screenshot stitching. The desktop and all input stay in the plugin.
use image::RgbaImage;
use std::ops::Range;
type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_HEIGHT: u32 = 16384;
const SAMPLES: usize = 48;
type Row = [u8; SAMPLES];

#[derive(Default, Clone)]
struct View {
    // Origin of the viewport relative to the topmost captured page position.
    offset: usize,
    // Half-open range of rows seen moving in screen coordinates. The rows
    // outside it stay at the two ends of the composite, e.g. a chat composer.
    moving: Range<usize>,
}

struct Insertion {
    rows: Range<usize>,
    before: View,
}

pub struct Stitch {
    size: (u32, u32),
    height: u32,
    pixels: Vec<u8>,
    // One small signature per output row, kept in the same order as pixels.
    rows: Vec<Row>,
    view: View,
    history: Vec<Insertion>,
    // Ignore a stationary page after undo, including minor caret changes.
    undone: Option<Vec<Row>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Appended,
    Prepended,
    Repositioned,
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
            rows: samples(first.as_raw(), width),
            pixels: first.into_raw(),
            view: View::default(),
            history: Vec::new(),
            undone: None,
        })
    }

    fn visible_row(&self, y: usize) -> &Row {
        let offset = if y < self.view.moving.start {
            0
        } else if y >= self.view.moving.end {
            (self.height - self.size.1) as usize
        } else {
            self.view.offset
        };
        &self.rows[y + offset]
    }

    // Sampled signatures can overlook the tip of a glyph at a seam. Walk
    // outwards at full resolution as long as the shifted rows still match.
    // Do not extend a seam for only one or two blinking pixels.
    fn refine_edge(&self, next: &RgbaImage, band: &mut Range<usize>, origin: isize) {
        let height = self.size.1 as usize;
        let travel = self.rows.len() - height;
        let edge = origin.clamp(0, travel as isize) as usize;
        let delta = origin - edge as isize;
        if delta == 0 {
            return;
        }
        let stride = self.size.0 as usize * 4;
        let incoming = |y: usize| &next.as_raw()[y * stride..(y + 1) * stride];
        let (start, end) = (band.start, band.end);
        let mut check = |y: usize| {
            let index = (edge + y) * stride;
            let old = &self.pixels[index..index + stride];
            if incoming((y as isize - delta) as usize) != old {
                return false;
            }
            let new = incoming(y);
            if new != old
                && new
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(old.as_chunks::<4>().0)
                    .filter(|(a, b)| a != b)
                    .nth(2)
                    .is_some()
            {
                band.start = band.start.min(y);
                band.end = band.end.max(y + 1);
            }
            true
        };
        if delta < 0 {
            for y in (0..start).rev() {
                if !check(y) {
                    break;
                }
            }
        } else {
            for y in end..height {
                if !check(y) {
                    break;
                }
            }
        }
    }

    pub fn append(&mut self, next: &RgbaImage) -> Result<Progress> {
        if next.dimensions() != self.size {
            return Err("连续截图的选区已变更");
        }
        let current = samples(next.as_raw(), self.size.0);
        if let Some(old) = &self.undone {
            if !old.iter().zip(&current).any(|(a, b)| changed(a, b)) {
                return Ok(Progress::Unchanged);
            }
            self.undone = None;
        }

        // Grow the observed moving area only on a confirmed match. Blank
        // padding next to a fixed bar can start moving on a later scroll.
        let mut changes = (0..current.len()).filter(|&y| changed(self.visible_row(y), &current[y]));
        let Some(first) = changes.next() else {
            return Ok(Progress::Unchanged);
        };
        let last = changes.next_back().unwrap_or(first);
        let mut band = first..last + 1;
        if !self.view.moving.is_empty() {
            band.start = band.start.min(self.view.moving.start);
            band.end = band.end.max(self.view.moving.end);
        }
        let travel = self.rows.len() - current.len();
        let body = &self.rows[band.start..band.end + travel];
        let incoming = &current[band.clone()];
        let Some(origin) = locate(body, incoming, self.view.offset, current.len()) else {
            return Ok(Progress::NoMatch);
        };
        if origin == self.view.offset as isize {
            return Ok(Progress::Unchanged);
        }
        self.refine_edge(next, &mut band, origin);
        let new_view = View {
            offset: origin.max(0) as usize,
            moving: band.clone(),
        };
        // A return trip through known content changes only the viewport.
        // Crossing an old boundary adds only the part beyond that boundary.
        let (at, source, progress) = if origin < 0 {
            (
                band.start,
                band.start..band.start + origin.unsigned_abs(),
                Progress::Prepended,
            )
        } else if new_view.offset > travel {
            let extra = new_view.offset - travel;
            (
                band.end + travel,
                band.end - extra..band.end,
                Progress::Appended,
            )
        } else {
            self.view = new_view;
            return Ok(Progress::Repositioned);
        };
        let stride = self.size.0 as usize * 4;
        let count = source.len();
        if self.height + count as u32 > MAX_HEIGHT || self.pixels.len() + count * stride > MAX_BYTES
        {
            return Err("已达到长截图尺寸上限，请保存当前结果");
        }
        self.pixels
            .try_reserve_exact(count * stride)
            .map_err(|_| "无法为长截图分配内存")?;
        let bytes = &next.as_raw()[source.start * stride..source.end * stride];
        let index = at * stride;
        self.pixels.splice(index..index, bytes.iter().copied());
        self.rows.splice(at..at, current[source].iter().copied());
        self.height += count as u32;
        self.history.push(Insertion {
            rows: at..at + count,
            before: std::mem::replace(&mut self.view, new_view),
        });
        Ok(progress)
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.size.0, self.height)
    }

    /// The current screen's location in the preview, in original pixels.
    pub fn viewport(&self) -> Range<u32> {
        let start = self.view.offset as u32;
        start..start + self.size.1
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(Insertion { rows, before }) = self.history.pop() else {
            return false;
        };
        if self.undone.is_none() {
            self.undone = Some(
                (0..self.size.1 as usize)
                    .map(|y| *self.visible_row(y))
                    .collect(),
            );
        }
        let stride = self.size.0 as usize * 4;
        self.height -= rows.len() as u32;
        self.pixels.drain(rows.start * stride..rows.end * stride);
        self.rows.drain(rows);
        self.view = before;
        true
    }

    pub fn into_image(self) -> RgbaImage {
        RgbaImage::from_raw(self.size.0, self.height, self.pixels).expect("whole image rows")
    }
}

fn samples(frame: &[u8], width: u32) -> Vec<Row> {
    let width = width as usize;
    frame
        .chunks_exact(width * 4)
        .map(|row| {
            std::array::from_fn(|index| {
                let x = 4 * ((index + 1) * width / (SAMPLES + 1));
                let luminance = u32::from(row[x]) * 77
                    + u32::from(row[x + 1]) * 150
                    + u32::from(row[x + 2]) * 29;
                (luminance >> 8) as u8
            })
        })
        .collect()
}

// A single blinking caret or thin scroll thumb cannot move the boundary.
fn changed(a: &Row, b: &Row) -> bool {
    let mut different = 0;
    for (&x, &y) in a.iter().zip(b) {
        if x.abs_diff(y) > 4 {
            different += 1;
            if different >= 3 {
                return true;
            }
        }
    }
    false
}

// Candidate origins are signed positions within the stitched body. Negative
// origins reveal earlier rows. Interior origins compare the entire viewport.
fn locate(body: &[Row], current: &[Row], previous: usize, viewport: usize) -> Option<isize> {
    let height = current.len();
    if height < 12 {
        return None;
    }
    let travel = (body.len() - height) as isize;
    let previous = previous as isize;
    // One short message may move farther than the height of its text.
    // Keep at least twelve rows of evidence, even on a nearly empty page.
    let reach = (viewport * 2 / 3).min(height - 12) as isize;
    let score = |origin: isize| {
        let old = origin.max(0) as usize;
        let new = (-origin).max(0) as usize;
        let n = (body.len() - old).min(height - new);
        let a = &body[old..old + n];
        let b = &current[new..new + n];
        let error = difference(a, b, origin == previous);
        if origin != previous && error.is_finite() {
            // Two blank margins can otherwise look like a perfect match in
            // the opposite direction. Short overlaps require a close match.
            if (n * 3 < height && error > 0.5)
                || !a.iter().any(|row| changed(&a[0], row))
                || !b.iter().any(|row| changed(&b[0], row))
            {
                return f64::INFINITY;
            }
        }
        error
    };
    let baseline = score(previous);
    if baseline <= 0.5 {
        return Some(previous);
    }
    let low = previous - reach;
    let high = previous + reach;
    let mut scores: Vec<_> = (low..=high)
        .filter(|&y| y != previous)
        .map(|y| (y, score(y)))
        .collect();
    // If a large reverse scroll skipped frames, try rejoining the known
    // image. Never bridge an unseen gap beyond either end.
    if travel > 0 && !scores.iter().any(|&(_, d)| d <= 3.0) {
        scores.extend(
            (-reach..=travel + reach)
                .filter(|&y| y < low || y > high)
                .map(|y| (y, score(y))),
        );
    }
    let &(best, error) = scores.iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    if error > 3.0
        || error * 1.7 + 0.65 >= baseline
        || scores
            .iter()
            .any(|&(y, d)| y.abs_diff(best) > 2 && d <= error + 0.30)
    {
        return None;
    }
    Some(best)
}

// Check all rows to avoid aliasing line spacing. Discard poor candidates
// early, retaining the full unshifted score for the improvement test.
fn difference(old: &[Row], new: &[Row], baseline: bool) -> f64 {
    let count = (old.len() * SAMPLES) as u64;
    let limit = if baseline { u64::MAX } else { count * 33 / 10 };
    let mut total = 0u64;
    for (a, b) in old.iter().zip(new) {
        total += a
            .iter()
            .zip(b)
            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
            .sum::<u64>();
        if total > limit {
            return f64::INFINITY;
        }
    }
    total as f64 / count as f64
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
    fn undo_restores_alignment_without_a_frame_stack() -> Result<()> {
        let mut stitch = Stitch::new(page(0, 0))?;
        assert!(!stitch.undo());
        stitch.append(&page(45, 0))?;
        stitch.append(&page(96, 0))?;
        assert!(stitch.undo());
        assert_eq!(stitch.dimensions(), (64, 165));
        assert_eq!(stitch.append(&page(45, 0))?, Progress::Unchanged);
        assert_eq!(stitch.append(&page(51, 0))?, Progress::Appended);
        assert!(stitch.undo());
        assert!(stitch.undo());
        assert!(!stitch.can_undo());
        assert_eq!(stitch.pixels(), page(0, 0).as_raw());
        Ok(())
    }

    #[test]
    fn ambiguous_periodic_patterns_are_rejected() -> Result<()> {
        let frame = |offset: u32| {
            RgbaImage::from_fn(96, 100, |_, y| {
                image::Rgba([((y + offset) % 10 * 20) as u8; 4])
            })
        };
        let mut stitch = Stitch::new(frame(0))?;
        assert_eq!(stitch.append(&frame(3))?, Progress::NoMatch);
        assert!(!stitch.can_undo());
        Ok(())
    }

    #[test]
    fn height_limit_keeps_the_result_and_undo_available() -> Result<()> {
        let frame = |start: u32| {
            RgbaImage::from_fn(32, 8192, |x, y| {
                let y = y + start;
                image::Rgba([
                    ((x * y + y * y) % 251) as u8,
                    (y % 239) as u8,
                    ((y / 7) % 211) as u8,
                    255,
                ])
            })
        };
        let mut stitch = Stitch::new(frame(0))?;
        for y in [4096, 8192] {
            assert_eq!(stitch.append(&frame(y))?, Progress::Appended);
        }
        assert!(stitch.append(&frame(8193)).is_err());
        assert_eq!(stitch.dimensions(), (32, MAX_HEIGHT));
        assert!(stitch.undo());
        assert_eq!(stitch.dimensions(), (32, 12288));
        Ok(())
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

    fn chat(start: u32, body: u32, caret: bool) -> RgbaImage {
        // The header and the composer never move, even when their combined
        // height exceeds the visible chat history. Blink right on a sample.
        RgbaImage::from_fn(196, body + 118, |x, y| {
            let v = if y < 28 {
                (x * 31 + y * 17) % 255
            } else if y >= 28 + body {
                let y = y - 28 - body;
                if caret && (20..22).contains(&x) && (15..35).contains(&y) {
                    255
                } else if x > 4 && x < 188 && (5..85).contains(&y) {
                    52 + (x / 20 + y / 10) % 9
                } else {
                    24
                }
            } else {
                let y = start + y - 28;
                (x * 13 + y * y * 7 + x * y * 3 + y / 3) % 251
            } as u8;
            image::Rgba([v, v, v, 255])
        })
    }

    #[test]
    fn bidirectional_chat_keeps_fixed_bars_and_caret_only_once() -> Result<()> {
        let mut s = Stitch::new(chat(300, 108, false))?;
        assert_eq!(s.append(&chat(300, 108, true))?, Progress::Unchanged);
        assert!(!s.can_undo());
        for (origin, expected, upper, lower) in [
            (248, Progress::Prepended, 248, 300),
            (190, Progress::Prepended, 190, 300),
            (236, Progress::Repositioned, 190, 300),
            (288, Progress::Repositioned, 190, 300),
            (325, Progress::Appended, 190, 325),
            (375, Progress::Appended, 190, 375),
            // A fast reverse jump skips several already captured viewports.
            (205, Progress::Repositioned, 190, 375),
            (162, Progress::Prepended, 162, 375),
            (220, Progress::Repositioned, 162, 375),
        ] {
            assert_eq!(
                s.append(&chat(origin, 108, origin % 2 == 0))?,
                expected,
                "at {origin}"
            );
            assert_eq!(s.viewport(), origin - upper..origin - upper + 226);
            assert_eq!(s.dimensions(), (196, 226 + lower - upper));
            assert!(
                s.pixels() == chat(upper, 108 + lower - upper, false).as_raw(),
                "at {origin}"
            );
        }
        // Returning to known content never creates an undo step.
        assert!(s.undo());
        assert!(s.pixels() == chat(190, 108 + 375 - 190, false).as_raw());
        assert!(s.undo());
        assert!(s.pixels() == chat(190, 108 + 325 - 190, false).as_raw());
        Ok(())
    }

    #[test]
    fn undo_at_either_end_does_not_reinsert_on_caret_blink() -> Result<()> {
        let mut s = Stitch::new(chat(100, 140, false))?;
        for origin in [55, 145] {
            s.append(&chat(origin, 140, true))?;
            assert!(s.undo());
            assert_eq!(s.append(&chat(origin, 140, false))?, Progress::Unchanged);
            assert_eq!(s.append(&chat(origin, 140, true))?, Progress::Unchanged);
            assert!(s.pixels() == chat(100, 140, false).as_raw());
            assert_eq!(s.append(&chat(100, 140, false))?, Progress::Unchanged);
        }
        Ok(())
    }

    #[test]
    fn missed_frame_keeps_both_ends_and_the_last_valid_position() -> Result<()> {
        let mut s = Stitch::new(chat(150, 120, false))?;
        s.append(&chat(110, 120, true))?;
        let old = s.viewport();
        assert_eq!(s.append(&chat(619, 120, false))?, Progress::NoMatch);
        assert_eq!(s.viewport(), old);
        assert_eq!(s.append(&chat(169, 120, false))?, Progress::Appended);
        assert!(s.pixels() == chat(110, 179, false).as_raw());
        Ok(())
    }

    #[test]
    fn sparse_text_with_blank_padding_keeps_every_pixel() -> Result<()> {
        let frame = |start: u32, height: u32| {
            RgbaImage::from_fn(789, height + 137, |x, y| {
                let value = if y < 32 {
                    42
                } else if y >= height + 32 {
                    if x > 40 && x < 777 && y > height + 38 {
                        54
                    } else {
                        24
                    }
                } else {
                    let y = y - 32 + start;
                    let line = y / 44;
                    let xx = x.saturating_sub(40);
                    if x > 40
                        && xx < 100 + line * 141 % 501
                        && y % 44 < 16
                        && (xx * 17 + y * 11 + xx * y) % 23 < 10
                    {
                        203
                    } else {
                        24
                    }
                };
                image::Rgba([value, value, value, 255])
            })
        };
        let mut s = Stitch::new(frame(425, 320))?;
        let (mut first, mut last) = (425, 425);
        for pos in [
            520, 598, 680, 599, 456, 357, 280, 225, 305, 396, 475, 552, 630, 714,
        ] {
            let status = s.append(&frame(pos, 320))?;
            assert_ne!(status, Progress::NoMatch, "at {pos}");
            first = first.min(pos);
            last = last.max(pos);
            assert_eq!(s.dimensions().1, 457 + last - first, "at {pos}");
            let expected = frame(first, 320 + last - first);
            let difference = s
                .pixels()
                .iter()
                .zip(expected.as_raw())
                .position(|(a, b)| a != b);
            assert_eq!(
                difference,
                None,
                "at {pos}, row {:?}",
                difference.map(|i| i / 789 / 4)
            );
        }
        Ok(())
    }

    #[test]
    fn small_glyphs_between_samples_are_not_left_in_the_fixed_strip() -> Result<()> {
        let frame = |start: u32, height: u32| {
            RgbaImage::from_fn(784, height + 64, |x, y| {
                let v = if y < 24 || y >= 24 + height {
                    54
                } else {
                    let y = y + start - 24;
                    if (50..165).contains(&y) {
                        ((x * y + y * y + 3 * x) % 251) as u8
                    } else if (36..44).contains(&x) {
                        (y % 180 + 40) as u8
                    } else {
                        24
                    }
                };
                image::Rgba([v, v, v, 255])
            })
        };
        for (from, to) in [(40, 70), (70, 40)] {
            let mut s = Stitch::new(frame(from, 140))?;
            let _ = s.append(&frame(to, 140))?;
            assert_eq!(s.dimensions(), (784, 234));
            assert!(s.pixels() == frame(40, 170).as_raw());
        }
        Ok(())
    }

    #[test]
    fn a_single_message_can_move_through_blank_space_in_both_directions() -> Result<()> {
        let frame = |start: u32, height: u32| {
            RgbaImage::from_fn(480, height + 100, |x, y| {
                let v = if y >= height {
                    54
                } else if (140..161).contains(&(y + start)) && (42..295).contains(&x) {
                    ((x * 13 + (y + start) * 47) % 190 + 40) as u8
                } else {
                    24
                };
                image::Rgba([v, v, v, 255])
            })
        };
        for (from, to) in [(100, 20), (20, 100)] {
            let mut s = Stitch::new(frame(from, 210))?;
            s.append(&frame(to, 210))?;
            assert_eq!(s.dimensions(), (480, 390));
            assert!(s.pixels() == frame(20, 290).as_raw());
        }
        Ok(())
    }
}
