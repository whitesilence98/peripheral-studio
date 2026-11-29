//! Read-only: connect to the running runtime and print the snapshot it serves.
//! Answers "is the pipe returning devices, or is the GUI at fault".
//!
//! `cargo run -q -p peripheral-runtime --example pipe_peek`
use std::fs::OpenOptions;
use std::io::{Read, Write};

use peripheral_core::*;

fn main() {
    let mut file = match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
        Ok(f) => f,
        Err(e) => {
            println!("no pipe: {e}");
            return;
        }
    };
    let hello = encode(&ClientMsg::Hello {
        protocol: PROTOCOL_VERSION,
    })
    .unwrap();
    file.write_all(&hello).unwrap();
    file.flush().unwrap();

    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    for round in 0..2 {
        let n = file.read(&mut chunk).unwrap();
        buf.extend_from_slice(&chunk[..n]);
        match decode::<ServerMsg>(&buf).unwrap() {
            Some((msg, used)) => {
                buf.drain(..used);
                match msg {
                    ServerMsg::Hello { protocol } => println!("hello protocol {protocol}"),
                    ServerMsg::Reply(Reply::Snapshot(s)) => {
                        println!("snapshot rev {} devices {}", s.revision, s.devices.len());
                        for d in &s.devices {
                            println!("   {} [{:?}] {} readings", d.name, d.kind, d.readings.len());
                        }
                        if round == 0 {
                            file.write_all(&encode(&ClientMsg::Request(Request::Snapshot)).unwrap())
                                .unwrap();
                            file.flush().unwrap();
                        }
                    }
                    other => println!("{other:?}"),
                }
            }
            None => println!("partial frame: {} bytes", buf.len()),
        }
    }
}
