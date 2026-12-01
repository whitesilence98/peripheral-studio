//! Bounded named-pipe server. One client at a time (M1).
//!
//! The scan function is injected so tests never touch real hardware, and so the
//! blocking HID work always runs on a blocking thread, never on the async worker
//! and never on the GUI thread (plan §7).
use peripheral_core::*;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::windows::named_pipe::ServerOptions;

use crate::state::Store;
use crate::transport::Transport;

/// A read-only device scan. `adapters::scan` in production, a stub in tests.
pub type Scan = fn() -> Vec<Device>;

pub async fn serve(
    mut store: Store,
    pipe_name: &str,
    scan: Scan,
    transport: impl Transport,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut transport = transport;
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(pipe_name)?;

    loop {
        server.connect().await?;
        println!("client connected");
        // A fresh pipe instance is required before the next connect.
        let mut connected = server;
        server = ServerOptions::new()
            .reject_remote_clients(true)
            .create(pipe_name)?;

        match session(&mut connected, &mut store, &mut transport, scan).await {
            Ok(()) => println!("client disconnected"),
            Err(e) => println!("session ended: {e}"),
        }
        drop(connected);
    }
}

async fn session<T: Transport, P: AsyncRead + AsyncWrite + Unpin>(
    pipe: &mut P,
    store: &mut Store,
    transport: &mut T,
    scan: Scan,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Handshake: both sides declare the same protocol version.
    let (ClientMsg::Hello { protocol }, _) = read_msg::<ClientMsg>(pipe).await? else {
        return Err("expected Hello".into());
    };
    if protocol != PROTOCOL_VERSION {
        return Err(format!("protocol mismatch: {protocol} != {PROTOCOL_VERSION}").into());
    }
    write_msg(
        pipe,
        &ServerMsg::Hello {
            protocol: PROTOCOL_VERSION,
        },
    )
    .await?;
    // Fresh scan before the first snapshot, so opening the app shows what is
    // plugged in right now rather than what was present at runtime startup.
    let snapshot = refresh(store, scan).await?;
    write_msg(pipe, &ServerMsg::Reply(Reply::Snapshot(snapshot))).await?;

    loop {
        let (msg, _) = read_msg::<ClientMsg>(pipe).await?;
        let ClientMsg::Request(request) = msg else {
            return Err("duplicate Hello".into());
        };
        let reply = handle(store, transport, request, scan).await?;
        write_msg(pipe, &ServerMsg::Reply(reply)).await?;
    }
}

/// Re-scan and fold the result into the store. Returns the new snapshot.
async fn refresh(
    store: &mut Store,
    scan: Scan,
) -> Result<Snapshot, Box<dyn std::error::Error + Send + Sync>> {
    let fresh = tokio::task::spawn_blocking(scan).await?;
    store.apply_scan(fresh);
    Ok(store.snapshot())
}

/// Never panics: every rejection path becomes a typed `Reply::Rejected`.
async fn handle<T: Transport>(
    store: &mut Store,
    transport: &mut T,
    request: Request,
    scan: Scan,
) -> Result<Reply, Box<dyn std::error::Error + Send + Sync>> {
    Ok(match request {
        Request::Snapshot => Reply::Snapshot(refresh(store, scan).await?),
        Request::Set {
            request,
            device,
            field,
            value,
            expected_revision,
        } => {
            // Validate first so a rejected request cannot leave partial state.
            match store.resolve(device, field, value, expected_revision) {
                Err(reason) => Reply::Rejected { request, reason },
                Ok(value) => {
                    let hardware = store.hardware(device);
                    match hardware.map(|hw| transport.write_setting(hw, device, field, value)) {
                        // No adapter owns a write path for this hardware.
                        None => Reply::Rejected {
                            request,
                            reason: "device has no write path".into(),
                        },
                        Some(Err(reason)) => Reply::Rejected { request, reason },
                        Some(Ok(verified)) => {
                            // A write the device did not confirm is not applied.
                            // Reporting success here would put a number in the UI
                            // that the hardware never accepted (plan §7).
                            if verified != Some(value) {
                                return Ok(Reply::Rejected {
                                    request,
                                    reason: match verified {
                                        Some(other) => format!(
                                            "device read back {other}, not {value}"
                                        ),
                                        None => "device cannot confirm the write".into(),
                                    },
                                });
                            }
                            store.commit(device, field, value)?;
                            Reply::Applied {
                                request,
                                device,
                                field,
                                value,
                                verified,
                                revision: store.revision(),
                            }
                        }
                    }
                }
            }
        }
    })
}

