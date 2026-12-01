//! End-to-end IPC check over a real Windows named pipe. No hardware, no GUI.
#![cfg(windows)]

use std::time::Duration;

use peripheral_core::*;
use peripheral_runtime::{ipc, state::Store, transport::FakeTransport};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ClientOptions;

fn unique_pipe(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!(r"\\.\pipe\peripheral-studio-test-{tag}-{nanos}")
}

/// Stand-in for real hardware: one device, no writes possible.
fn stub_scan() -> Vec<Device> {
    vec![Device {
        id: DeviceId(4242),
        name: "Stub Device".into(),
        kind: DeviceKind::Mouse,
        connection: Connection::Ready,
        source: Source::HidReadOnly,
        dpi: Some(DpiCapability {
            min: 400,
            max: 3200,
            step: 100,
            current: 800,
        }),
        writable: true,
        readings: Vec::new(),
        hardware: Some(HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        }),
    }]
}

async fn read_msg<T: for<'de> serde::Deserialize<'de>>(
    pipe: &mut (impl AsyncReadExt + Unpin),
) -> T {
    let mut buf = Vec::new();
    loop {
        if let Some((v, _)) = decode::<T>(&buf).expect("decode") {
            return v;
        }
        let mut chunk = [0u8; 4096];
        let n = pipe.read(&mut chunk).await.expect("read");
        assert_ne!(n, 0, "runtime closed unexpectedly");
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn write_msg<T: serde::Serialize>(pipe: &mut (impl AsyncWriteExt + Unpin), msg: &T) {
    pipe.write_all(&encode(msg).unwrap()).await.unwrap();
    pipe.flush().await.unwrap();
}

/// Connect with bounded retry while the server task creates its pipe instance.
async fn connect(pipe_name: &str) -> tokio::net::windows::named_pipe::NamedPipeClient {
    for _ in 0..100 {
        match ClientOptions::new().open(pipe_name) {
            Ok(c) => return c,
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    panic!("runtime never accepted a connection on {pipe_name}");
}

async fn handshake(pipe: &mut tokio::net::windows::named_pipe::NamedPipeClient) -> Snapshot {
    write_msg(
        pipe,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
        },
    )
    .await;
    let ServerMsg::Hello { protocol } = read_msg::<ServerMsg>(pipe).await else {
        panic!("expected hello")
    };
    assert_eq!(protocol, PROTOCOL_VERSION);
    let ServerMsg::Reply(Reply::Snapshot(snapshot)) = read_msg::<ServerMsg>(pipe).await else {
        panic!("expected initial snapshot")
    };
    snapshot
}

#[tokio::test]
async fn full_session_over_named_pipe() {
    let pipe_name = unique_pipe("e2e");
    let server = tokio::spawn({
        let pipe_name = pipe_name.clone();
        async move { ipc::serve(Store::new(), &pipe_name, stub_scan, FakeTransport::new()).await }
    });

    let mut pipe = connect(&pipe_name).await;
    let snapshot = handshake(&mut pipe).await;

    assert_eq!(snapshot.devices.len(), 1);
    assert_eq!(snapshot.devices[0].name, "Stub Device");
    let device = snapshot.devices[0].id;

    let rev = snapshot.revision;
    write_msg(
        &mut pipe,
        &ClientMsg::Request(Request::Set {
            request: RequestId(1),
            device,
            field: SettingField::Dpi,
            value: 1600,
            expected_revision: rev,
        }),
    )
    .await;

    let ServerMsg::Reply(Reply::Applied {
        field,
        value,
        verified,
        revision,
        ..
    }) = read_msg::<ServerMsg>(&mut pipe).await
    else {
        panic!("expected applied reply")
    };
    assert_eq!(field, SettingField::Dpi);
    assert_eq!(value, 1600);
    assert_eq!(verified, Some(1600));
    assert!(revision > rev);

    // A stale revision must be rejected, not silently applied.
    write_msg(
        &mut pipe,
        &ClientMsg::Request(Request::Set {
            request: RequestId(2),
            device,
            field: SettingField::Dpi,
            value: 3200,
            expected_revision: rev,
        }),
    )
    .await;
    let ServerMsg::Reply(Reply::Rejected { request, reason }) =
        read_msg::<ServerMsg>(&mut pipe).await
    else {
        panic!("expected rejection")
    };
    assert_eq!(request, RequestId(2));
    assert!(reason.starts_with("conflict"), "{reason}");

    // An explicit snapshot request rescans; the local value must survive.
    write_msg(&mut pipe, &ClientMsg::Request(Request::Snapshot)).await;
    let ServerMsg::Reply(Reply::Snapshot(after)) = read_msg::<ServerMsg>(&mut pipe).await else {
        panic!("expected snapshot")
    };
    assert_eq!(after.devices[0].dpi.unwrap().current, 1600);

    server.abort();
}

#[tokio::test]
async fn wrong_protocol_version_is_refused() {
    let pipe_name = unique_pipe("proto");
    let server = tokio::spawn({
        let pipe_name = pipe_name.clone();
        async move { ipc::serve(Store::new(), &pipe_name, stub_scan, FakeTransport::new()).await }
    });

    let mut pipe = connect(&pipe_name).await;
    write_msg(
        &mut pipe,
        &ClientMsg::Hello {
            protocol: PROTOCOL_VERSION + 99,
        },
    )
    .await;

    // The runtime must not hand out a snapshot to an incompatible client.
    let read = tokio::time::timeout(Duration::from_secs(2), async {
        let mut chunk = [0u8; 64];
        pipe.read(&mut chunk).await.unwrap()
    })
    .await
    .expect("timeout waiting for close");
    assert_eq!(
        read, 0,
        "expected the server to close without a handshake reply"
    );

    server.abort();
}
