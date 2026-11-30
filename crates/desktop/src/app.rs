//! Presentation state only. No hardware, no database (plan §5).
//! Every device control in this milestone is read-only, so there are no pending
//! requests and no optimistic edits to reconcile — the runtime is the only
//! writer, and it never writes.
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
                // No request is ever sent in this milestone (all controls are
                // read-only), so any reply is stale and can be ignored.
                Msg::Reply(_) => {}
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
            }
        }
    }
}
