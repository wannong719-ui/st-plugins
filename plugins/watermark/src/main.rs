mod hidden;
mod layout;
mod mask;
#[path = "../../common/png.rs"]
mod png;
mod stamp;

use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use serde_json::json;
use st_plugin_protocol::{Reply, Request, dispatch_reusable};
use std::{collections::BTreeMap, process::ExitCode};

type Values = BTreeMap<String, String>;
type Failure = (&'static str, String);

// Straight-alpha source-over. Round only once so opaque screenshots stay fully opaque.
fn overlay(image: &mut RgbaImage, stamp: &RgbaImage, x: u32, y: u32) {
    for (u, v, src) in stamp.enumerate_pixels() {
        if src[3] == 0 {
            continue;
        }
        let dst = image.get_pixel_mut(x + u, y + v);
        let front = u32::from(src[3]) * 255;
        let back = u32::from(dst[3]) * u32::from(255 - src[3]);
        let total = front + back;
        for i in 0..3 {
            dst[i] =
                ((u32::from(src[i]) * front + u32::from(dst[i]) * back + total / 2) / total) as u8;
        }
        dst[3] = ((total + 127) / 255) as u8;
    }
}

fn validate(values: &Values) -> Result<&str, &'static str> {
    let text = values.get("text").map_or("", |s| s.trim());
    if text.is_empty() || text.chars().count() > 48 || text.contains(char::is_control) {
        return Err("请在水印设置中输入 1 至 48 个字的单行水印");
    }
    Ok(text)
}

struct Layer {
    stamp: RgbaImage,
    positions: Vec<(u32, u32)>,
}
fn layer((w, h): (u32, u32), values: &Values) -> Result<Layer, &'static str> {
    let text = validate(values)?;
    let get = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
    let angle = match get("angle") {
        "水平" => 0.,
        "向右上倾斜" => -25.,
        "向右下倾斜" => 25.,
        _ => return Err("请选择水印方向"),
    };
    let (color, opacity) = if get("st_action") == "preview" {
        // The temporary overlay is independent of saved visible-mode styling.
        (0x777f8a, 60)
    } else if get("hidden") == "true" {
        (0, 100)
    } else {
        let color = match get("color") {
            "灰色" => 0x777f8a,
            "白色" => 0xffffff,
            "黑色" => 0x000000,
            "红色" => 0xda343f,
            "蓝色" => 0x2463d4,
            _ => return Err("请选择水印颜色"),
        };
        let opacity = get("opacity")
            .strip_suffix('%')
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| matches!(n, 15 | 25 | 40 | 60 | 80 | 100))
            .ok_or("请选择不透明度")?;
        (color, opacity)
    };
    let size = match get("size") {
        "自动" => (w.min(h) as f32 * 0.049).clamp(14., 256.),
        px => px
            .parse::<u16>()
            .ok()
            .filter(|n| (8..=256).contains(n))
            .ok_or("字号请输入自动或 8 至 256 的整数")? as f32,
    };
    let layout = layout::Layout::new((w, h), values, size)?;
    let stamp = stamp::render(
        text,
        angle,
        size,
        layout.limit(),
        color,
        (opacity * 255 + 50) / 100,
    )?;
    Ok(Layer {
        positions: layout.positions(stamp.dimensions()),
        stamp,
    })
}

fn apply(image: &mut RgbaImage, values: &Values) -> Result<(), &'static str> {
    if values.get("hidden").is_some_and(|v| v == "true") {
        return hidden::write::<false>(image, values);
    }
    let layer = layer(image.dimensions(), values)?;
    for (x, y) in layer.positions {
        overlay(image, &layer.stamp, x, y);
    }
    Ok(())
}

fn dimensions(req: &Request) -> Result<(u32, u32), Failure> {
    let bad = || ("INVALID_INPUT", "图片尺寸无效".into());
    let (w, h) = req
        .value
        .as_deref()
        .and_then(|s| s.split_once('x'))
        .ok_or_else(bad)?;
    let w = w.parse::<u32>().map_err(|_| bad())?;
    let h = h.parse::<u32>().map_err(|_| bad())?;
    if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) || w * h > 64 * 1024 * 1024 {
        return Err(bad());
    }
    Ok((w, h))
}

fn encode(image: &RgbaImage, buf: &mut Vec<u8>) -> Result<(), Failure> {
    PngEncoder::new(buf)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| ("INTERNAL", "水印图片编码失败".into()))
}

