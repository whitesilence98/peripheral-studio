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
    let mut chunk = [0u8; 8192];
    let mut asked = false;
    // A snapshot with system components is larger than one pipe read, so keep
    // reading until a whole frame decodes rather than assuming a chunk boundary.
    loop {
        let n = match file.read(&mut chunk) {
            Ok(0) => {
                println!("runtime closed the pipe");
                return;
            }
            Ok(n) => n,
            Err(e) => {
                println!("read failed: {e}");
                return;
            }
        };
        buf.extend_from_slice(&chunk[..n]);
        while let Some((msg, used)) = decode::<ServerMsg>(&buf).unwrap() {
            buf.drain(..used);
            match msg {
                ServerMsg::Hello { protocol } => println!("hello protocol {protocol}"),
                ServerMsg::Reply(Reply::Snapshot(s)) => {
                    println!("snapshot rev {} devices {}", s.revision, s.devices.len());
                    for d in &s.devices {
                        println!("   {} [{:?}] {} readings", d.name, d.kind, d.readings.len());
                    }
                    return;
                }
                other => println!("{other:?}"),
            }
        }
        if !asked {
            asked = true;
            file.write_all(&encode(&ClientMsg::Request(Request::Snapshot)).unwrap())
                .unwrap();
            file.flush().unwrap();
        }
    }
}
