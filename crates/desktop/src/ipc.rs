//! Minimal pipe client. Reader thread reads, writer thread writes, so neither locks
//! across blocking I/O (plan §7). Both own a cloned handle of the same duplex pipe.
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use peripheral_core::*;

pub enum Msg {
    Connected,
    Snapshot(Snapshot),
    Event(Event),
    Reply(Reply),
    Down(String),
}

enum Cmd {
    /// A fresh write handle for a newly established session.
    Attach(File),
    Send(ClientMsg),
}

pub struct Client {
    pub rx: Receiver<Msg>,
    tx: Sender<Cmd>,
}

impl Client {
    pub fn connect(ctx: eframe::egui::Context) -> Self {
        let (msg_tx, rx) = channel();
        let (cmd_tx, cmd_rx) = channel::<Cmd>();

        {
            let msg_tx = msg_tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || writer(cmd_rx, msg_tx, ctx));
        }
        let reader_tx = cmd_tx.clone();
        thread::spawn(move || reader(msg_tx, reader_tx, ctx));
        Self { rx, tx: cmd_tx }
    }

    pub fn send(&self, msg: ClientMsg) {
        let _ = self.tx.send(Cmd::Send(msg));
    }
}

/// Reconnects with bounded backoff: the runtime may start after the GUI.
fn reader(msg_tx: Sender<Msg>, cmd_tx: Sender<Cmd>, ctx: eframe::egui::Context) {
    let mut delay = Duration::from_millis(250);
    loop {
        if session(&msg_tx, &cmd_tx, &ctx).is_ok() {
            delay = Duration::from_millis(250);
        }
        ctx.request_repaint();
        thread::sleep(delay);
        delay = (delay * 2).min(Duration::from_secs(2));
    }
}

fn session(
    msg_tx: &Sender<Msg>,
    cmd_tx: &Sender<Cmd>,
    ctx: &eframe::egui::Context,
) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE_NAME)
        .map_err(|e| format!("runtime not reachable ({e})"))?;

    write_msg(
        &mut file,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
        },
    )?;
    let mut buf = Vec::new();
    let (hello, used) = read_into::<ServerMsg>(&mut file, &mut buf)?;
    buf.drain(..used);
    match hello {
        ServerMsg::Hello { protocol } if protocol == PROTOCOL_VERSION => {}
        ServerMsg::Hello { protocol } => {
            return Err(format!(
                "protocol mismatch: runtime {protocol}, client {PROTOCOL_VERSION}"
            ));
        }
        other => return Err(format!("unexpected handshake: {other:?}")),
    }

    let writer = file.try_clone().map_err(|e| e.to_string())?;
    cmd_tx
        .send(Cmd::Attach(writer))
        .map_err(|_| "writer gone".to_string())?;
    let _ = msg_tx.send(Msg::Connected);

    loop {
        let (msg, used) = read_into::<ServerMsg>(&mut file, &mut buf)?;
        buf.drain(..used);
        let delivered = match msg {
            ServerMsg::Reply(Reply::Snapshot(s)) => msg_tx.send(Msg::Snapshot(s)),
            ServerMsg::Reply(reply) => msg_tx.send(Msg::Reply(reply)),
            ServerMsg::Event(e) => msg_tx.send(Msg::Event(e)),
            ServerMsg::Hello { .. } => return Err("duplicate handshake".into()),
        };
        delivered.map_err(|_| "ui gone".to_string())?;
        // Wake the UI for every delivered message. Without this the frame that
        // requested the snapshot goes idle before the reply lands, so the grid
        // stays empty until the user happens to move the mouse.
        ctx.request_repaint();
    }
}

fn writer(rx: Receiver<Cmd>, msg_tx: Sender<Msg>, ctx: eframe::egui::Context) {
    let mut handle: Option<File> = None;
    for cmd in rx {
        match cmd {
            Cmd::Attach(file) => handle = Some(file),
            Cmd::Send(msg) => {
                let Some(file) = handle.as_mut() else {
                    let _ = msg_tx.send(Msg::Down("not connected to runtime yet".into()));
                    ctx.request_repaint();
                    continue;
                };
                if let Err(e) = write_msg(file, &msg) {
                    // Drop the handle so the next session's Attach replaces it.
                    handle = None;
                    let _ = msg_tx.send(Msg::Down(format!("write failed: {e}")));
                    ctx.request_repaint();
                }
            }
        }
    }
}

fn read_into<T: for<'de> serde::Deserialize<'de>>(
    file: &mut File,
    buf: &mut Vec<u8>,
) -> Result<(T, usize), String> {
    loop {
        if let Some(found) = decode::<T>(buf)? {
            return Ok(found);
        }
        let mut chunk = [0u8; 4096];
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("runtime closed the connection".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn write_msg<T: serde::Serialize>(file: &mut File, msg: &T) -> Result<(), String> {
    let bytes = encode(msg)?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())
}
