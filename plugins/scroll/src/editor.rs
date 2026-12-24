//! Store annotations as paths in original image coordinates. Only the view scales.
use crate::{Result, screen::Area};
use st_capture_tools::stitch::Stitch;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rectangle,
    Arrow,
    Pen,
}
type Point = (f32, f32);
struct Mark {
    tool: Tool,
    points: Vec<Point>,
}

impl Mark {
    fn draw(&self, canvas: &mut PixmapMut<'_>, transform: Transform) {
        let (x, y) = self.points[0];
        let &(u, v) = self.points.last().unwrap();
        let mut path = PathBuilder::new();
        path.move_to(x, y);
        match self.tool {
            Tool::Rectangle => {
                path.line_to(u, y);
                path.line_to(u, v);
                path.line_to(x, v);
                path.close();
            }
            Tool::Pen => {
                for &(a, b) in &self.points[1..] {
                    path.line_to(a, b);
                }
            }
            Tool::Arrow => {
                path.line_to(u, v);
                let angle = (v - y).atan2(u - x);
                let length = ((v - y).hypot(u - x) * 0.42).min(16.);
                for side in [-0.48, 0.48] {
                    path.move_to(u, v);
                    path.line_to(
                        u - length * (angle + side).cos(),
                        v - length * (angle + side).sin(),
                    );
                }
            }
        }
        if let Some(path) = path.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(248, 65, 68, 255);
            let stroke = Stroke {
                width: 3.,
                line_join: LineJoin::Round,
                line_cap: LineCap::Round,
                ..Default::default()
            };
            canvas.stroke_path(&path, &paint, &stroke, transform, None);
        }
    }
}

pub struct Editor {
    pub tool: Tool,
    pub view: Area,
    pub offset: i32,
    pub max_offset: i32,
    scale: f32,
    marks: Vec<Mark>,
    draft: Option<Mark>,
}
impl Editor {
    pub fn new(screen: Area, dimensions: (u32, u32), dpi: f32) -> Self {
        let (w, h) = (dimensions.0 as i32, dimensions.1 as i32);
        let scale = ((screen.w - (60. * dpi) as i32) as f32 / w as f32).min(1.);
        let width = (w as f32 * scale).round() as i32;
        let height = (h as f32 * scale).round() as i32;
        let vh = height.min(screen.h - (120. * dpi) as i32).max(1);
        let view = Area::new((screen.w - width) / 2, (screen.h - vh) / 2, width, vh);
        Self {
            tool: Tool::Rectangle,
            view,
            scale,
            offset: 0,
            max_offset: height - vh,
            marks: vec![],
            draft: None,
        }
    }
    pub fn wheel(&mut self, delta: i32) {
        if self.draft.is_none() {
            self.offset = (self.offset - delta).clamp(0, self.max_offset);
        }
    }
    fn local(&self, x: i32, y: i32) -> Point {
        let a = self.view;
        (
            (x - a.x).clamp(0, a.w - 1) as f32 / self.scale,
            ((y - a.y).clamp(0, a.h - 1) + self.offset) as f32 / self.scale,
        )
    }
    pub fn begin(&mut self, x: i32, y: i32) {
        self.draft = Some(Mark {
            tool: self.tool,
            points: vec![self.local(x, y)],
        });
    }
    pub fn drag(&mut self, x: i32, y: i32) -> bool {
        let p = self.local(x, y);
        let Some(mark) = &mut self.draft else {
            return false;
        };
        if mark.points.last() == Some(&p) {
            return false;
        }
        if mark.tool != Tool::Pen {
            mark.points.truncate(1);
        }
        mark.points.push(p);
        true
    }
    pub fn finish(&mut self) {
        if let Some(m) = self.draft.take().filter(|m| m.points.len() > 1) {
            self.marks.push(m);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.marks.is_empty() || self.draft.is_some()
    }
    pub fn undo(&mut self) {
        if self.draft.take().is_none() {
            self.marks.pop();
        }
    }
    pub fn render(&self, canvas: &mut PixmapMut<'_>) {
        let transform =
            Transform::from_row(self.scale, 0., 0., self.scale, 0., -self.offset as f32);
        for mark in self.marks.iter().chain(&self.draft) {
            mark.draw(canvas, transform);
        }
    }
    pub fn export(&self, stitch: &Stitch) -> Result<Vec<u8>> {
        let (w, h) = stitch.dimensions();
        let mut bytes = stitch.pixels().to_vec();
        let mut canvas = PixmapMut::from_bytes(&mut bytes, w, h).ok_or("长图尺寸无效")?;
        for mark in &self.marks {
            mark.draw(&mut canvas, Transform::identity());
        }
        Ok(bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrolled_annotation_exports_at_source_resolution() -> Result<()> {
        let s = Stitch::new(image::RgbaImage::from_pixel(
            800,
            2000,
            image::Rgba([255; 4]),
        ))?;
        let mut e = Editor::new(Area::new(0, 0, 460, 400), s.dimensions(), 1.);
        e.wheel(-200);
        e.begin(e.view.x + 20, e.view.y + 50);
        e.drag(e.view.x + 100, e.view.y + 90);
        e.finish();
        let pixels = e.export(&s)?;
        assert_eq!(pixels.len(), 800 * 2000 * 4);
        assert_eq!(pixels[(500 * 800 + 70) * 4 + 1], 65);
        assert_eq!(pixels[(100 * 800 + 70) * 4 + 1], 255);
        e.undo();
        assert_eq!(e.export(&s)?, s.pixels());
        Ok(())
    }
}
