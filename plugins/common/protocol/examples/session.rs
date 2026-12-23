//! Protocol smoke test only. No screen access, file writes or network.
use st_plugin_protocol::interactive::{Command, Event, command, emit, start};
use std::{io, sync::mpsc, time::Duration};

fn main() -> Result<(), &'static str> {
    if std::env::args_os().skip(1).ne(["--st-v3"]) {
        return Err("INVALID_ARGS");
    }
    let request = start(io::stdin().lock())?;
    eprintln!("模拟会话，未采集屏幕 {:?}", request.region);
    emit(Event::Ready)?;
    emit(Event::Recording)?;
    emit(Event::Paused)?;
    emit(Event::Resumed)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(command(io::stdin().lock()));
    });
    for _ in 0..25 {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Ok(Command::Cancel)) => return emit(Event::Cancelled),
            Ok(Ok(Command::Stop)) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => emit(Event::Heartbeat)?,
            _ => return Err("DISCONNECTED"),
        }
    }
    emit(Event::Stopped)?;
    emit(Event::Completed)
}
