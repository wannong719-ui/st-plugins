//! Premultiplied BGRA for UpdateLayeredWindow. Label rectangles are opaque.
use crate::{
    Result,
    editor::{Editor, Tool},
    layout::{Action, Layout},
    screen::{Area, Dib},
};
use st_capture_tools::stitch::Stitch;
use tiny_skia::*;
use windows_sys::{Win32::Graphics::Gdi::*, core::w};

fn bgra(rgb: u32) -> Color {
    Color::from_rgba8(rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 255)
}
fn panel(surface: &mut PixmapMut<'_>, area: Area, r: f32, color: u32) {
    let (x, y, w, h) = (area.x as f32, area.y as f32, area.w as f32, area.h as f32);
    let mut p = PathBuilder::new();
    let r = r.min(w * 0.5).min(h * 0.5);
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.quad_to(x + w, y, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.quad_to(x + w, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.quad_to(x, y + h, x, y + h - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    let mut paint = Paint::default();
    paint.set_color(bgra(color));
    surface.fill_path(
        &p.finish().unwrap(),
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn icon(surface: &mut PixmapMut<'_>, area: Area, action: Action, dpi: f32, color: u32) {
    use Action::*;
    let mut path = PathBuilder::new();
    let mut line = |points: &[(f32, f32)]| {
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
    };
    match action {
        Undo => {
            line(&[(-3., -7.), (-8., -2.), (-3., 3.)]);
            line(&[(-8., -2.), (3., -2.)]);
            path.cubic_to(10., -2., 10., 7., 3., 7.);
            path.line_to(-1., 7.);
        }
        Edit => {
            line(&[(0., -7.), (-8., -7.), (-8., 8.), (7., 8.), (7., 0.)]);
            line(&[(-2., 2.), (8., -8.)]);
        }
        Save => {
            line(&[(-7., 0.), (-7., 7.), (7., 7.), (7., 0.)]);
            line(&[(0., -8.), (0., 3.)]);
            line(&[(-4., -1.), (0., 3.), (4., -1.)]);
        }
        Cancel => {
            line(&[(-6., -6.), (6., 6.)]);
            line(&[(6., -6.), (-6., 6.)]);
        }
        Copy => line(&[(-8., 0.), (-2., 6.), (8., -6.)]),
        Draw(Tool::Arrow) => {
            line(&[(-7., 7.), (7., -7.)]);
            line(&[(-1., -7.), (7., -7.), (7., 1.)]);
        }
        Draw(Tool::Rectangle) => line(&[(-7., -7.), (7., -7.), (7., 7.), (-7., 7.), (-7., -7.)]),
        Draw(Tool::Pen) => line(&[
            (-8., 8.),
            (-7., 3.),
            (4., -8.),
            (8., -4.),
            (-3., 7.),
            (-8., 8.),
        ]),
    }
    let mut paint = Paint::default();
    paint.set_color(bgra(color));
    let stroke = Stroke {
        width: 1.7,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    let t = Transform::from_row(
        dpi,
        0.,
        0.,
        dpi,
        (area.x + area.w / 2) as f32,
        (area.y + area.h / 2) as f32,
    );
    surface.stroke_path(&path.finish().unwrap(), &paint, &stroke, t, None);
}

fn label(dib: &mut Dib, a: Area, msg: &str, dpi: f32, color: u32) {
    let msg: Vec<u16> = msg.encode_utf16().collect();
    unsafe {
        let dc = dib.dc;
        let font = CreateFontW(
            -(13. * dpi).round() as i32,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            w!("Microsoft YaHei UI"),
        );
        let old = SelectObject(dc, font);
        SetTextColor(dc, color.swap_bytes() >> 8);
        let mut r = a.rect();
        r.left += 4;
        r.right -= 4;
        DrawTextW(
            dc,
            msg.as_ptr(),
            msg.len() as _,
            &mut r,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    }
    let stride = dib.w as usize * 4;
    let bits = dib.bytes();
    for y in a.y + 2..a.bottom() - 2 {
        let start = y as usize * stride + a.x as usize * 4;
        for p in bits[start + 16..start + (a.w as usize - 4) * 4]
            .as_chunks_mut::<4>()
            .0
        {
            p[3] = 255;
        }
    }
}

fn picture(
    surface: &mut PixmapMut<'_>,
    area: Area,
    stitch: &Stitch,
    edit: Option<&Editor>,
) -> Result<()> {
    let (w, h) = stitch.dimensions();
    let src = PixmapRef::from_bytes(stitch.pixels(), w, h).ok_or("预览尺寸无效")?;
    let mut view = Pixmap::new(area.w as _, area.h as _).ok_or("预览内存不足")?;
    let scale = area.w as f32 / w as f32;
    let sy = if edit.is_some() {
        scale
    } else {
        area.h as f32 / h as f32
    };
    let t = Transform::from_row(scale, 0., 0., sy, 0., -edit.map_or(0, |e| e.offset) as f32);
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };
    view.draw_pixmap(0, 0, src, &paint, t, None);
    if let Some(e) = edit {
        e.render(&mut view.as_mut());
    }
    for pixel in view.data_mut().as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    surface.draw_pixmap(
        area.x,
        area.y,
        view.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Ok(())
}

pub struct Panel<'a> {
    pub layout: &'a Layout,
    pub stitch: &'a Stitch,
    pub edit: Option<&'a Editor>,
    pub light: bool,
    pub hover: Option<Action>,
    pub warning: Option<&'static str>,
}
impl Panel<'_> {
    pub fn paint(&self, dib: &mut Dib) -> Result<()> {
        let l = self.layout;
        let dpi = l.dpi;
        let (bar, fg, hover, green) = if self.light {
            (0xfafafa, 0x333338, 0xe7e7eb, 0x008f60)
        } else {
            (0x1f1f21, 0xdadade, 0x343438, 0x09cf85)
        };
        let (width, height) = self.stitch.dimensions();
        let size = format!("{width} × {height}");
        let (w, h) = (dib.w, dib.h);
        let mut surface =
            PixmapMut::from_bytes(dib.bytes(), w as _, h as _).ok_or("无法绘制预览")?;
        surface.fill(Color::from_rgba8(
            0,
            0,
            0,
            if self.edit.is_some() { 215 } else { 137 },
        ));
        if let Some(e) = self.edit {
            picture(&mut surface, e.view, self.stitch, self.edit)?;
            if e.max_offset > 0 {
                let track = e.view.h;
                let thumb = (track * track / (track + e.max_offset)).max(14);
                let y = e.view.y + (track - thumb) * e.offset / e.max_offset;
                panel(
                    &mut surface,
                    Area::new(e.view.right() + 6, y, 4, thumb),
                    2.,
                    0xbababe,
                );
            }
        } else {
            let a = l.hole;
            let mut edge = Paint::default();
            edge.set_color(bgra(0x09cf85));
            let r = Rect::from_xywh(
                a.x as f32 - 1.,
                a.y as f32 - 1.,
                a.w as f32 + 2.,
                a.h as f32 + 2.,
            )
            .unwrap();
            surface.fill_rect(r, &edge, Transform::identity(), None);
            for y in a.y..a.bottom() {
                let i = ((y * w + a.x) * 4) as usize;
                surface.data_mut()[i..i + a.w as usize * 4].fill(0);
            }
            if let Some(preview) = l.preview {
                panel(
                    &mut surface,
                    Area::new(preview.x - 2, preview.y - 2, preview.w + 4, preview.h + 4),
                    2.,
                    bar,
                );
                picture(&mut surface, preview, self.stitch, None)?;
                let view = self.stitch.viewport();
                if view.len() < height as usize {
                    let track = preview.h;
                    let thumb = (track * view.len() as i32 / height as i32)
                        .max(5)
                        .min(track);
                    let offset =
                        (track - thumb) * view.start as i32 / (height as i32 - view.len() as i32);
                    let thickness = (3. * dpi).round() as i32;
                    let x = preview.right() + thickness;
                    panel(
                        &mut surface,
                        Area::new(x, preview.y, thickness, track),
                        dpi,
                        bar,
                    );
                    panel(
                        &mut surface,
                        Area::new(x, preview.y + offset, thickness, thumb),
                        dpi,
                        green,
                    );
                }
                panel(&mut surface, l.size, 5. * dpi, bar);
            }
        }
        if let Some(a) = l.bar {
            panel(&mut surface, a, 8. * dpi, bar);
        }
        let undo = self
            .edit
            .map_or_else(|| self.stitch.can_undo(), Editor::can_undo);
        for &(a, action) in &l.buttons {
            let selected = self.edit.is_some_and(|e| Action::Draw(e.tool) == action);
            let disabled = action == Action::Undo && !undo;
            if selected || (Some(action) == self.hover && !disabled) {
                let d = (4. * dpi).round() as i32;
                panel(
                    &mut surface,
                    Area::new(a.x + d, a.y + d, a.w - 2 * d, a.h - 2 * d),
                    5. * dpi,
                    hover,
                );
            }
            let color = match action {
                Action::Cancel => 0xf8585a,
                Action::Copy => green,
                _ if selected => green,
                _ if disabled => 0x78787d,
                _ => fg,
            };
            icon(&mut surface, a, action, dpi * 0.92, color);
        }
        if let Some(hint) = l.hint {
            panel(&mut surface, hint, 6. * dpi, bar);
            let tip = if self.edit.is_some() {
                format!("{size}    滚轮查看 · 拖动标注")
            } else if l.bar.is_none() {
                "长截图中 · Enter 复制 · Esc 取消".into()
            } else {
                "上下滚动截取更多内容".into()
            };
            let msg = self
                .hover
                .map(Action::hint)
                .or(self.warning)
                .unwrap_or(&tip);
            let color = if self.hover.is_none() && self.warning.is_some() {
                if self.light { 0xab4c00 } else { 0xffbf56 }
            } else {
                fg
            };
            label(dib, hint, msg, dpi, color);
        }
        if l.preview.is_some() {
            label(dib, l.size, &size, dpi, fg);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    #[test]
    fn fallback_keeps_every_selected_pixel_transparent() -> Result<()> {
        let screen = Area::new(-800, 0, 800, 600);
        let mut dib = Dib::new(screen.w, screen.h)?;
        for hole in [
            Area::new(80, 90, 320, 320),
            Area::new(0, 0, 800, 600),
            Area::new(6, 4, 790, 588),
            Area::new(0, 90, 800, 510),
            Area::new(300, 0, 500, 600),
            Area::new(0, 0, 500, 600),
            Area::new(775, 0, 24, 600),
        ] {
            let stitch = Stitch::new(RgbaImage::from_pixel(
                hole.w as _,
                hole.h as _,
                Rgba([120, 90, 20, 255]),
            ))?;
            for dpi in [1., 1.25, 1.5, 2.] {
                let layout = Layout::new(screen, hole, dpi, stitch.dimensions(), None, false);
                if hole.x == 80 {
                    assert!(layout.bar.is_some() && layout.preview.is_some());
                }
                Panel {
                    layout: &layout,
                    stitch: &stitch,
                    edit: None,
                    light: dpi > 1.25,
                    hover: Some(Action::Copy),
                    warning: None,
                }
                .paint(&mut dib)?;
                let pixels = dib.bytes();
                for y in hole.y..hole.bottom() {
                    let i = ((y * screen.w + hole.x) * 4) as usize;
                    assert!(
                        pixels[i..i + hole.w as usize * 4].iter().all(|&b| b == 0),
                        "control inside {hole:?} at y={y}, dpi={dpi}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn overlay_only_passes_mouse_inside_selection() -> Result<()> {
        let screen = Area::new(0, 0, 1200, 800);
        let hole = Area::new(64, 84, 740, 620);
        let frame = |start: u32| {
            RgbaImage::from_fn(740, 620, |x, y| {
                let y = y + start;
                let value = if y % 130 < 30 && (40..300).contains(&x) {
                    62
                } else if y % 25 < 5 && x > 40 && x < 200 + ((y / 25 * 73) % 500) {
                    135
                } else {
                    250
                };
                Rgba([value, value, value, 255])
            })
        };
        let mut s = Stitch::new(frame(0))?;
        assert_eq!(
            s.append(&frame(250))?,
            st_capture_tools::stitch::Progress::Appended
        );
        assert_eq!(s.dimensions(), (740, 870));
        let mut dib = Dib::new(screen.w, screen.h)?;
        for light in [false, true] {
            let layout = Layout::new(screen, hole, 1.25, s.dimensions(), None, true);
            Panel {
                layout: &layout,
                stitch: &s,
                edit: None,
                light,
                hover: None,
                warning: None,
            }
            .paint(&mut dib)?;
            let pixels = dib.bytes();
            let alpha = |x: i32, y: i32| pixels[((y * screen.w + x) * 4 + 3) as usize];
            assert_eq!(alpha(hole.x, hole.y), 0);
            assert_eq!(alpha(hole.right() - 1, hole.bottom() - 1), 0);
            assert_eq!(alpha(1, 1), 137);
            let bar = layout.bar.unwrap();
            assert_eq!(alpha(bar.x + 10, bar.y + 10), 255);
            let preview = layout.preview.unwrap();
            assert_eq!(alpha(preview.x + 5, preview.y + 5), 255);
            let marker = |y: i32| {
                let i = ((y * screen.w + preview.right() + 5) * 4) as usize;
                &pixels[i..i + 3]
            };
            let accent = if light {
                [0x60, 0x8f, 0]
            } else {
                [0x85, 0xcf, 9]
            };
            assert_ne!(marker(preview.y + 8), accent);
            assert_eq!(marker(preview.bottom() - 8), accent);
            if std::env::var_os("ST_SCROLL_SNAPSHOT").is_some() {
                let original = frame(250);
                let pic = RgbaImage::from_fn(screen.w as _, screen.h as _, |x, y| {
                    let index = ((y * screen.w as u32 + x) * 4) as usize;
                    if hole.contains(x as i32, y as i32) {
                        return *original.get_pixel(x - hole.x as u32, y - hole.y as u32);
                    }
                    let bg = (255 - pixels[index + 3]) / 2;
                    Rgba([
                        pixels[index + 2] + bg,
                        pixels[index + 1] + bg,
                        pixels[index] + bg,
                        255,
                    ])
                });
                pic.save(format!("target/sample-{light}.png")).unwrap();
            }
        }
        Ok(())
    }
}
