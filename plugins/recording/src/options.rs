use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub format: Format,
    pub light: bool,
    pub hevc: bool,
    pub fps: u32,
    pub gif_fps: u32,
    pub quality: usize,
    pub system: bool,
    pub mic: bool,
    pub cursor: bool,
    pub countdown: bool,
}

pub const RATES: &[u32] = &[15, 24, 30, 60];
pub const GIF_RATES: &[u32] = &[5, 8, 10, 12, 15, 20];
pub const QUALITY: &[&str] = &["标准", "高清", "超清"];

fn preference() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ST/Recording/format.txt"))
}

impl Options {
    pub fn from_settings(values: &BTreeMap<String, String>) -> Self {
        let get = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
        let rate = |key, rates: &[u32], default| {
            get(key)
                .parse()
                .ok()
                .filter(|n| rates.contains(n))
                .unwrap_or(default)
        };
        let format = match get("format") {
            "GIF" => Format::Gif,
            "上次选择"
                if preference()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .as_deref()
                    == Some("GIF") =>
            {
                Format::Gif
            }
            _ => Format::Mp4,
        };
        Self {
            format,
            light: get("st_appearance") != "dark",
            hevc: get("codec") == "H.265",
            fps: rate("fps", RATES, 30),
            gif_fps: rate("gif_fps", GIF_RATES, 12),
            quality: QUALITY
                .iter()
                .position(|s| *s == get("quality"))
                .unwrap_or(1),
            system: get("system") == "true",
            mic: get("mic") == "true",
            cursor: get("cursor") != "false",
            countdown: get("countdown") != "false",
        }
    }

    pub fn remember(self) {
        if let Some(path) = preference()
            && let Some(dir) = path.parent()
            && std::fs::create_dir_all(dir).is_ok()
        {
            let _ = std::fs::write(path, self.extension().to_ascii_uppercase());
        }
    }

    pub fn gif(self) -> bool {
        self.format == Format::Gif
    }
    pub fn extension(self) -> &'static str {
        if self.gif() { "gif" } else { "mp4" }
    }
    pub fn rate(self) -> u32 {
        if self.gif() { self.gif_fps } else { self.fps }
    }
    pub fn audio(self) -> bool {
        !self.gif() && (self.mic || self.system)
    }
    pub fn bitrate(self, width: u32, height: u32) -> u32 {
        let bits = width as u64 * height as u64 * self.fps as u64 * [7, 14, 24][self.quality] / 100;
        let bits = if self.hevc { bits * 7 / 10 } else { bits };
        bits.clamp(450_000, 80_000_000) as u32
    }
}