fn swap_rb(bytes: &mut [u8]) {
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
}

fn process(request: Request, body: Vec<u8>) -> Result<Reply, Failure> {
    let invalid = |msg: &str| ("INVALID_CONFIG", msg.to_owned());
    let values = &request.settings;
    let action = values.get("st_action").map(String::as_str);
    let preview = action == Some("preview");
    if preview && request.kind != "layer" {
        return Err(invalid("排版预览仅接受图层请求"));
    }
    if request.kind == "layer" {
        if action == Some("extract") {
            return Err(invalid("提取隐藏水印需要原始图片"));
        }
        if !preview && values.get("hidden").is_some_and(|v| v == "true") {
            return Err(invalid("隐藏水印需要原始图片"));
        }
        let layer = layer(dimensions(&request)?, values).map_err(invalid)?;
        let mut data = (layer.positions.len() as u32).to_le_bytes().to_vec();
        for (x, y) in layer.positions {
            data.extend(x.to_le_bytes());
            data.extend(y.to_le_bytes());
        }
        encode(&layer.stamp, &mut data)?;
        return Ok((json!({"type":"layer"}), data));
    }
    let raw = request.kind == "bgra";
    let mut image = if raw {
        let (w, h) = dimensions(&request)?;
        if body.len() != w as usize * h as usize * 4 {
            return Err(("INVALID_INPUT", "图片长度不匹配".into()));
        }
        RgbaImage::from_raw(w, h, body).unwrap()
    } else {
        png::decode(body)
            .map_err(|_| ("INVALID_INPUT", "请使用有效的 PNG 图片".into()))?
            .into_rgba8()
    };
    if action == Some("extract") {
        let mask = if raw {
            hidden::extract::<true>(&image)
        } else {
            hidden::extract::<false>(&image)
        }
        .map_err(|s| ("NOT_FOUND", s.to_owned()))?;
        let mask = match mask {
            hidden::Extracted::Bitmap(mask) => mask,
            hidden::Extracted::LegacyText(text) => {
                return Ok((json!({"type":"text","value":text}), Vec::new()));
            }
        };
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                mask.as_raw(),
                mask.width(),
                mask.height(),
                image::ExtendedColorType::L8,
            )
            .map_err(|_| ("INTERNAL", "水印图案编码失败".into()))?;
        return Ok((json!({"type":"image","mime":"image/png"}), png));
    }
    // Hidden mode modifies all three color channels equally. Use native
    // channel order for the luminance measurement and skip two full swaps.
    if raw && values.get("hidden").is_some_and(|s| s == "true") {
        hidden::write::<true>(&mut image, values).map_err(invalid)?;
        return Ok((json!({"type":"bgra"}), image.into_raw()));
    }
    if raw {
        swap_rb(image.as_mut());
    }
    apply(&mut image, values).map_err(invalid)?;
    if raw {
        let mut data = image.into_raw();
        swap_rb(&mut data);
        return Ok((json!({"type":"bgra"}), data));
    }
    let mut data = Vec::new();
    encode(&image, &mut data)?;
    Ok((json!({"type":"image","mime":"image/png"}), data))
}

