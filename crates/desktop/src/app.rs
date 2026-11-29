//! Presentation state only. No hardware, no database (plan §5).
use std::collections::HashMap;

use peripheral_core::*;

use crate::ipc::{Client, Msg};

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Busy,
    Ok(String),
    Error(String),
}

pub struct App {
    client: Client,
    devices: Vec<Device>,
    revision: Revision,
    selected: Option<DeviceId>,
    /// Unsaved edits per device, so navigating away does not discard them (plan §14).
    edits: HashMap<DeviceId, u16>,
    status: Status,
    link: String,
    next_request: u64,
    /// In-flight request; only its id is needed to match the reply.
    pending: Option<RequestId>,
    /// Last time a snapshot request was sent, for the auto-refresh tick.
    last_rescan: Option<std::time::Instant>,
}

impl App {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        Self {
            client: Client::connect(ctx),
            devices: Vec::new(),
            revision: 0,
            selected: None,
            edits: HashMap::new(),
            status: Status::Idle,
            link: "connecting…".into(),
            next_request: 1,
            pending: None,
            last_rescan: None,
        }
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.client.rx.try_recv() {
            match msg {
                Msg::Connected => self.link = "connected to runtime".into(),
                Msg::Down(reason) => {
                    self.link = reason;
                    self.pending = None;
                }
                Msg::Snapshot(snapshot) => self.apply_snapshot(snapshot),
                Msg::Event(Event::DeviceChanged(device)) => self.upsert(device),
                Msg::Event(Event::DeviceRemoved(id)) => {
                    self.devices.retain(|d| d.id != id);
                    if self.selected == Some(id) {
                        self.selected = self.devices.first().map(|d| d.id);
                    }
                }
                Msg::Event(Event::Resync { .. }) => {
                    self.client.send(ClientMsg::Request(Request::Snapshot));
                }
                Msg::Reply(Reply::Applied {
                    request,
                    device,
                    dpi,
                    verified,
                    revision,
                }) => {
                    let mine = self.pending == Some(request);
                    if mine {
                        self.pending = None;
                        self.revision = revision;
                        if let Some(d) = self.devices.iter_mut().find(|d| d.id == device)
                            && let Some(mut cap) = d.dpi
                        {
                            cap.current = dpi;
                            d.dpi = Some(cap);
                        }
                        self.status = match verified {
                            Some(v) if v == dpi => {
                                Status::Ok(format!("applied {v} DPI (read back)"))
                            }
                            // Never present an unverified write as verified (plan §7).
                            _ => Status::Ok(format!("wrote {dpi} DPI (unverified — no readback)")),
                        };
                    }
                }
                Msg::Reply(Reply::Rejected { request, reason }) => {
                    if self.pending == Some(request) {
                        self.pending = None;
                        self.status = Status::Error(reason);
                    }
                }
                // Snapshot arrives via its own variant; other replies are not expected yet.
                Msg::Reply(_) => {}
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.revision = snapshot.revision;
        self.devices = snapshot.devices;
        if !self.devices.iter().any(|d| Some(d.id) == self.selected) {
            self.selected = self.devices.first().map(|d| d.id);
        }
        self.edits
            .retain(|id, _| self.devices.iter().any(|d| d.id == *id));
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

    fn request_dpi(&mut self, device: DeviceId, dpi: u16) {
        let request = RequestId(self.next_request);
        self.next_request += 1;
        self.pending = Some(request);
        self.status = Status::Busy;
        self.client.send(ClientMsg::Request(Request::SetDpi {
            request,
            device,
            dpi,
            expected_revision: self.revision,
        }));
    }
}

fn source_note(source: Source) -> &'static str {
    match source {
        Source::HidReadOnly => "detected — no adapter, read-only",
        Source::AdapterReadOnly => "adapter read-only — no writes",
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages();
        use eframe::egui;

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.link);
                ui.separator();
                match &self.status {
                    Status::Idle => ui.label("idle"),
                    Status::Busy => ui.label("working…"),
                    Status::Ok(text) => ui.colored_label(egui::Color32::from_rgb(0, 140, 60), text),
                    Status::Error(text) => {
                        ui.colored_label(egui::Color32::from_rgb(170, 30, 30), text)
                    }
                };
            });
        });

        // Auto-rescan every 2 s so a newly plugged device appears without a restart.
        let due = self
            .last_rescan
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if due && self.link == "connected to runtime" {
            self.request_snapshot();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        egui::SidePanel::left("devices").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Devices");
                if ui.button("Refresh").clicked() {
                    self.request_snapshot();
                }
            });
            ui.label(format!("revision {}", self.revision));
            if self.devices.is_empty() {
                ui.label("no devices found — plug one in, then Refresh");
            }
            for device in &self.devices {
                let selected = self.selected == Some(device.id);
                let label = format!("{}  [{}]", device.name, device.connection);
                if ui.selectable_label(selected, label).clicked() {
                    self.selected = Some(device.id);
                }
                ui.small(source_note(device.source));
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(id) = self.selected else {
                ui.label("select a device");
                return;
            };
            let Some(device) = self.devices.iter().find(|d| d.id == id) else {
                ui.label("device disappeared");
                return;
            };
            ui.heading(&device.name);
            ui.label(format!("kind: {:?}", device.kind));
            ui.label(format!("connection: {}", device.connection));
            ui.label(source_note(device.source));

            if !device.readings.is_empty() {
                ui.separator();
                ui.label("reported by device (read-only):");
                egui::Grid::new("readings")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for reading in &device.readings {
                            ui.label(&reading.label);
                            ui.label(&reading.value);
                            ui.end_row();
                        }
                    });
            }

            let Some(cap) = device.dpi else {
                // Capability-driven: no invented controls (plan §3).
                ui.separator();
                ui.label("no supported settings for this device");
                return;
            };

            ui.separator();
            let mut value = *self.edits.get(&id).unwrap_or(&cap.current);
            let changed = ui
                .add(
                    egui::Slider::new(&mut value, cap.min..=cap.max)
                        .step_by(cap.step as f64)
                        .text("DPI"),
                )
                .changed();
            if changed {
                self.edits.insert(id, value);
            }

            let dirty = self.edits.get(&id).is_some_and(|v| *v != cap.current);
            ui.horizontal(|ui| {
                let busy = self.pending.is_some();
                if ui
                    .add_enabled(dirty && !busy, egui::Button::new("Apply DPI"))
                    .clicked()
                {
                    self.request_dpi(id, value);
                }
                if ui
                    .add_enabled(dirty && !busy, egui::Button::new("Revert"))
                    .clicked()
                {
                    self.edits.remove(&id);
                }
                if dirty {
                    ui.label(format!("unsaved: {value} (device reports {})", cap.current));
                }
            });
            ui.label(format!("range {}–{} step {}", cap.min, cap.max, cap.step));
        });
    }
}
