//! A one-bit picture, not a font recipe. Store repeated stamps once.
//! All dimensions and placement coordinates are pixels in the original canvas.
use super::{Layer, Values};
use image::{GrayImage, Luma, imageops};
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

pub const MAGIC: &[u8; 3] = b"SM2";
pub const PREFIX: usize = 7;
const LIMIT: usize = 6 * 1024 * 1024;
type Size = (u32, u32);

pub fn packet(size: Size, values: &Values, capacity: usize) -> Result<Vec<u8>, &'static str> {
    let Layer { stamp, positions } = super::layer(size, values)?;
    let (sw, sh) = stamp.dimensions();
    let alpha = GrayImage::from_fn(sw, sh, |x, y| Luma([stamp.get_pixel(x, y)[3]]));
    let mut dims = (sw, sh);
    loop {
        let mut buf = Vec::new();
        for (x, y) in [size, (sw, sh), dims]
            .into_iter()
            .chain(positions.iter().copied())
        {
            buf.extend_from_slice(&(x as u16).to_le_bytes());
            buf.extend_from_slice(&(y as u16).to_le_bytes());
        }
        let scaled;
        let mask = if dims == (sw, sh) {
            &alpha
        } else {
            scaled = imageops::resize(&alpha, dims.0, dims.1, imageops::FilterType::Triangle);
            &scaled
        };
        let threshold = if dims == (sw, sh) { 112 } else { 88 };
        let start = buf.len();
        for chunk in mask
            .as_raw()
            .chunks_exact(dims.0 as usize)
            .flat_map(|row| row.chunks(8))
        {
            let mut bits = 0;
            for (i, &a) in chunk.iter().enumerate() {
                bits |= u8::from(a >= threshold) << i;
            }
            buf.push(bits);
        }
        if buf.len() > LIMIT || buf[start..].iter().all(|&b| b == 0) {
            return Err("水印图案过小或过密，请调整字号和排版");
        }
        let compressed = compress_to_vec(&buf, 5);
        if PREFIX + compressed.len() + 4 <= capacity {
            let mut data = MAGIC.to_vec();
            data.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            data.extend_from_slice(&compressed);
            data.extend_from_slice(&crc32fast::hash(&data).to_le_bytes());
            return Ok(data);
        }
        // Trade resolution for capacity only when the full bitmap cannot fit.
        let next = (dims.0 * 4 / 5, dims.1 * 4 / 5);
        if next.0.min(next.1) < 10 || next.0 * 8 < sw || next.1 * 8 < sh {
            return Err("图片容量不足，请缩短水印文字或扩大选区");
        }
        dims = next;
    }
}

pub fn unpack(compressed: &[u8]) -> Option<GrayImage> {
    let data = decompress_to_vec_with_limit(compressed, LIMIT).ok()?;
    let (header, body) = data.split_at_checked(12)?;
    let pair = |b: &[u8]| {
        (
            u32::from(u16::from_le_bytes([b[0], b[1]])),
            u32::from(u16::from_le_bytes([b[2], b[3]])),
        )
    };
    let (w, h) = pair(header);
    let (sw, sh) = pair(&header[4..]);
    let (mw, mh) = pair(&header[8..]);
    if w > 16384
        || h > 16384
        || w * h > 64 * 1024 * 1024
        || sw > w
        || sh > h
        || sw > 3072
        || sh > 3072
        || mw == 0
        || mh == 0
        || mw > sw
        || mh > sh
    {
        return None;
    }
    let stride = mw.div_ceil(8);
    let bytes = (stride * mh) as usize;
    let (coords, pixels) = body.split_at_checked(body.len().checked_sub(bytes)?)?;
    if coords.is_empty()
        || !coords.len().is_multiple_of(4)
        || (coords.len() / 4) as u64 * u64::from(sw * sh) > u64::from(w * h)
    {
        return None;
    }
    // Reconstruct the stamp once, including for tiled layouts. Smooth the
    // edges of a reduced mask before placing it at the original display size.
    let mask = GrayImage::from_fn(mw, mh, |x, y| {
        let byte = pixels[(y * stride + x / 8) as usize];
        Luma([if byte & (1 << (x % 8)) != 0 { 0 } else { 255 }])
    });
    let stamp = if (mw, mh) == (sw, sh) {
        mask
    } else {
        let mut scaled = imageops::resize(&mask, sw, sh, imageops::FilterType::Triangle);
        for v in scaled.as_mut() {
            *v = ((i32::from(*v) - 128) * 3 + 128).clamp(0, 255) as u8;
        }
        scaled
    };
    let mut out = GrayImage::from_pixel(w, h, Luma([255]));
    for pos in coords.as_chunks::<4>().0 {
        let (x, y) = pair(pos);
        if x + sw > w || y + sh > h {
            return None;
        }
        imageops::replace(&mut out, &stamp, x.into(), y.into());
    }
    Some(out)
}