fn main() -> ExitCode {
    // Reuse GDI+ across draft edits. No graphics objects outlive a request,
    // and an extraction-only process never initializes the font renderer.
    let session = std::cell::OnceCell::new();
    dispatch_reusable(&["image", "layer", "bgra"], |request, body| {
        if request
            .settings
            .get("st_action")
            .is_none_or(|v| v != "extract")
        {
            session
                .get_or_init(stamp::Session::start)
                .as_ref()
                .map_err(|e| ("INTERNAL", (*e).to_owned()))?;
        }
        process(request, body)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn defaults() -> Values {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../settings.json")).unwrap();
        schema["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["key"].as_str().unwrap().into(),
                    f["default"].as_str().unwrap().into(),
                )
            })
            .collect()
    }

    #[test]
    fn preview_is_a_layer_only_and_uses_the_plugins_style() {
        let mut settings = defaults();
        settings.insert("hidden".into(), "true".into());
        settings.insert("color".into(), "红色".into());
        settings.insert("opacity".into(), "100%".into());
        let mut request = Request {
            kind: "layer".into(),
            bytes: 0,
            settings,
            value: Some("640x400".into()),
            mime: None,
            field: None,
        };
        let mut expected = defaults();
        expected.insert("opacity".into(), "60%".into());
        let reference = layer((640, 400), &expected).unwrap();
        request
            .settings
            .insert("st_action".into(), "preview".into());
        let (header, bytes) = process(request, vec![]).unwrap();
        assert_eq!(header["type"], "layer");
        let n = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        assert_eq!(n, reference.positions.len());
        for (pos, &(x, y)) in bytes[4..4 + n * 8]
            .as_chunks::<8>()
            .0
            .iter()
            .zip(&reference.positions)
        {
            assert_eq!(&pos[..4], x.to_le_bytes());
            assert_eq!(&pos[4..], y.to_le_bytes());
        }
        let stamp = image::load_from_memory(&bytes[4 + n * 8..])
            .unwrap()
            .into_rgba8();
        assert_eq!(stamp, reference.stamp);
        for (kind, action) in [
            ("image", "preview"),
            ("bgra", "preview"),
            ("layer", "extract"),
        ] {
            let settings = Values::from([("st_action".into(), action.into())]);
            let req = Request {
                kind: kind.into(),
                bytes: 0,
                settings,
                value: None,
                mime: None,
                field: None,
            };
            assert_eq!(process(req, vec![]).unwrap_err().0, "INVALID_CONFIG");
        }
    }

    #[test]
    fn default_five_marks_do_not_build_up_opacity() {
        let mut img = RgbaImage::new(640, 420);
        apply(&mut img, &defaults()).unwrap();
        let mut quadrants = [0; 4];
        for (x, y, p) in img.enumerate_pixels() {
            assert!(p[3] <= 102);
            if p[3] > 0 {
                quadrants[((x >= 320) as usize) + 2 * ((y >= 210) as usize)] += 1;
            }
        }
        assert!(quadrants.iter().all(|count| *count > 100));
        assert!(img.pixels().any(|p| p[3] == 0));
    }

    #[test]
    fn single_marks_fit_inside_each_region() {
        let mut settings = defaults();
        settings.insert("text".into(), "测试 ST".into());
        settings.insert("color".into(), "蓝色".into());
        settings.insert("opacity".into(), "100%".into());
        for (pos, col, row) in [
            ("居中", 1, 1),
            ("左上角", 0, 0),
            ("右上角", 2, 0),
            ("左下角", 0, 2),
            ("右下角", 2, 2),
        ] {
            settings.insert("position".into(), pos.into());
            for angle in ["向右上倾斜", "向右下倾斜", "水平"] {
                settings.insert("angle".into(), angle.into());
                let mut img = RgbaImage::from_pixel(600, 360, image::Rgba([255; 4]));
                apply(&mut img, &settings).unwrap();
                let mut count = 0;
                for (x, y, p) in img.enumerate_pixels() {
                    assert_eq!(p[3], 255);
                    if p[0] < 230 {
                        assert_eq!((x / 200, y / 120), (col, row));
                        assert!(p[2] > p[0]);
                        count += 1;
                    }
                }
                assert!(count > 30);
            }
        }
    }

    #[test]
    fn long_labels_fit_or_fail_before_painting() {
        let mut settings = defaults();
        settings.insert("text".into(), "印".repeat(48));
        for pos in ["居中", "三点分布", "五点分布", "交错分布", "平铺"] {
            settings.insert("position".into(), pos.into());
            for (w, h) in [(1080, 1920), (1920, 1080)] {
                let mut img = RgbaImage::new(w, h);
                apply(&mut img, &settings).unwrap();
                assert!(img.pixels().any(|p| p[3] != 0));
            }
        }
        settings.insert("position".into(), "五点分布".into());
        let mut tiny = RgbaImage::new(96, 64);
        assert!(apply(&mut tiny, &settings).is_err());
        assert!(tiny.pixels().all(|p| p[3] == 0));
    }

    #[test]
    fn invalid_text_and_impossible_sizes_fail_explicitly() {
        let mut img = RgbaImage::new(400, 200);
        for text in ["  ", "a\nb", &"长".repeat(49)] {
            let mut settings = defaults();
            settings.insert("text".into(), text.into());
            assert!(apply(&mut img, &settings).is_err());
        }
        assert!(apply(&mut RgbaImage::new(1, 1), &defaults()).is_err());
        let mut settings = defaults();
        settings.insert("position".into(), "居中".into());
        assert!(apply(&mut RgbaImage::new(48, 80), &settings).is_ok());
    }
}
