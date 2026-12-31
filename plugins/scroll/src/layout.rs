use crate::{
    editor::{Editor, Tool},
    screen::Area,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Undo,
    Edit,
    Save,
    Cancel,
    Copy,
    Draw(Tool),
}
use Action::*;
impl Action {
    pub fn hint(self) -> &'static str {
        match self {
            Undo => "撤销  Ctrl+Z",
            Edit => "结束采集并编辑",
            Save => "保存 PNG  Ctrl+S",
            Cancel => "取消  Esc",
            Copy => "完成并复制  Enter",
            Draw(Tool::Rectangle) => "矩形",
            Draw(Tool::Arrow) => "箭头",
            Draw(Tool::Pen) => "画笔",
        }
    }
}
const CAPTURE: &[Action] = &[Undo, Edit, Save, Cancel, Copy];
const EDIT: &[Action] = &[
    Draw(Tool::Rectangle),
    Draw(Tool::Arrow),
    Draw(Tool::Pen),
    Undo,
    Save,
    Cancel,
    Copy,
];

pub struct Layout {
    pub screen: Area,
    pub hole: Area,
    pub dpi: f32,
    pub bar: Option<Area>,
    pub buttons: Vec<(Area, Action)>,
    pub hint: Option<Area>,
    pub preview: Option<Area>,
    pub size: Area,
}
impl Layout {
    pub fn new(
        screen: Area,
        hole: Area,
        dpi: f32,
        dimensions: (u32, u32),
        edit: Option<&Editor>,
        excluded: bool,
    ) -> Self {
        let px = |n: i32| (n as f32 * dpi).round() as i32;
        let (w, h) = (screen.w, screen.h);
        let (gap, bh, step, margin) = (px(9), px(40), px(38), px(5));
        let actions = if edit.is_some() { EDIT } else { CAPTURE };
        let bw = step * actions.len() as i32 + 2 * margin;
        let clamp_x = |x: i32, width: i32| x.clamp(gap, w - width - gap);
        let hint_height = px(30);
        let min = px(104);
        let floating = (w - hole.right()).max(hole.x) < min + 2 * gap;
        let (bx, by) = if edit.is_some() {
            ((w - bw) / 2, h - bh - gap)
        } else {
            let y = if hole.bottom() + gap + bh <= h {
                hole.bottom() + gap
            } else if !floating && hole.y >= bh + hint_height + 3 * gap {
                hole.y - bh - gap
            } else {
                h - gap - bh
            };
            (clamp_x(hole.right() - bw, bw), y)
        };
        // Without display affinity even a single visible control in the hole
        // becomes part of the next frame. Keep positions stable across ticks.
        let outside = edit.is_none() && !excluded;
        let place = |a: Area, occupied: Option<Area>| {
            if !outside {
                return Some(a);
            }
            [
                a,
                Area {
                    y: hole.y - gap - a.h,
                    ..a
                },
                Area {
                    y: hole.bottom() + gap,
                    ..a
                },
                Area {
                    x: hole.right() + gap,
                    ..a
                },
                Area {
                    x: hole.x - gap - a.w,
                    ..a
                },
            ]
            .into_iter()
            .find(|r| {
                r.x >= 0
                    && r.y >= 0
                    && r.right() <= w
                    && r.bottom() <= h
                    && !r.overlaps(hole)
                    && !occupied.is_some_and(|b| r.overlaps(b))
            })
        };
        let bar = place(Area::new(bx, by, bw, bh), None);
        let buttons = bar
            .into_iter()
            .flat_map(|b| {
                actions.iter().enumerate().map(move |(i, &action)| {
                    (
                        Area::new(b.x + margin + i as i32 * step, b.y, step, bh),
                        action,
                    )
                })
            })
            .collect();
        let (mut iw, mut ih) = (dimensions.0 as i32, dimensions.1 as i32);
        let hint_width = px(if edit.is_some() { 252 } else { 206 }).min(w - 2 * gap);
        let hy = if let Some(b) = bar
            && b.bottom() <= hole.y
        {
            b.y - hint_height - gap
        } else if hole.y >= hint_height + gap {
            hole.y - hint_height - gap
        } else if let Some(b) = bar
            && b.bottom() + gap + hint_height <= h
        {
            b.bottom() + gap
        } else {
            gap
        };
        let hint = place(
            if edit.is_some() {
                Area::new((w - hint_width) / 2, gap, hint_width, hint_height)
            } else {
                Area::new(clamp_x(hole.x, hint_width), hy, hint_width, hint_height)
            },
            bar,
        );
        // Narrow selections can be smaller than the toolbar or the hint.
        // Reserve their full horizontal span before choosing a preview side.
        let mut right_edge = hole.right();
        let mut left_edge = hole.x;
        for a in [bar, hint].into_iter().flatten() {
            right_edge = right_edge.max(a.right());
            left_edge = left_edge.min(a.x);
        }
        let right = w - right_edge - gap * 2;
        let left = left_edge - gap * 2;
        let (available, side) = if right >= min {
            (right, 1)
        } else if left >= min {
            (left, -1)
        } else {
            (px(170).min(w / 4), 0)
        };
        let max_w = available.min(px(320));
        // If the preview has to float over the page, reserve a clear strip
        // above or below the controls for both the image and its dimensions.
        let (top_limit, bottom_limit) = if side == 0
            && let Some(bar) = bar
            && !outside
        {
            let start = 2 * gap + hint_height;
            if bar.y - start >= h - bar.bottom() {
                (start, bar.y - gap)
            } else {
                (bar.bottom() + gap, h - gap)
            }
        } else {
            (gap, h - gap)
        };
        let image_bottom = bottom_limit - px(30);
        let max_h = image_bottom - top_limit;
        let ratio = (max_w as f32 / iw as f32)
            .min(max_h as f32 / ih as f32)
            .min(1.);
        iw = ((iw as f32 * ratio).round() as i32).max(1);
        ih = ((ih as f32 * ratio).round() as i32).max(1);
        let size_w = px(138).min(available);
        let span = iw.max(size_w);
        let anchor = match side {
            1 => right_edge + gap,
            -1 => left_edge - gap - span,
            _ => w - gap - span,
        };
        let top = hole.bottom().clamp(ih + top_limit, image_bottom) - ih;
        let preview = (edit.is_none() && (!outside || side != 0)).then_some(Area::new(
            anchor + (span - iw) / 2,
            top,
            iw,
            ih,
        ));
        let size = Area::new(
            anchor + (span - size_w) / 2,
            top + ih + px(4),
            size_w,
            px(25),
        );
        Self {
            screen,
            hole,
            dpi,
            bar,
            buttons,
            hint,
            preview,
            size,
        }
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.buttons
            .iter()
            .find(|(a, _)| a.contains(x, y))
            .map(|(_, a)| *a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_moves_click_targets_and_restores_editor_controls() {
        let screen = Area::new(-1200, -200, 1200, 800);
        let dimensions = (840, 1600);
        for hole in [
            Area::new(0, 80, 1200, 720),
            Area::new(0, 0, 840, 800),
            Area::new(360, 0, 840, 800),
        ] {
            let layout = Layout::new(screen, hole, 1.5, dimensions, None, false);
            let bar = layout.bar.unwrap();
            assert!(!bar.overlaps(hole));
            assert_eq!(layout.hit(bar.right() - 30, bar.y + 20), Some(Copy));
            assert_eq!(layout.hit(hole.right() - 45, 750), None);
        }
        let full = Area::new(0, 0, screen.w, screen.h);
        let layout = Layout::new(screen, full, 1.5, dimensions, None, false);
        assert!(layout.buttons.is_empty());
        assert!(layout.bar.is_none() && layout.hint.is_none() && layout.preview.is_none());
        let editor = Editor::new(screen, dimensions, 1.5);
        let layout = Layout::new(screen, full, 1.5, dimensions, Some(&editor), false);
        assert_eq!(layout.buttons.len(), EDIT.len());
        assert!(layout.bar.is_some() && layout.hint.is_some());
    }

    #[test]
    fn placement_at_monitor_edges_and_fractional_dpi() {
        for dpi in [1., 1.25, 1.5, 2.] {
            let screen = Area::new(-1920, -200, 1920, 1080);
            for hole in [
                Area::new(20, 20, 600, 650),
                Area::new(1220, 5, 700, 1060),
                Area::new(0, 0, 1920, 1080),
                Area::new(7, 78, 1906, 1000),
                Area::new(10, 104, 1900, 640),
                Area::new(10, 10, 1900, 200),
                Area::new(12, 50, 24, 300),
                Area::new(1880, 50, 24, 300),
            ] {
                let layout = Layout::new(screen, hole, dpi, (600, 14000), None, true);
                let preview = layout.preview.unwrap();
                let bar = layout.bar.unwrap();
                let hint = layout.hint.unwrap();
                for a in [preview, bar, hint, layout.size] {
                    assert!(
                        a.x >= 0 && a.y >= 0 && a.right() <= screen.w && a.bottom() <= screen.h
                    );
                }
                for a in [preview, layout.size, hint] {
                    assert!(!a.overlaps(bar));
                }
                if hole.x == 20 {
                    assert!(preview.x > hole.right());
                }
                if hole.x == 1220 {
                    assert!(preview.right() < hole.x);
                }
                assert_eq!(layout.hit(bar.right() - 25, bar.y + 10), Some(Copy));
            }
        }
    }
}
