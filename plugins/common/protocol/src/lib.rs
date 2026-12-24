//! API v3 codecs. No installation or trust decisions here.
pub mod interactive;
use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    process::ExitCode,
};

const HEADER_LIMIT: usize = 64 * 1024;
const BODY_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(rename = "type")]
    pub kind: String,
    pub bytes: usize,
    #[serde(deserialize_with = "settings")]
    pub settings: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "present_string")]
    pub value: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    pub mime: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    pub field: Option<String>,
}

pub type Reply = (Value, Vec<u8>);
pub type Result<T> = std::result::Result<T, &'static str>;

// Optional fields may be omitted but cannot be JSON null.
fn present_string<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

fn settings<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, String>, D::Error> {
    struct Fields;
    impl<'de> de::Visitor<'de> for Fields {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("unique setting keys with string values")
        }
        fn visit_map<A: de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut fields = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, String>()? {
                if fields.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate setting"));
                }
            }
            Ok(fields)
        }
    }
    d.deserialize_map(Fields)
}

fn read_request(mut input: impl Read, expected: &[&str]) -> Result<(Request, Vec<u8>)> {
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix).map_err(|_| "INVALID_INPUT")?;
    let len = u32::from_le_bytes(prefix) as usize;
    if len == 0 || len > HEADER_LIMIT {
        return Err("INVALID_INPUT");
    }
    let mut json = vec![0; len];
    input.read_exact(&mut json).map_err(|_| "INVALID_INPUT")?;
    let request: Request = serde_json::from_slice(&json).map_err(|_| "INVALID_INPUT")?;
    if request.bytes > BODY_LIMIT {
        return Err("TOO_LARGE");
    }
    if !expected.contains(&request.kind.as_str())
        || (request.kind == "options") != request.field.is_some()
    {
        return Err("INVALID_INPUT");
    }
    match request.kind.as_str() {
        "test" | "options"
            if request.bytes == 0 && request.mime.is_none() && request.value.is_none() => {}
        "text" | "input" | "detect"
            if request.bytes == 0
                && request.mime.is_none()
                && request.value.as_ref().is_some_and(|s| !s.contains('\0')) => {}
        "layer" | "bgra"
            if request.value.is_some()
                && request.mime.is_none()
                && (request.kind == "layer") == (request.bytes == 0) => {}
        "image" | "layout"
            if request.bytes > 0
                && request.value.is_none()
                && request.mime.as_deref() == Some("image/png") => {}
        _ => return Err("INVALID_INPUT"),
    }
    if serde_json::to_vec(&request.settings)
        .map_err(|_| "INVALID_CONFIG")?
        .len()
        > 32768
    {
        return Err("INVALID_CONFIG");
    }
    let mut body = vec![0; request.bytes];
    input.read_exact(&mut body).map_err(|_| "INVALID_INPUT")?;
    if !matches!(input.read(&mut [0]), Ok(0)) {
        return Err("INVALID_INPUT");
    }
    Ok((request, body))
}

fn send(mut out: impl Write, (mut header, body): Reply) -> Result<()> {
    header["bytes"] = json!(body.len());
    let json = serde_json::to_vec(&header).map_err(|_| "INTERNAL")?;
    if json.len() > HEADER_LIMIT || body.len() > BODY_LIMIT {
        return Err("TOO_LARGE");
    }
    out.write_all(&(json.len() as u32).to_le_bytes())
        .and_then(|_| out.write_all(&json))
        .and_then(|_| {
            body.chunks(64 * 1024)
                .try_for_each(|chunk| out.write_all(chunk))
        })
        .and_then(|_| out.flush())
        .map_err(|_| "IO_ERROR")
}

pub fn progress(percent: u8) -> Result<()> {
    if percent > 100 {
        return Err("INTERNAL");
    }
    send(
        io::stdout().lock(),
        (json!({"type":"progress","percent":percent}), vec![]),
    )
}

pub fn run(expected: &str, process: impl FnOnce(Request, Vec<u8>) -> Result<Reply>) -> ExitCode {
    dispatch(&[expected], |req, body| process(req, body).map_err(failure))
}

fn failure(code: &'static str) -> (&'static str, String) {
    let message = match code {
        "INVALID_CONFIG" => "请检查插件设置",
        "TOO_LARGE" => "数据过大，请缩小选区或减少文字",
        "INVALID_INPUT" => "输入格式无效",
        _ => "处理失败",
    };
    (code, message.into())
}

pub fn recognition(value: Value, layout: bool) -> Result<Reply> {
    if layout {
        let body = serde_json::to_vec(&value).map_err(|_| "INTERNAL")?;
        if body.len() > 2 * 1024 * 1024 {
            return Err("TOO_LARGE");
        }
        Ok((json!({"type":"layout"}), body))
    } else {
        Ok((json!({"type":"text","value":value}), vec![]))
    }
}

/// Opt-in local worker. Bound each transaction separately so one-shot requests
/// retain their exact EOF and trailing-byte checks. No progress frames here.
pub fn dispatch_reusable(
    expected: &[&str],
    process: impl Fn(Request, Vec<u8>) -> std::result::Result<Reply, (&'static str, String)>,
) -> ExitCode {
    if std::env::args_os()
        .skip(1)
        .ne([std::ffi::OsString::from("--st-stream-v3")])
    {
        return dispatch(expected, process);
    }
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            return ExitCode::SUCCESS;
        }
        let n = u32::from_le_bytes(len) as usize;
        if !(5..=4 + HEADER_LIMIT + BODY_LIMIT).contains(&n) {
            return ExitCode::FAILURE;
        }
        let mut frame = (&mut input).take(n as u64);
        let Ok((req, body)) = read_request(&mut frame, expected) else {
            return ExitCode::FAILURE;
        };
        if frame.limit() != 0 {
            return ExitCode::FAILURE;
        }
        let reply = process(req, body).unwrap_or_else(|(code, message)| {
            (
                json!({"type":"error","code":code,"message":message,"retryable":false}),
                vec![],
            )
        });
        if send(&mut out, reply).is_err() {
            return ExitCode::FAILURE;
        }
    }
}

pub fn dispatch(
    expected: &[&str],
    process: impl FnOnce(Request, Vec<u8>) -> std::result::Result<Reply, (&'static str, String)>,
) -> ExitCode {
    if std::env::args_os()
        .skip(1)
        .ne([std::ffi::OsString::from("--st-v3")])
    {
        return ExitCode::FAILURE;
    }
    let result = read_request(io::stdin().lock(), expected)
        .map_err(failure)
        .and_then(|(request, body)| process(request, body))
        .and_then(|reply| send(io::stdout().lock(), reply).map_err(failure));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            if code != "IO_ERROR" {
                let _ = send(
                    io::stdout().lock(),
                    (
                        json!({
                            "type":"error","code":code,"message":message,"retryable":false
                        }),
                        vec![],
                    ),
                );
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_limit_counts_json_escapes() {
        assert_eq!(
            send(
                Vec::new(),
                (json!({"type":"text","value":"\n".repeat(33000)}), vec![])
            ),
            Err("TOO_LARGE")
        );
    }
}