async fn read_msg<T: for<'de> serde::Deserialize<'de>>(
    pipe: &mut (impl AsyncRead + Unpin),
) -> Result<(T, usize), Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = Vec::new();
    loop {
        if let Some(found) = decode::<T>(&buf)? {
            return Ok(found);
        }
        let mut chunk = [0u8; 4096];
        let n = pipe.read(&mut chunk).await?;
        if n == 0 {
            return Err("client closed".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn write_msg<T: serde::Serialize>(
    pipe: &mut (impl AsyncWrite + Unpin),
    msg: &T,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let bytes = encode(msg)?;
    pipe.write_all(&bytes).await?;
    pipe.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture;
    use crate::transport::FakeTransport;

    /// No hardware in unit tests.
    fn no_devices() -> Vec<Device> {
        Vec::new()
    }

    #[tokio::test]
    async fn set_dpi_then_snapshot_reflects_new_value() {
        let mut store = Store::new();
        store.apply_scan(vec![fixture(1, "Seed Mouse", 800)]);
        let mut t = FakeTransport::new();
        let rev = store.revision();
        let reply = handle(
            &mut store,
            &mut t,
            Request::Set {
                request: RequestId(1),
                device: DeviceId(1),
                field: SettingField::Dpi,
                value: 1600,
                expected_revision: rev,
            },
            no_devices,
        )
        .await
        .unwrap();
        assert!(
            matches!(
                reply,
                Reply::Applied {
                    verified: Some(1600),
                    ..
                }
            ),
            "{reply:?}"
        );
        let Reply::Snapshot(snap) = handle(&mut store, &mut t, Request::Snapshot, no_devices)
            .await
            .unwrap()
        else {
            panic!("expected snapshot")
        };
        assert_eq!(snap.devices[0].dpi.unwrap().current, 1600);
    }

    #[tokio::test]
    async fn transport_failure_yields_rejected_and_no_state_change() {
        use crate::transport::DeniedTransport;
        let mut store = Store::new();
        store.apply_scan(vec![fixture(1, "Seed Mouse", 800)]);
        let mut t = DeniedTransport;
        let before = store.snapshot();
        let reply = handle(
            &mut store,
            &mut t,
            Request::Set {
                request: RequestId(7),
                device: DeviceId(1),
                field: SettingField::Dpi,
                value: 1600,
                expected_revision: before.revision,
            },
            no_devices,
        )
        .await
        .unwrap();
        assert!(matches!(reply, Reply::Rejected { .. }), "{reply:?}");
        assert_eq!(store.snapshot(), before, "failed transport must not commit");
    }

    #[tokio::test]
    async fn snapshot_picks_up_a_device_that_appeared_later() {
        fn one() -> Vec<Device> {
            vec![fixture(5, "Plugged in later", 1200)]
        }
        let mut store = Store::new();
        let mut t = FakeTransport::new();
        let Reply::Snapshot(snap) = handle(&mut store, &mut t, Request::Snapshot, one)
            .await
            .unwrap()
        else {
            panic!("expected snapshot")
        };
        assert_eq!(snap.devices.len(), 1);
        assert_eq!(snap.devices[0].name, "Plugged in later");
    }

    #[tokio::test]
    async fn unsupported_device_write_is_rejected() {
        let mut store = Store::new();
        store.apply_scan(vec![Device {
            dpi: None,
            ..fixture(2, "No DPI", 0)
        }]);
        let mut t = FakeTransport::new();
        let rev = store.revision();
        let reply = handle(
            &mut store,
            &mut t,
            Request::Set {
                request: RequestId(2),
                device: DeviceId(2),
                field: SettingField::Dpi,
                value: 800,
                expected_revision: rev,
            },
            no_devices,
        )
        .await
        .unwrap();
        assert!(matches!(reply, Reply::Rejected { .. }));
        assert_eq!(
            store.revision(),
            rev,
            "a rejection must not bump the revision"
        );
    }
}
