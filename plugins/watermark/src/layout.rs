//! Assign a disjoint rectangle to each mark before fitting the rotated text.
//! Coordinates are integral so rounding cannot push the last stamp off the image.
use super::Values;
type Size = (u32, u32);

#[derive(Clone, Copy)]
struct Rect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Rect {
    fn cell(self, col: u32, row: u32, cols: u32, rows: u32) -> Self {
        let left = self.w * col / cols;
        let top = self.h * row / rows;
        Self {
            x: self.x + left,
            y: self.y + top,
            w: self.w * (col + 1) / cols - left,
            h: self.h * (row + 1) / rows - top,
        }
    }
}

// Fraction of the free space within a cell, in thousandths.
struct Slot(Rect, u32, u32);

pub struct Layout {
    area: Rect,
    slots: Vec<Slot>,
    tile_gap: Option<u32>,
}

impl Layout {
    pub fn new((w, h): Size, values: &Values, size: f32) -> Result<Self, &'static str> {
        let margin = (w.min(h) / 40).max(1);
        let area = Rect {
            x: margin,
            y: margin,
            w: w.saturating_sub(2 * margin),
            h: h.saturating_sub(2 * margin),
        };
        let get = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
        let mut slots = Vec::new();
        let mut tile_gap = None;
        let pos = get("position");
        match pos {
            "左上角" => slots.push(Slot(area, 0, 0)),
            "右上角" => slots.push(Slot(area, 1000, 0)),
            "左下角" => slots.push(Slot(area, 0, 1000)),
            "右下角" => slots.push(Slot(area, 1000, 1000)),
            "居中" => slots.push(Slot(area, 500, 500)),
            "三点分布" => {
                for i in 0..3 {
                    let offset = [140, 500, 860][i as usize];
                    if w >= h {
                        slots.push(Slot(area.cell(i, 0, 3, 1), 500, offset));
                    } else {
                        slots.push(Slot(area.cell(0, i, 1, 3), offset, 500));
                    }
                }
            }
            "五点分布" => {
                // Split along the longer side so shallow captures still fit the middle mark.
                let (cols, rows) = if w >= h { (3, 2) } else { (2, 3) };
                let offset = |i, n| {
                    if n == 3 {
                        500
                    } else if i == 0 {
                        350
                    } else {
                        650
                    }
                };
                for i in [0, cols - 1] {
                    for j in [0, rows - 1] {
                        slots.push(Slot(
                            area.cell(i, j, cols, rows),
                            offset(i, cols),
                            offset(j, rows),
                        ));
                    }
                }
                let middle = if w >= h {
                    area.cell(1, 0, 3, 1)
                } else {
                    area.cell(0, 1, 1, 3)
                };
                slots.push(Slot(middle, 500, 500));
            }
            "交错分布" => {
                let (cols, rows) = if w >= h { (3, 3) } else { (2, 5) };
                for row in 0..rows {
                    let shift = row % 2;
                    for col in 0..cols - shift {
                        let mut cell = area.cell(col, row, cols, rows);
                        cell.x += shift * area.w / (2 * cols);
                        slots.push(Slot(cell, 500, 500));
                    }
                }
            }
            "平铺" => {
                let gap = match get("spacing") {
                    "紧凑" => 1.,
                    "标准" => 2.5,
                    "宽松" => 5.,
                    _ => return Err("请选择平铺间距"),
                };
                tile_gap = Some((size * gap).round() as u32);
            }
            _ => return Err("请选择水印排版"),
        }
        Ok(Self {
            area,
            slots,
            tile_gap,
        })
    }

    pub fn limit(&self) -> Size {
        let (w, h) = self
            .slots
            .iter()
            .fold((self.area.w, self.area.h), |(w, h), Slot(c, _, _)| {
                (w.min(c.w), h.min(c.h))
            });
        // Leave room to move even when the label is longer than a cell.
        let percent = if self.slots.len() > 1 { 92 } else { 100 };
        (w * percent / 100, h * percent / 100)
    }

    pub fn positions(&self, (sw, sh): Size) -> Vec<Size> {
        let a = self.area;
        if let Some(gap) = self.tile_gap {
            let (dx, dy) = (sw + gap, sh + gap / 2);
            let cols = 1 + (a.w - sw) / dx;
            let rows = 1 + (a.h - sh) / dy;
            let x = a.x + (a.w - sw - (cols - 1) * dx) / 2;
            let y = a.y + (a.h - sh - (rows - 1) * dy) / 2;
            return (0..rows)
                .flat_map(|j| (0..cols).map(move |i| (x + i * dx, y + j * dy)))
                .collect();
        }
        self.slots
            .iter()
            .map(|Slot(c, x, y)| {
                (
                    c.x + ((c.w - sw) * x + 500) / 1000,
                    c.y + ((c.h - sh) * y + 500) / 1000,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: Size, pos: &str) -> Layout {
        let values = Values::from([
            ("position".into(), pos.into()),
            ("spacing".into(), "标准".into()),
        ]);
        Layout::new(size, &values, 20.).unwrap()
    }

    #[test]
    fn all_stamps_are_whole_and_separated() {
        for size @ (w, h) in [
            (720, 1200),
            (1200, 720),
            (801, 801),
            (1600, 117),
            (133, 1400),
            (48, 80),
        ] {
            for (pos, count) in [
                ("居中", 1),
                ("三点分布", 3),
                ("五点分布", 5),
                ("交错分布", 8),
                ("平铺", 0),
            ] {
                let layout = layout(size, pos);
                let (mw, mh) = layout.limit();
                for mark @ (sw, sh) in [(mw, mh), (mw.min(94), mh.min(41))] {
                    let result = layout.positions(mark);
                    if count != 0 {
                        assert_eq!(result.len(), count);
                    }
                    assert!(!result.is_empty());
                    for (i, &(x, y)) in result.iter().enumerate() {
                        assert!(x > 0 && y > 0 && x + sw < w && y + sh < h);
                        for &(u, v) in &result[..i] {
                            assert!(x.abs_diff(u) > sw || y.abs_diff(v) > sh, "{pos} {w}x{h}");
                        }
                    }
                    if matches!(pos, "居中" | "三点分布" | "五点分布") {
                        assert!(result.iter().any(|&(x, y)| (x * 2 + sw).abs_diff(w) <= 2
                            && (y * 2 + sh).abs_diff(h) <= 2));
                    }
                }
            }
        }
    }
}
