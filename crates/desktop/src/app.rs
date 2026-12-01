//! Presentation state only. No hardware, no database (plan §5). The runtime is
//! the only writer; this side sends a typed request and believes only the reply.
use peripheral_core::*;

use crate::ipc::{Client, Msg};
use crate::shell::{Action, Shell, Status};

pub struct App {
    client: Client,
    devices: Vec<Device>,
    revision: Revision,
    status: Status,
    link: String,
    last_rescan: Option<std::time::Instant>,
    shell: Shell,
    next_request: u64,
}

impl App {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        peripheral_ui::fonts::install(&ctx);
        let shell = Shell::default();
        let mut style = (*ctx.style()).clone();
        shell.theme.apply_style(&mut style);
        ctx.set_style(style);
        ctx.set_visuals(shell.theme.visuals());

        Self {
            client: Client::connect(ctx),
            devices: Vec::new(),
            revision: 0,
            status: Status::Idle,
            link: "connecting…".into(),
            last_rescan: None,
            shell,
            next_request: 1,
        }
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.client.rx.try_recv() {
            match msg {
                Msg::Connected => self.link = "connected to runtime".into(),
                Msg::Down(reason) => {
                    self.link = reason;
                    self.status = Status::Error("runtime unavailable".into());
                }
                Msg::Snapshot(snapshot) => self.apply_snapshot(snapshot),
                Msg::Event(Event::DeviceChanged(device)) => self.upsert(device),
                Msg::Event(Event::DeviceRemoved(id)) => {
                    self.devices.retain(|d| d.id != id);
                    self.shell.prune(&self.devices);
                }
                Msg::Event(Event::Resync { .. }) => {
                    self.client.send(ClientMsg::Request(Request::Snapshot));
                }
                Msg::Reply(Reply::Applied { field, value, .. }) => {
                    self.status = Status::Ok(format!("{field} set to {value}"));
                    // The runtime bumped its revision; a snapshot is the only
                    // way to see the committed state, and it is cheap.
                    self.request_snapshot();
                }
                Msg::Reply(Reply::Rejected { reason, .. }) => {
                    self.status = Status::Error(reason);
                }
                Msg::Reply(Reply::Snapshot(_)) => {}
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.revision = snapshot.revision;
        self.devices = snapshot.devices;
        self.shell.prune(&self.devices);
    }

    fn upsert(&mut self, device: Device) {
        match self.devices.iter_mut().find(|d| d.id == device.id) {
            Some(slot) => *slot = device,
            None => self.devices.push(device),
        }
    }

    /// Ask the runtime to rescan. Cheap: enumeration only, no exclusive handles.
    fn request_snapshot(&mut self) {
        self.last_rescan = Some(std::time::Instant::now());
        self.client.send(ClientMsg::Request(Request::Snapshot));
    }

    /// Optimistic-concurrency token, so a reply that arrives after the device
    /// changed underneath is rejected by the runtime rather than applied blind.
    fn request_setting(&mut self, device: DeviceId, field: SettingField, value: u16) {
        let request = RequestId(self.next_request);
        self.next_request += 1;
        self.status = Status::Idle;
        self.client.send(ClientMsg::Request(Request::Set {
            request,
            device,
            field,
            value,
            expected_revision: self.revision,
        }));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages();

        let due = self
            .last_rescan
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if due && self.link == "connected to runtime" {
            self.request_snapshot();
        }
        // Wake up to run the next scan. Replies themselves are delivered by the
        // IPC reader thread, which requests its own repaint, so this only has to
        // match the rescan interval.
        if self.link == "connected to runtime" {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }

        let actions = self
            .shell
            .show(ctx, &self.devices, self.revision, &self.link, &self.status);

        for action in actions {
            match action {
                Action::Select(id) => self.shell.selected = Some(id),
                Action::Close => self.shell.selected = None,
                Action::Refresh => self.request_snapshot(),
                Action::Set(id, field, value) => self.request_setting(id, field, value),
            }
        }
    }
}
