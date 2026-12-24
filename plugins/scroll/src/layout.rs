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
    pub bar: Area,
    pub buttons: Vec<(Area, Action)>,
    pub hint: Area,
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
        let bar = Area::new(bx, by, bw, bh);
        let buttons = actions
            .iter()
            .enumerate()
            .map(|(i, &action)| {
                (
                    Area::new(bx + margin + i as i32 * step, by, step, bh),
                    action,
                )
            })
            .collect();
        let (mut iw, mut ih) = (dimensions.0 as i32, dimensions.1 as i32);
        let hint_width = px(if edit.is_some() { 252 } else { 206 }).min(w - 2 * gap);
        let hy = if bar.bottom() <= hole.y {
            bar.y - hint_height - gap
        } else if hole.y >= hint_height + gap {
            hole.y - hint_height - gap
        } else if bar.bottom() + gap + hint_height <= h {
            bar.bottom() + gap
        } else {
            gap
        };
        let hint = if edit.is_some() {
            Area::new((w - hint_width) / 2, gap, hint_width, hint_height)
        } else {
            Area::new(clamp_x(hole.x, hint_width), hy, hint_width, hint_height)
        };
        // Narrow selections can be smaller than the toolbar or the hint.
        // Reserve their full horizontal span before choosing a preview side.
        let right_edge = hole.right().max(hint.right()).max(bar.right());
        let left_edge = hole.x.min(hint.x).min(bar.x);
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
        let (top_limit, bottom_limit) = if side == 0 {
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
        let preview = edit
            .is_none()
            .then_some(Area::new(anchor + (span - iw) / 2, top, iw, ih));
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
                let layout = Layout::new(screen, hole, dpi, (600, 14000), None);
                let preview = layout.preview.unwrap();
                for a in [preview, layout.bar, layout.hint, layout.size] {
                    assert!(
                        a.x >= 0 && a.y >= 0 && a.right() <= screen.w && a.bottom() <= screen.h
                    );
                }
                for a in [preview, layout.size, layout.hint] {
                    let b = layout.bar;
                    assert!(
                        a.right() <= b.x
                            || a.x >= b.right()
                            || a.bottom() <= b.y
                            || a.y >= b.bottom()
                    );
                }
                if hole.x == 20 {
                    assert!(preview.x > hole.right());
                }
                if hole.x == 1220 {
                    assert!(preview.right() < hole.x);
                }
                assert_eq!(
                    layout.hit(layout.bar.right() - 25, layout.bar.y + 10),
                    Some(Copy)
                );
            }
        }
    }
}
