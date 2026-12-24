//! Region-only sessions. Read commands on a separate thread while the UI is active.
use super::{HEADER_LIMIT, Result, io, json, send};
use serde::{Deserialize, de::DeserializeOwned};
use std::{collections::BTreeMap, io::Read};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    #[serde(rename = "type")]
    kind: String,
    bytes: usize,
    pub region: Region,
    #[serde(deserialize_with = "super::settings")]
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Stop,
    Cancel,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    #[serde(rename = "type")]
    kind: Command,
    bytes: usize,
}

pub enum Event<'a> {
    Ready,
    Recording,
    Paused,
    Resumed,
    Stopped,
    Heartbeat,
    Completed,
    Cancelled,
    Error(&'a str),
}

fn frame<T: DeserializeOwned>(mut input: impl Read, limit: usize) -> Result<T> {
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix).map_err(|_| "DISCONNECTED")?;
    let n = u32::from_le_bytes(prefix) as usize;
    if !(1..=limit).contains(&n) {
        return Err("INVALID_INPUT");
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data).map_err(|_| "DISCONNECTED")?;
    serde_json::from_slice(&data).map_err(|_| "INVALID_INPUT")
}

pub fn start(input: impl Read) -> Result<Start> {
    let request: Start = frame(input, HEADER_LIMIT)?;
    let r = &request.region;
    if request.kind != "start"
        || request.bytes != 0
        || r.width <= 0
        || r.height <= 0
        || r.x.checked_add(r.width).is_none()
        || r.y.checked_add(r.height).is_none()
        || serde_json::to_vec(&request.settings)
            .map_err(|_| "INVALID_CONFIG")?
            .len()
            > 32768
    {
        return Err("INVALID_INPUT");
    }
    Ok(request)
}

pub fn command(input: impl Read) -> Result<Command> {
    let control: Control = frame(input, 2048)?;
    if control.bytes != 0 {
        return Err("INVALID_INPUT");
    }
    Ok(control.kind)
}

pub fn emit(event: Event<'_>) -> Result<()> {
    use Event::*;
    let kind = match event {
        Ready => "ready",
        Recording => "recording",
        Paused => "paused",
        Resumed => "resumed",
        Stopped => "stopped",
        Heartbeat => "heartbeat",
        Completed => "completed",
        Cancelled => "cancelled",
        Error(message) => {
            if message.is_empty()
                || message.contains(char::is_control)
                || message.chars().count() > 160
            {
                return Err("INVALID_ERROR");
            }
            return send(
                io::stdout().lock(),
                (json!({"type":"error","message":message}), vec![]),
            );
        }
    };
    send(io::stdout().lock(), (json!({"type": kind}), vec![]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(data: &str) -> Vec<u8> {
        [&(data.len() as u32).to_le_bytes()[..], data.as_bytes()].concat()
    }

    #[test]
    fn reads_one_frame_without_waiting_for_eof() {
        let first = r#"{"type":"start","bytes":0,"settings":{"fmt":"gif"},"region":{"x":-1920,"y":-20,"width":640,"height":480}}"#;
        let data = [packet(first), packet(r#"{"type":"stop","bytes":0}"#)].concat();
        let mut input = data.as_slice();
        assert_eq!(start(&mut input).unwrap().region.x, -1920);
        assert_eq!(command(input), Ok(Command::Stop));
        assert_eq!(
            command(&*packet(r#"{"type":"cancel","bytes":0}"#)),
            Ok(Command::Cancel)
        );
        for bad in [
            first.replace("640", "0"),
            first.replace("-1920", "2147483647"),
            first.replace("gif\"", "gif\",\"fmt\":\"mp4\""),
            first.replace("\"bytes\":0", "\"bytes\":1"),
        ] {
            assert!(start(&*packet(&bad)).is_err());
        }
        assert!(command(&*packet(r#"{"type":"cancel","bytes":1}"#)).is_err());
        assert!(command(&u32::MAX.to_le_bytes()[..]).is_err());
    }
}
