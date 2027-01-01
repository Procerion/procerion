//! Explicit read-only commissioning tool; not a project mapping or runtime I/O loop.
use crate::i18n;
use eframe::egui;
use procerion_modbus::{Function, Request, Values};
use std::{
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
struct Snapshot {
    endpoint: SocketAddr,
    request: Request,
    values: Values,
    labels: Vec<String>,
    selected_bit: Option<u8>,
    at: Instant,
    timestamp: u64,
}
impl Clone for Snapshot {
    fn clone(&self) -> Self {
        Self {
            endpoint: self.endpoint,
            request: self.request,
            values: match &self.values {
                Values::Bits(values) => Values::Bits(values.clone()),
                Values::Registers(values) => Values::Registers(values.clone()),
            },
            labels: self.labels.clone(),
            selected_bit: self.selected_bit,
            at: self.at,
            timestamp: self.timestamp,
        }
    }
}
struct Pending {
    endpoint: SocketAddr,
    request: Request,
    receiver: mpsc::Receiver<Result<Values, String>>,
    labels: Vec<String>,
    selected_bit: Option<u8>,
}
pub struct Inspector {
    endpoint: String,
    unit: u8,
    function: u8,
    address: u16,
    count: u16,
    pending: Option<Pending>,
    snapshot: Option<Snapshot>,
    previous: Option<Snapshot>,
    labels: Vec<String>,
    selected_bit: Option<u8>,
    error: String,
    export_message: String,
    channel_mode: bool,
    batch: Option<crate::channel_batch::Batch>,
    channel_history: Vec<(Snapshot, Option<Snapshot>)>,
}
impl Default for Inspector {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            unit: 1,
            function: 3,
            address: 0,
            count: 1,
            pending: None,
            snapshot: None,
            previous: None,
            labels: Vec::new(),
            selected_bit: None,
            error: String::new(),
            export_message: String::new(),
            channel_mode: false,
            batch: None,
            channel_history: Vec::new(),
        }
    }
}
pub struct ChannelStatus {
    pub text: String,
    pub tooltip: String,
    pub pending: bool,
    pub failed: bool,
    pub changed: bool,
}
impl Inspector {
    /// Bind an inline result to the exact channel definition and sampled source.
    pub fn channel_status(
        &self,
        endpoint: &str,
        unit: u8,
        slot: u16,
        channel: &crate::io_mapping::Channel,
    ) -> Option<ChannelStatus> {
        let (endpoint, request, label) = channel_request(endpoint, unit, slot, channel).ok()?;
        let matches =
            |address: SocketAddr, candidate: &Request, labels: &[String], bit: Option<u8>| {
                endpoint == address
                    && request.unit == candidate.unit
                    && request.function == candidate.function
                    && request.address == candidate.address
                    && candidate.count == 1
                    && labels == [label.as_str()]
                    && bit == channel.bit
            };
        let pending = self.pending.as_ref().is_some_and(|pending| {
            matches(
                pending.endpoint,
                &pending.request,
                &pending.labels,
                pending.selected_bit,
            )
        });
        let failed = !self.error.is_empty()
            && self.endpoint.parse::<SocketAddr>().ok() == Some(endpoint)
            && self.unit == unit
            && self.function == channel.function
            && self.address == channel.address
            && self.count == 1
            && self.labels == [label.as_str()]
            && self.selected_bit == channel.bit;
        let cached = self.channel_history.iter().rev().find(|(sample, _)| {
            matches(
                sample.endpoint,
                &sample.request,
                &sample.labels,
                sample.selected_bit,
            )
        });
        let sample = self.snapshot.as_ref().filter(|sample| {
            matches(
                sample.endpoint,
                &sample.request,
                &sample.labels,
                sample.selected_bit,
            )
        });
        let (sample, previous) = if sample.is_some() {
            (sample, self.previous.as_ref())
        } else {
            (
                cached.map(|(sample, _)| sample),
                cached.and_then(|(_, previous)| previous.as_ref()),
            )
        };
        if sample.is_none() && !pending && !failed {
            return None;
        }
        let mut changed = false;
        let mut text = if let Some(sample) = sample {
            let value = channel_value(sample, channel.datatype)?;
            let previous = previous
                .filter(|old| old.comparable(sample))
                .and_then(|old| channel_value(old, channel.datatype));
            changed = previous.as_ref().is_some_and(|old| *old != value);
            format!(
                "{} - historical {:.1} s",
                value,
                sample.at.elapsed().as_secs_f32()
            )
        } else {
            String::new()
        };
        if pending {
            if !text.is_empty() {
                text.push_str(" - ");
            }
            text.push_str("Reading...");
        }
        if failed {
            if !text.is_empty() {
                text.push_str(" - ");
            }
            text.push_str("Read failed");
        }
        let mut tooltip = format!("{} - Unit {} - FC{:02} - address {}\n{}\nHistorical single read; not live monitoring or an address confirmation.",endpoint,unit,channel.function,channel.address,label);
        if let Some(sample) = sample {
            tooltip.push_str(&format!("\nSample Unix time: {}", sample.timestamp));
            if let Some(old) = previous.filter(|old| old.comparable(sample)) {
                if let Some(value) = channel_value(old, channel.datatype) {
                    tooltip.push_str(&format!("\nPrevious: {} - Unix {}", value, old.timestamp));
                }
            }
        }
        if failed {
            tooltip.push_str(&format!("\nLatest read error: {}", self.error));
        }
        Some(ChannelStatus {
            text,
            tooltip,
            pending,
            failed,
            changed,
        })
    }

    fn remember_channel(&mut self, snapshot: Snapshot) {
        let prior = self
            .channel_history
            .iter()
            .position(|(old, _)| old.comparable(&snapshot))
            .map(|index| self.channel_history.remove(index).0);
        self.previous =
            prior.or_else(|| self.snapshot.take().filter(|old| old.comparable(&snapshot)));
        if self.channel_history.len() >= 128 {
            self.channel_history.remove(0);
        }
        self.channel_history
            .push((snapshot.clone(), self.previous.clone()));
        self.snapshot = Some(snapshot);
    }
    pub fn retain_channel_samples(
        &mut self,
        endpoint: &str,
        unit: u8,
        slot: u16,
        channels: &[crate::io_mapping::Channel],
    ) {
        let sources: Vec<_> = channels
            .iter()
            .filter_map(|channel| {
                channel_request(endpoint, unit, slot, channel)
                    .ok()
                    .map(|(address, request, label)| (address, request, label, channel.bit))
            })
            .collect();
        let valid = |sample: &Snapshot| {
            sources.iter().any(|(address, request, label, bit)| {
                sample.endpoint == *address
                    && sample.request.unit == request.unit
                    && sample.request.function == request.function
                    && sample.request.address == request.address
                    && sample.request.count == 1
                    && sample.labels == [label.as_str()]
                    && sample.selected_bit == *bit
            })
        };
        if let Some(batch) = self.batch.as_mut().filter(|batch| batch.active) {
            if !batch.matches(endpoint, unit, slot, channels) {
                batch.cancel("Configuration changed; round stopped");
            }
        }
        self.channel_history.retain(|(sample, _)| valid(sample));
        if self.channel_mode && self.snapshot.as_ref().is_some_and(|sample| !valid(sample)) {
            self.snapshot = None;
            self.previous = None;
        }
    }

    pub fn read_channel_address(
        &mut self,
        endpoint: &str,
        unit: u8,
        slot: u16,
        channel: &crate::io_mapping::Channel,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("A read is already in progress".into());
        }
        self.begin_channel_read(endpoint, unit, slot, channel)
    }
    fn begin_channel_read(
        &mut self,
        endpoint: &str,
        unit: u8,
        slot: u16,
        channel: &crate::io_mapping::Channel,
    ) -> Result<(), String> {
        let (address, request, label) = channel_request(endpoint, unit, slot, channel)?;
        self.endpoint = address.to_string();
        self.unit = unit;
        self.function = request.function as u8;
        self.address = request.address;
        self.count = 1;
        self.labels = vec![label];
        self.selected_bit = channel.bit;
        self.channel_mode = true;
        self.start();
        Ok(())
    }
    pub fn module_read_controls(
        &mut self,
        ui: &mut egui::Ui,
        endpoint: &str,
        unit: u8,
        slot: u16,
        channels: &[crate::io_mapping::Channel],
    ) -> Option<String> {
        let mut error = None;
        ui.horizontal_wrapped(|ui| {
            let plan=crate::channel_batch::Batch::new(endpoint,unit,slot,channels);
            let button=ui.add_enabled(!self.busy() && plan.is_ok(),egui::Button::new(crate::i18n::tr("Read module")))
                .on_hover_text(crate::i18n::tr("Read each configured channel once, sequentially. Stops on the first error. No writes or automatic polling; samples have independent timestamps."));
            if let Err(reason)=&plan {button.clone().on_disabled_hover_text(reason);}
            if button.clicked() {match plan {Ok(batch)=>{self.batch=Some(batch);self.advance_channel_batch();},Err(reason)=>error=Some(reason)}}
            if let Some(batch)=&mut self.batch {
                crate::theme::note(ui, crate::i18n::format("{}/{} channels read", &[&batch.completed.to_string(), &(batch.total()).to_string()]));
                if batch.active {
                    if ui.button(crate::i18n::tr("Cancel round")).on_hover_text(crate::i18n::tr("Stop queued reads. The current request may finish within its timeout.")).clicked() {batch.cancel("Cancelled");}
                } else if !batch.message.is_empty() {ui.weak(&batch.message);}
                if batch.in_flight {ui.spinner();ui.ctx().request_repaint_after(Duration::from_millis(100));}
            }
        });
        error
    }
    pub fn advance_channel_batch(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let next = self.batch.as_mut().and_then(|batch| {
            batch
                .next_channel()
                .map(|channel| (batch.endpoint.clone(), batch.unit, batch.slot, channel))
        });
        if let Some((endpoint, unit, slot, channel)) = next {
            let result = self.begin_channel_read(&endpoint, unit, slot, &channel);
            if let Err(error) = result {
                self.error = error;
            }
            if self.pending.is_none() {
                if let Some(batch) = &mut self.batch {
                    batch.finish(if self.error.is_empty() {
                        "Could not start read"
                    } else {
                        &self.error
                    });
                }
            }
        }
    }

    pub fn read_input_image(
        &mut self,
        endpoint: &str,
        unit: u8,
        bits: u16,
        digital: bool,
        labels: Vec<String>,
    ) -> Result<(), String> {
        self.read_image(endpoint, input_image_request(unit, bits, digital)?, labels)
    }
    pub fn read_output_image(
        &mut self,
        endpoint: &str,
        unit: u8,
        bits: u16,
        labels: Vec<String>,
    ) -> Result<(), String> {
        self.read_image(endpoint, output_image_request(unit, bits)?, labels)
    }
    fn read_image(
        &mut self,
        endpoint: &str,
        request: Request,
        labels: Vec<String>,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("A read is already in progress".into());
        }
        let address: SocketAddr = endpoint.parse().map_err(|_| "Expected numeric IP:PORT")?;
        if !labels.is_empty() && labels.len() != usize::from(request.count) {
            return Err("Labels disagree with process image size".into());
        }
        self.labels = labels;
        self.selected_bit = None;
        self.channel_mode = false;
        self.endpoint = address.to_string();
        self.unit = request.unit;
        self.function = request.function as u8;
        self.address = request.address;
        self.count = request.count;
        self.start();
        Ok(())
    }
    pub fn has_activity(&self) -> bool {
        self.pending.is_some()
            || self.snapshot.is_some()
            || !self.error.is_empty()
            || !self.channel_history.is_empty()
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.batch.as_ref().is_some_and(|batch| batch.active)
    }
    pub fn show_compact(&mut self, ui: &mut egui::Ui) {
        self.poll();
        self.show_snapshot(ui, None, true);
    }
    fn parameters(&self) -> Result<(SocketAddr, Request), String> {
        let endpoint = self.endpoint.trim().parse().map_err(|_| {
            i18n::tr("Angi IP-adresse og port, for eksempel 192.168.1.10:502").to_owned()
        })?;
        let request = Request {
            transaction: 1,
            unit: self.unit,
            function: Function::parse(self.function)?,
            address: self.address,
            count: self.count,
        };
        request.validate()?;
        Ok((endpoint, request))
    }
    fn start(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let (endpoint, request) = match self.parameters() {
            Ok(value) => value,
            Err(error) => {
                self.error = error;
                return;
            }
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("modbus-read-once".into())
            .spawn(move || {
                let result = procerion_modbus::read_once(endpoint, request, Duration::from_secs(3))
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            }) {
            Ok(_) => {
                self.error.clear();
                self.export_message.clear();
                self.pending = Some(Pending {
                    endpoint,
                    request,
                    receiver,
                    labels: self.labels.clone(),
                    selected_bit: self.selected_bit,
                });
            }
            Err(error) => self.error = error.to_string(),
        }
    }
    pub(super) fn poll(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Modbus read worker closed unexpectedly".into())
            }
        };
        let pending = self.pending.take().unwrap();
        match result {
            Ok(values) => {
                self.error.clear();
                let snapshot = Snapshot {
                    endpoint: pending.endpoint,
                    request: pending.request,
                    values,
                    labels: pending.labels,
                    selected_bit: pending.selected_bit,
                    at: Instant::now(),
                    timestamp: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                };
                if self.channel_mode {
                    self.remember_channel(snapshot);
                } else {
                    self.previous = self.snapshot.take().filter(|old| old.comparable(&snapshot));
                    self.snapshot = Some(snapshot);
                }
            }
            Err(error) => self.error = error,
        }
        if let Some(batch) = &mut self.batch {
            batch.finish(&self.error);
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll();
        ui.label(i18n::tr(
            "Les råverdier direkte fra en enhet uten å koble til OpenPLC.",
        ));
        ui.weak(i18n::tr("Kun enkeltlesing. Ingen utgangsskriving, automatisk polling eller binding til PLC-variabler."));
        ui.separator();
        let busy = self.pending.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("modbus-read-settings")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(i18n::tr("Adresse"));
                    ui.add(crate::theme::field(&mut self.endpoint).hint_text(crate::theme::hint("IP:PORT")));
                    ui.end_row();
                    ui.label("Unit ID");
                    ui.add(egui::DragValue::new(&mut self.unit).range(0..=255));
                    ui.end_row();
                    ui.label(i18n::tr("Funksjon"));
                    egui::ComboBox::from_id_salt("modbus-read-function")
                        .selected_text(function_label(self.function))
                        .show_ui(ui, |ui| {
                            for function in 1..=4 {
                                ui.selectable_value(
                                    &mut self.function,
                                    function,
                                    function_label(function),
                                );
                            }
                        });
                    ui.end_row();
                    ui.label(i18n::tr("Startadresse · nullbasert"));
                    ui.add(egui::DragValue::new(&mut self.address).range(0..=65535));
                    ui.end_row();
                    ui.label(i18n::tr("Antall"));
                    ui.add(egui::DragValue::new(&mut self.count).range(1..=2000));
                    ui.end_row();
                });
        });
        ui.weak(i18n::tr(
            "Bruk dokumentert wire-adresse. Registerreferanser som 40001 må oversettes først.",
        ));
        let parameters = self.parameters();
        let read = ui.add_enabled(
            !busy && parameters.is_ok(),
            egui::Button::new(i18n::tr("Les én gang")),
        );
        if let Err(error) = parameters {
            read.clone().on_disabled_hover_text(error);
        }
        if read.clicked() {
            self.start();
        }
        self.show_snapshot(ui, None, true);
    }
    pub fn show_values(&mut self, ui: &mut egui::Ui, filter: Option<&[usize]>) {
        self.poll();
        self.show_snapshot(ui, filter, false);
    }
    fn channel_history_csv(&self) -> String {
        let mut samples: Vec<_> = self.channel_history.iter().collect();
        samples.sort_by_key(|(sample, _)| {
            (
                sample.request.unit,
                sample.request.function as u8,
                sample.request.address,
                &sample.labels,
            )
        });
        let mut text = String::new();
        for (sample, previous) in samples {
            let pending = self.pending.as_ref().is_some_and(|pending| {
                sample.same_request(
                    pending.endpoint,
                    &pending.request,
                    &pending.labels,
                    pending.selected_bit,
                )
            });
            let current = self.endpoint.parse::<SocketAddr>().ok() == Some(sample.endpoint)
                && self.unit == sample.request.unit
                && self.function == sample.request.function as u8
                && self.address == sample.request.address
                && self.count == sample.request.count
                && self.labels == sample.labels
                && self.selected_bit == sample.selected_bit;
            let csv = snapshot_csv(
                sample,
                previous.as_ref(),
                None,
                pending,
                if current { &self.error } else { "" },
            );
            if text.is_empty() {
                text = csv;
            } else if let Some((_, rows)) = csv.split_once("\r\n") {
                text.push_str(rows);
            }
        }
        text
    }

    pub fn export_menu(&mut self, ui: &mut egui::Ui, filter: Option<&[usize]>) {
        let enabled = self
            .snapshot
            .as_ref()
            .is_some_and(|sample| !visible_rows(sample.request.count, filter).is_empty())
            || (self.channel_mode && !self.channel_history.is_empty());
        ui.add_enabled_ui(enabled, |ui| {
            procerion_ui::menu::button(ui, crate::i18n::tr("Export"), |ui| {
                if let Some(snapshot) = &self.snapshot {
                    let previous = self
                        .previous
                        .as_ref()
                        .filter(|old| old.comparable(snapshot));
                    if ui.button(crate::i18n::tr("Copy shown CSV")).clicked() {
                        ui.ctx().copy_text(snapshot_csv(
                            snapshot,
                            previous,
                            filter,
                            self.pending.is_some(),
                            &self.error,
                        ));
                        self.export_message = "Shown values copied as CSV.".into();
                        procerion_ui::menu::close(ui);
                    }
                    if ui.button(crate::i18n::tr("Save shown CSV…")).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("CSV", &["csv"])
                            .set_file_name("modbus-values.csv")
                            .save_file()
                        {
                            let text = snapshot_csv(
                                snapshot,
                                previous,
                                filter,
                                self.pending.is_some(),
                                &self.error,
                            );
                            self.export_message = match crate::project_backup::write(&path, &text) {
                                Ok(()) => format!("CSV saved: {}", path.display()),
                                Err(error) => format!("CSV export failed: {error}"),
                            };
                        }
                        procerion_ui::menu::close(ui);
                    }
                }
                if self.channel_mode && !self.channel_history.is_empty() {
                    ui.separator();
                    ui.weak(crate::i18n::format("All sampled channels ({})", &[&(self.channel_history.len()).to_string()]))
                        .on_hover_text(crate::i18n::tr("Independent historical reads, not a simultaneous process snapshot. Each row keeps its own sample time and comparison."));
                    if ui.button(crate::i18n::tr("Copy all channel samples CSV")).clicked() {
                        ui.ctx().copy_text(self.channel_history_csv());
                        self.export_message="Channel samples copied as CSV.".into();
                        procerion_ui::menu::close(ui);
                    }
                    if ui.button(crate::i18n::tr("Save all channel samples CSV…")).clicked() {
                        if let Some(path)=rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("channel-samples.csv").save_file() {
                            self.export_message=match crate::project_backup::write(&path,&self.channel_history_csv()) {
                                Ok(())=>format!("CSV saved: {}",path.display()),
                                Err(error)=>format!("CSV export failed: {error}"),
                            };
                        }
                        procerion_ui::menu::close(ui);
                    }
                }
            });
        });
    }
    fn show_snapshot(&mut self, ui: &mut egui::Ui, filter: Option<&[usize]>, toolbar: bool) {
        if toolbar {
            self.export_menu(ui, filter);
        }
        let busy = self.pending.is_some();
        if busy {
            ui.spinner();
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if !self.error.is_empty() {
            ui.colored_label(crate::theme::error(), &self.error);
        }
        if !self.export_message.is_empty() {
            let label = if self.export_message.starts_with("CSV saved:") {
                "CSV saved"
            } else if self.export_message.starts_with("CSV export failed:") {
                "CSV export failed"
            } else {
                "CSV copied"
            };
            crate::theme::note(ui, label).on_hover_text(&self.export_message);
        }
        if let Some(snapshot) = &self.snapshot {
            ui.horizontal_wrapped(|ui| {
                crate::theme::note(ui, crate::i18n::format("{} · Unit {} · FC{} · start {}", &[&snapshot.endpoint.to_string(), &snapshot.request.unit.to_string(), &format!("{:02}", snapshot.request.function as u8), &snapshot.request.address.to_string()]));
                ui.weak(crate::i18n::format("Historical · {} s ago", &[&format!("{:.1}", snapshot.at.elapsed().as_secs_f32())]))
                .on_hover_text(crate::i18n::format("Successful sample Unix time: {}\nRequested values: {}", &[&snapshot.timestamp.to_string(), &snapshot.request.count.to_string()]));
            });
            if busy || !self.error.is_empty() {
                ui.colored_label(
                    crate::theme::warning(),
                    i18n::tr("Tidligere verdi · ny lesing er ikke bekreftet"),
                );
            }
            let rows = visible_rows(snapshot.request.count, filter);
            if rows.is_empty() {
                ui.weak(crate::i18n::tr("No digital bits reported in this area for the selected slot."));
            }
            let previous = self
                .previous
                .as_ref()
                .filter(|old| old.comparable(snapshot));
            let changed = previous.map(|old| {
                rows.iter()
                    .copied()
                    .filter(|index| old.raw(*index) != snapshot.raw(*index))
                    .count()
            });
            crate::theme::note(ui, crate::i18n::format("{} / {} shown · {}", &[&(rows.len()).to_string(), &snapshot.request.count.to_string(), &(changed.map_or_else(||"No comparison yet".into(),|count|format!("{count} changed"))).to_string()]))
                .on_hover_text(previous.map_or_else(||crate::i18n::tr("Read this same area again to compare values.").into(),|old|format!("Compared with successful sample Unix {}. Only identical sources and address areas are compared.",old.timestamp)));
            if let Some(bit) = snapshot.selected_bit {
                let value = snapshot.bit_value(0).map_or("unavailable", |value| {
                    if value {
                        "TRUE"
                    } else {
                        "FALSE"
                    }
                });
                let old = previous.and_then(|sample| sample.bit_value(0));
                ui.strong(crate::i18n::format("Selected register bit {}: {}", &[&bit.to_string(), value]));
                if let Some(old) = old {
                    ui.label(crate::i18n::format("Previous bit value: {} · {}", &[(if old { "TRUE" } else { "FALSE" }), (if Some(old) != snapshot.bit_value(0) {
                            "bit changed"
                        } else {
                            "bit unchanged"
                        })]));
                }
                ui.weak(crate::i18n::tr("The table retains the whole raw word. A raw-word change may affect a different bit."));
            }
            egui::ScrollArea::both()
                .id_salt("modbus-read-values")
                .max_height(260.)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let registers = matches!(snapshot.values, Values::Registers(_));
                    let columns: &[f32] = if registers {
                        &[0.10, 0.30, 0.15, 0.15, 0.15, 0.15]
                    } else {
                        &[0.12, 0.48, 0.20, 0.20]
                    };
                    let headers: &[&str] = if registers {
                        &[
                            "Address",
                            "Reported position",
                            "Raw",
                            crate::i18n::tr("Previous"),
                            "Hex",
                            "INT16",
                        ]
                    } else {
                        &["Address", "Reported position", crate::i18n::tr("Value"), crate::i18n::tr("Previous")]
                    };
                    crate::theme::table_row(ui, headers, columns, 0, false, true);
                    for index in rows.iter().copied() {
                        let raw = snapshot.raw(index);
                        let old = previous.map(|sample| sample.raw(index));
                        let changed = old.as_ref().is_some_and(|value| value != &raw);
                        let (hex, signed) = match &snapshot.values {
                            Values::Registers(values) => (
                                format!("0x{:04X}", values[index]),
                                (values[index] as i16).to_string(),
                            ),
                            Values::Bits(_) => ("—".into(), "—".into()),
                        };
                        let mut cells = vec![
                            (usize::from(snapshot.request.address) + index).to_string(),
                            snapshot
                                .labels
                                .get(index)
                                .cloned()
                                .unwrap_or_else(|| "—".into()),
                            raw,
                            old.unwrap_or_else(|| "—".into()),
                        ];
                        if registers {
                            cells.extend([hex, signed]);
                        }
                        crate::theme::table_row(
                            ui,
                            &cells.iter().map(String::as_str).collect::<Vec<_>>(),
                            columns,
                            index,
                            changed,
                            false,
                        );
                    }
                });
        }
    }
}
/// Export exactly the displayed historical values and preserve their original wire addresses.
fn snapshot_csv(
    snapshot: &Snapshot,
    previous: Option<&Snapshot>,
    filter: Option<&[usize]>,
    pending: bool,
    error: &str,
) -> String {
    let previous = previous.filter(|old| old.comparable(snapshot));
    let mut text=String::from("endpoint,unit,function,request_start,request_count,address,reported_position,raw,previous,changed,sample_unix_seconds,previous_sample_unix_seconds,sample_kind,latest_read_state,latest_read_error,view_filtered,hex,int16,selected_bit,selected_bit_value,previous_selected_bit_value,selected_bit_changed\r\n");
    for index in visible_rows(snapshot.request.count, filter) {
        let raw = snapshot.raw(index);
        let old = previous.map(|sample| sample.raw(index));
        let (hex, signed) = match &snapshot.values {
            Values::Registers(values) => (
                format!("0x{:04X}", values[index]),
                (values[index] as i16).to_string(),
            ),
            Values::Bits(_) => (String::new(), String::new()),
        };
        let fields = [
            snapshot.endpoint.to_string(),
            snapshot.request.unit.to_string(),
            (snapshot.request.function as u8).to_string(),
            snapshot.request.address.to_string(),
            snapshot.request.count.to_string(),
            (usize::from(snapshot.request.address) + index).to_string(),
            snapshot.labels.get(index).cloned().unwrap_or_default(),
            raw.clone(),
            old.clone().unwrap_or_default(),
            old.map(|value| (value != raw).to_string())
                .unwrap_or_default(),
            snapshot.timestamp.to_string(),
            previous
                .map(|sample| sample.timestamp.to_string())
                .unwrap_or_default(),
            "historical_single_read".into(),
            if pending {
                "pending"
            } else if !error.is_empty() {
                "failed"
            } else {
                "idle"
            }
            .into(),
            error.into(),
            filter.is_some().to_string(),
            hex,
            signed,
            snapshot
                .selected_bit
                .map(|bit| bit.to_string())
                .unwrap_or_default(),
            snapshot
                .bit_value(index)
                .map(|value| value.to_string())
                .unwrap_or_default(),
            previous
                .and_then(|sample| sample.bit_value(index))
                .map(|value| value.to_string())
                .unwrap_or_default(),
            previous
                .and_then(|sample| sample.bit_value(index))
                .zip(snapshot.bit_value(index))
                .map(|(old, new)| (old != new).to_string())
                .unwrap_or_default(),
        ];
        text.push_str(
            &fields
                .iter()
                .map(|field| crate::watch_export::field(field))
                .collect::<Vec<_>>()
                .join(","),
        );
        text.push_str("\r\n");
    }
    text
}
fn visible_rows(count: u16, filter: Option<&[usize]>) -> Vec<usize> {
    (0..usize::from(count))
        .filter(|index| filter.is_none_or(|rows| rows.contains(index)))
        .collect()
}
impl Snapshot {
    fn same_request(
        &self,
        endpoint: SocketAddr,
        request: &Request,
        labels: &[String],
        bit: Option<u8>,
    ) -> bool {
        self.endpoint == endpoint
            && self.request.unit == request.unit
            && self.request.function == request.function
            && self.request.address == request.address
            && self.request.count == request.count
            && self.labels == labels
            && self.selected_bit == bit
    }
    fn comparable(&self, other: &Self) -> bool {
        self.endpoint == other.endpoint
            && self.request.unit == other.request.unit
            && self.request.function == other.request.function
            && self.request.address == other.request.address
            && self.request.count == other.request.count
            && self.labels == other.labels
            && self.selected_bit == other.selected_bit
            && matches!(
                (&self.values, &other.values),
                (Values::Bits(_), Values::Bits(_)) | (Values::Registers(_), Values::Registers(_))
            )
    }
    fn bit_value(&self, index: usize) -> Option<bool> {
        let bit = self.selected_bit.filter(|bit| *bit < 16)?;
        match &self.values {
            Values::Registers(values) => values.get(index).map(|value| value & (1u16 << bit) != 0),
            _ => None,
        }
    }
    fn raw(&self, index: usize) -> String {
        match &self.values {
            Values::Bits(values) => {
                if values[index] {
                    "TRUE".into()
                } else {
                    "FALSE".into()
                }
            }
            Values::Registers(values) => values[index].to_string(),
        }
    }
}
fn channel_value(sample: &Snapshot, datatype: crate::io_mapping::DataType) -> Option<String> {
    use crate::io_mapping::DataType;
    match (&sample.values, datatype) {
        (Values::Bits(values), DataType::Bool) => values
            .first()
            .map(|value| if *value { "TRUE" } else { "FALSE" }.into()),
        (Values::Registers(_), DataType::Bool) => sample
            .bit_value(0)
            .map(|value| if value { "TRUE" } else { "FALSE" }.into()),
        (Values::Registers(values), DataType::Int) => {
            values.first().map(|value| (*value as i16).to_string())
        }
        (Values::Registers(values), DataType::Word) => values.first().map(u16::to_string),
        _ => None,
    }
}
fn channel_request(
    endpoint: &str,
    unit: u8,
    slot: u16,
    channel: &crate::io_mapping::Channel,
) -> Result<(SocketAddr, Request, String), String> {
    let endpoint = endpoint.parse().map_err(|_| "Expected numeric IP:PORT")?;
    let mut definition = channel.clone();
    definition.target = None; // Reading a raw address does not depend on semantic target analysis.
    definition.validate()?;
    let request = Request {
        transaction: 1,
        unit,
        function: Function::parse(channel.function)?,
        address: channel.address,
        count: 1,
    };
    request.validate()?;
    let detail = channel.bit.map_or_else(String::new, |bit| {
        format!(" · bit {bit} (whole raw word shown)")
    });
    let status = if channel.address_confirmed {
        "address marked checked"
    } else {
        "unconfirmed address"
    };
    Ok((
        endpoint,
        request,
        format!(
            "Slot {slot} · {} · channel {} · {:?}/{:?}{detail} · {status}",
            channel.name, channel.id, channel.direction, channel.datatype
        ),
    ))
}
/// WAGO digital output readback is addressed independently at 512..1023.
fn output_image_request(unit: u8, bits: u16) -> Result<Request, String> {
    if bits == 0 || bits > 512 {
        return Err("Digital output readback size must be 1..=512 bits".into());
    }
    let request = Request {
        transaction: 1,
        unit,
        function: Function::Coils,
        address: 512,
        count: bits,
    };
    request.validate()?;
    Ok(request)
}
/// WAGO's first input blocks: digital FC02 0..511, word-based FC04 0..255.
/// A single register request is limited to 125 words. Never truncate an image.
fn input_image_request(unit: u8, bits: u16, digital: bool) -> Result<Request, String> {
    if bits == 0 {
        return Err("No inputs reported in this area".into());
    }
    if !digital && !bits.is_multiple_of(16) {
        return Err("Input image is not word aligned".into());
    }
    if (digital && bits > 512) || (!digital && bits / 16 > 125) {
        return Err(
            "Input image exceeds the supported single-read area; use the direct read tool".into(),
        );
    }
    let request = Request {
        transaction: 1,
        unit,
        function: if digital {
            Function::DiscreteInputs
        } else {
            Function::InputRegisters
        },
        address: 0,
        count: if digital { bits } else { bits / 16 },
    };
    request.validate()?;
    Ok(request)
}
fn function_label(function: u8) -> &'static str {
    match function {
        1 => "01 · Read Coils",
        2 => "02 · Read Discrete Inputs",
        3 => "03 · Read Holding Registers",
        4 => "04 · Read Input Registers",
        _ => "Unsupported",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_image_preset_uses_read_only_coils_at_512_without_truncation() {
        let request = output_image_request(7, 12).unwrap();
        assert_eq!(
            (
                request.unit,
                request.function as u8,
                request.address,
                request.count
            ),
            (7, 1, 512, 12)
        );
        assert!(output_image_request(1, 0).is_err());
        assert!(output_image_request(1, 513).is_err());
        assert_eq!(output_image_request(1, 512).unwrap().count, 512);
    }

    #[test]
    fn selected_register_bit_is_independent_of_other_word_bits() {
        let mut value = sample(false);
        value.values = Values::Registers(vec![0x8001]);
        for (bit, expected) in [(0, true), (1, false), (15, true)] {
            value.selected_bit = Some(bit);
            assert_eq!(value.bit_value(0), Some(expected));
        }
        value.selected_bit = Some(16);
        assert_eq!(value.bit_value(0), None);
        value.selected_bit = Some(1);
        assert_eq!(value.bit_value(1), None);
        value.values = Values::Bits(vec![true]);
        assert_eq!(value.bit_value(0), None);
    }
    #[test]
    fn csv_preserves_word_change_and_separate_bit_change() {
        let mut old = sample(false);
        old.values = Values::Registers(vec![2]);
        old.selected_bit = Some(1);
        let mut new = sample(false);
        new.values = Values::Registers(vec![3]);
        new.selected_bit = Some(1);
        assert!(old.comparable(&new));
        let csv = snapshot_csv(&new, Some(&old), None, false, "");
        assert!(csv.contains("selected_bit_changed"));
        assert!(csv.ends_with("\"1\",\"true\",\"true\",\"false\"\r\n"));
        new.selected_bit = Some(0);
        assert!(!old.comparable(&new));
        new.selected_bit = Some(1);
        new.values = Values::Registers(vec![0]);
        let csv = snapshot_csv(&new, Some(&old), None, false, "");
        assert!(csv.ends_with("\"1\",\"false\",\"true\",\"true\"\r\n"));
    }

    #[test]
    fn channel_read_uses_exact_draft_address_without_marking_it_confirmed() {
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.address = 17;
        let (endpoint, request, label) =
            channel_request("192.168.10.225:502", 3, 2, &channel).unwrap();
        assert_eq!(endpoint.to_string(), "192.168.10.225:502");
        assert_eq!(
            (
                request.unit,
                request.function as u8,
                request.address,
                request.count
            ),
            (3, 2, 17, 1)
        );
        assert!(label.contains("unconfirmed"));
        assert!(!channel.address_confirmed);
        channel.function = 16;
        assert!(channel_request("192.168.10.225:502", 1, 1, &channel).is_err());
    }
    #[test]
    fn register_bit_reads_keep_the_raw_word_and_identify_bit_in_label() {
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.function = 4;
        channel.bit = Some(7);
        channel.address = 123;
        let (_, request, label) = channel_request("127.0.0.1:502", 1, 8, &channel).unwrap();
        assert_eq!(
            (request.function as u8, request.address, request.count),
            (4, 123, 1)
        );
        assert!(label.contains("bit 7 (whole raw word shown)"));
        assert!(channel_request("not-an-ip", 1, 8, &channel).is_err());
    }

    #[test]
    fn csv_exports_filtered_wire_address_and_historical_read_failure() {
        let mut current = sample(true);
        current.request.address = 10;
        current.request.count = 2;
        current.values = Values::Bits(vec![false, true]);
        current.labels = vec!["Slot 1".into(), "Slot 2".into()];
        let mut old = sample(false);
        old.request = current.request;
        old.values = Values::Bits(vec![false, false]);
        old.labels = current.labels.clone();
        old.timestamp = 0;
        let text = snapshot_csv(&current, Some(&old), Some(&[1]), false, "timeout");
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("\"10\",\"2\",\"11\",\"Slot 2\",\"TRUE\",\"FALSE\",\"true\""));
        assert!(text.contains("\"historical_single_read\",\"failed\",\"timeout\",\"true\""));
        assert!(!text.contains("\"Slot 1\""));
    }
    #[test]
    fn csv_does_not_export_comparison_from_another_unit_and_escapes_labels() {
        let mut current = sample(true);
        current.labels = vec!["=danger,\"label\"".into()];
        let mut old = sample(false);
        old.request.unit = 2;
        let text = snapshot_csv(&current, Some(&old), None, true, "");
        assert!(text.contains("\"'=danger,\"\"label\"\"\""));
        assert!(text.contains("\"TRUE\",\"\",\"\",\"1\",\"\""));
        assert!(text.contains("\"historical_single_read\",\"pending\""));
    }

    #[test]
    fn module_filter_keeps_wire_indices_and_never_falls_back_to_all_for_empty_slot() {
        assert_eq!(visible_rows(12, Some(&[4, 5])), vec![4, 5]);
        assert_eq!(visible_rows(12, Some(&[5, 4, 5, 99])), vec![4, 5]);
        assert!(visible_rows(12, Some(&[])).is_empty());
        assert_eq!(visible_rows(2, None), vec![0, 1]);
    }

    #[test]
    fn independent_input_readers_preserve_comparisons_when_alternating_areas() {
        let mut readers = [Inspector::default(), Inspector::default()];
        let complete = |reader: &mut Inspector, digital: bool, value: u16| {
            let (sender, receiver) = mpsc::sync_channel(1);
            sender
                .send(Ok(if digital {
                    Values::Bits(vec![value != 0])
                } else {
                    Values::Registers(vec![value])
                }))
                .unwrap();
            reader.pending = Some(Pending {
                endpoint: "127.0.0.1:502".parse().unwrap(),
                request: Request {
                    transaction: 1,
                    unit: 1,
                    function: if digital {
                        Function::DiscreteInputs
                    } else {
                        Function::InputRegisters
                    },
                    address: 0,
                    count: 1,
                },
                receiver,
                labels: vec![],
                selected_bit: None,
            });
            reader.poll();
        };
        complete(&mut readers[0], true, 0);
        complete(&mut readers[1], false, 3);
        complete(&mut readers[0], true, 1);
        assert_eq!(readers[0].previous.as_ref().unwrap().raw(0), "FALSE");
        assert_eq!(readers[0].snapshot.as_ref().unwrap().raw(0), "TRUE");
        assert_eq!(readers[1].snapshot.as_ref().unwrap().raw(0), "3");
        assert!(readers[1].previous.is_none());
        complete(&mut readers[1], false, 4);
        assert_eq!(readers[1].previous.as_ref().unwrap().raw(0), "3");
        assert_eq!(readers[0].previous.as_ref().unwrap().raw(0), "FALSE");
    }

    #[test]
    fn combined_channel_csv_preserves_individual_times_and_comparisons() {
        let a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let mut reader = Inspector::default();
        assert!(reader.channel_history_csv().is_empty());
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![false])));
        reader.channel_history[0].0.timestamp = 10;
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![true])));
        reader.channel_history[1].0.timestamp = 20;
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![true])));
        reader.channel_history.last_mut().unwrap().0.timestamp = 30;
        let csv = reader.channel_history_csv();
        assert_eq!(csv.matches("endpoint,unit,function,").count(), 1);
        assert_eq!(csv.lines().count(), 3);
        let a_row = csv.lines().find(|row| row.contains("channel 1")).unwrap();
        let b_row = csv.lines().find(|row| row.contains("channel 2")).unwrap();
        assert!(a_row.contains(
            "\"TRUE\",\"FALSE\",\"true\",\"30\",\"10\",\"historical_single_read\",\"idle\""
        ));
        assert!(
            b_row.contains("\"TRUE\",\"\",\"\",\"20\",\"\",\"historical_single_read\",\"idle\"")
        );
        reader.retain_channel_samples("127.0.0.1:502", 1, 3, &[]);
        assert!(reader.channel_history_csv().is_empty());
    }
    #[test]
    fn combined_channel_csv_keeps_failed_and_pending_states_with_their_sources() {
        let a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let mut reader = Inspector::default();
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![false])));
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![true])));
        complete_channel(&mut reader, &a, Err("timeout".into()));
        let csv = reader.channel_history_csv();
        let a_row = csv.lines().find(|row| row.contains("channel 1")).unwrap();
        let b_row = csv.lines().find(|row| row.contains("channel 2")).unwrap();
        assert!(a_row.contains("\"failed\",\"timeout\""));
        assert!(b_row.contains("\"idle\",\"\""));
        let (endpoint, request, label) = channel_request("127.0.0.1:502", 1, 3, &b).unwrap();
        let (_sender, receiver) = mpsc::channel();
        reader.error.clear();
        reader.pending = Some(Pending {
            endpoint,
            request,
            receiver,
            labels: vec![label],
            selected_bit: None,
        });
        let csv = reader.channel_history_csv();
        assert!(csv
            .lines()
            .find(|row| row.contains("channel 2"))
            .unwrap()
            .contains("\"pending\""));
        assert!(!csv
            .lines()
            .find(|row| row.contains("channel 1"))
            .unwrap()
            .contains("\"pending\""));
    }

    #[test]
    fn module_round_updates_progress_without_poll_issuing_the_next_request() {
        let a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let mut reader = Inspector {
            batch: Some(
                crate::channel_batch::Batch::new("127.0.0.1:502", 1, 3, &[a.clone(), b.clone()])
                    .unwrap(),
            ),
            ..Default::default()
        };
        assert_eq!(reader.batch.as_mut().unwrap().next_channel().unwrap().id, 1);
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![true])));
        assert_eq!(reader.batch.as_ref().unwrap().completed, 1);
        assert!(reader.pending.is_none() && reader.busy());
        assert_eq!(reader.batch.as_mut().unwrap().next_channel().unwrap().id, 2);
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![false])));
        assert_eq!(reader.batch.as_ref().unwrap().completed, 2);
        assert!(!reader.busy());
        assert_eq!(reader.channel_history.len(), 2);
    }
    #[test]
    fn module_round_stops_after_error_or_source_change_without_losing_successes() {
        let a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let channels = [a.clone(), b.clone()];
        let mut reader = Inspector {
            batch: Some(
                crate::channel_batch::Batch::new("127.0.0.1:502", 1, 3, &channels).unwrap(),
            ),
            ..Default::default()
        };
        reader.batch.as_mut().unwrap().next_channel();
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![true])));
        reader.batch.as_mut().unwrap().next_channel();
        complete_channel(&mut reader, &b, Err("timeout".into()));
        assert!(!reader.busy());
        reader.advance_channel_batch();
        assert!(reader.pending.is_none());
        assert_eq!(reader.batch.as_ref().unwrap().completed, 1);
        assert!(reader.channel_status("127.0.0.1:502", 1, 3, &a).is_some());
        reader.batch =
            Some(crate::channel_batch::Batch::new("127.0.0.1:502", 1, 3, &channels).unwrap());
        reader.retain_channel_samples("127.0.0.2:502", 1, 3, &channels);
        assert!(!reader.batch.as_ref().unwrap().active);
        reader.advance_channel_batch();
        assert!(reader.pending.is_none());
        assert!(reader
            .batch
            .as_ref()
            .unwrap()
            .message
            .contains("Configuration changed"));
    }
    fn complete_channel(
        reader: &mut Inspector,
        channel: &crate::io_mapping::Channel,
        result: Result<Values, String>,
    ) {
        let (endpoint, request, label) = channel_request("127.0.0.1:502", 1, 3, channel).unwrap();
        reader.endpoint = endpoint.to_string();
        reader.unit = request.unit;
        reader.function = request.function as u8;
        reader.address = request.address;
        reader.count = 1;
        reader.labels = vec![label.clone()];
        reader.selected_bit = channel.bit;
        reader.channel_mode = true;
        reader.error.clear();
        let (sender, receiver) = mpsc::channel();
        sender.send(result).unwrap();
        reader.pending = Some(Pending {
            endpoint,
            request,
            receiver,
            labels: vec![label],
            selected_bit: channel.bit,
        });
        reader.poll();
    }
    #[test]
    fn each_channel_keeps_its_own_success_and_comparison_after_interleaved_reads() {
        let a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let mut reader = Inspector::default();
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![false])));
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![true])));
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &a)
            .unwrap()
            .text
            .starts_with("FALSE"));
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &b)
            .unwrap()
            .text
            .starts_with("TRUE"));
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![true])));
        let a_status = reader.channel_status("127.0.0.1:502", 1, 3, &a).unwrap();
        assert!(a_status.changed && a_status.tooltip.contains("Previous: FALSE"));
        assert!(
            !reader
                .channel_status("127.0.0.1:502", 1, 3, &b)
                .unwrap()
                .changed
        );
        complete_channel(&mut reader, &b, Err("timeout".into()));
        let b_status = reader.channel_status("127.0.0.1:502", 1, 3, &b).unwrap();
        assert!(b_status.failed && b_status.text.starts_with("TRUE"));
        assert!(
            reader
                .channel_status("127.0.0.1:502", 1, 3, &a)
                .unwrap()
                .changed
        );
    }
    #[test]
    fn channel_history_prunes_removed_or_edited_definitions_and_changed_endpoints() {
        let mut a = crate::io_mapping::Channel::new(1);
        let b = crate::io_mapping::Channel::new(2);
        let mut reader = Inspector::default();
        complete_channel(&mut reader, &a, Ok(Values::Bits(vec![false])));
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![true])));
        a.address = 9;
        reader.retain_channel_samples("127.0.0.1:502", 1, 3, &[a.clone(), b.clone()]);
        assert_eq!(reader.channel_history.len(), 1);
        a.address = 0;
        assert!(reader.channel_status("127.0.0.1:502", 1, 3, &a).is_none());
        reader.retain_channel_samples("127.0.0.1:502", 1, 3, &[]);
        assert!(reader.channel_history.is_empty() && reader.snapshot.is_none());
        complete_channel(&mut reader, &b, Ok(Values::Bits(vec![true])));
        reader.retain_channel_samples("127.0.0.2:502", 1, 3, std::slice::from_ref(&b));
        assert!(reader.channel_history.is_empty() && reader.snapshot.is_none());
        assert!(reader.channel_status("127.0.0.1:502", 1, 3, &b).is_none());
    }
    #[test]
    fn channel_history_is_bounded_and_reuses_existing_entries() {
        let mut reader = Inspector::default();
        for id in 1..=130 {
            complete_channel(
                &mut reader,
                &crate::io_mapping::Channel::new(id),
                Ok(Values::Bits(vec![true])),
            );
        }
        assert_eq!(reader.channel_history.len(), 128);
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &crate::io_mapping::Channel::new(1))
            .is_none());
        let channel = crate::io_mapping::Channel::new(3);
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &channel)
            .is_some());
        complete_channel(&mut reader, &channel, Ok(Values::Bits(vec![false])));
        assert_eq!(reader.channel_history.len(), 128);
        assert!(
            reader
                .channel_status("127.0.0.1:502", 1, 3, &channel)
                .unwrap()
                .changed
        );
    }
    fn channel_inspector(channel: &crate::io_mapping::Channel) -> Inspector {
        let (endpoint, request, label) = channel_request("127.0.0.1:502", 1, 3, channel).unwrap();
        let mut snapshot = sample(true);
        snapshot.endpoint = endpoint;
        snapshot.request = request;
        snapshot.labels = vec![label.clone()];
        snapshot.selected_bit = channel.bit;
        Inspector {
            endpoint: endpoint.to_string(),
            unit: request.unit,
            function: request.function as u8,
            address: request.address,
            count: 1,
            labels: vec![label],
            selected_bit: channel.bit,
            snapshot: Some(snapshot),
            ..Default::default()
        }
    }
    #[test]
    fn inline_channel_values_require_exact_source_and_channel_definition() {
        let channel = crate::io_mapping::Channel::new(1);
        let reader = channel_inspector(&channel);
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &channel)
            .unwrap()
            .text
            .starts_with("TRUE - historical"));
        assert!(reader
            .channel_status("127.0.0.2:502", 1, 3, &channel)
            .is_none());
        assert!(reader
            .channel_status("127.0.0.1:502", 2, 3, &channel)
            .is_none());
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 4, &channel)
            .is_none());
        for field in 0..6 {
            let mut edited = channel.clone();
            match field {
                0 => edited.id = 2,
                1 => edited.address = 1,
                2 => edited.function = 1,
                3 => edited.name = "Renamed".into(),
                4 => edited.address_confirmed = true,
                _ => edited.direction = crate::io_mapping::Direction::Output,
            }
            assert!(reader
                .channel_status("127.0.0.1:502", 1, 3, &edited)
                .is_none());
        }
    }
    #[test]
    fn inline_word_values_use_signed_type_and_selected_bit() {
        use crate::io_mapping::DataType;
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.function = 4;
        channel.datatype = DataType::Int;
        let mut reader = channel_inspector(&channel);
        reader.snapshot.as_mut().unwrap().values = Values::Registers(vec![65535]);
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &channel)
            .unwrap()
            .text
            .starts_with("-1 - historical"));
        channel.datatype = DataType::Word;
        assert!(reader
            .channel_status("127.0.0.1:502", 1, 3, &channel)
            .is_none());
        let mut word = sample(false);
        word.values = Values::Registers(vec![65535]);
        assert_eq!(
            channel_value(&word, DataType::Word).as_deref(),
            Some("65535")
        );
        word.values = Values::Registers(vec![2]);
        word.selected_bit = Some(0);
        assert_eq!(
            channel_value(&word, DataType::Bool).as_deref(),
            Some("FALSE")
        );
        word.selected_bit = Some(1);
        assert_eq!(
            channel_value(&word, DataType::Bool).as_deref(),
            Some("TRUE")
        );
        word.values = Values::Registers(vec![]);
        assert_eq!(channel_value(&word, DataType::Bool), None);
    }
    #[test]
    fn inline_failure_retains_history_and_pending_does_not_mislabel_another_channel() {
        let channel = crate::io_mapping::Channel::new(1);
        let mut reader = channel_inspector(&channel);
        let mut previous = channel_inspector(&channel).snapshot.unwrap();
        previous.values = Values::Bits(vec![false]);
        reader.previous = Some(previous);
        reader.error = "timeout".into();
        let status = reader
            .channel_status("127.0.0.1:502", 1, 3, &channel)
            .unwrap();
        assert!(status.failed && status.changed && !status.pending);
        assert!(
            status.text.starts_with("TRUE - historical") && status.text.ends_with("Read failed")
        );
        assert!(status.tooltip.contains("timeout") && status.tooltip.contains("Previous: FALSE"));
        reader.error.clear();
        let mut other = channel.clone();
        other.id = 2;
        let (endpoint, request, label) = channel_request("127.0.0.1:502", 1, 3, &other).unwrap();
        let (_sender, receiver) = mpsc::channel();
        reader.pending = Some(Pending {
            endpoint,
            request,
            receiver,
            labels: vec![label],
            selected_bit: None,
        });
        let status = reader
            .channel_status("127.0.0.1:502", 1, 3, &other)
            .unwrap();
        assert!(status.pending);
        assert_eq!(status.text, "Reading...");
        assert!(
            !reader
                .channel_status("127.0.0.1:502", 1, 3, &channel)
                .unwrap()
                .pending
        );
    }
    fn sample(value: bool) -> Snapshot {
        Snapshot {
            endpoint: "127.0.0.1:502".parse().unwrap(),
            request: Request {
                transaction: 1,
                unit: 1,
                function: Function::DiscreteInputs,
                address: 0,
                count: 1,
            },
            values: Values::Bits(vec![value]),
            labels: vec!["Slot 1 · input bit 1".into()],
            selected_bit: None,
            at: Instant::now(),
            timestamp: 1,
        }
    }
    #[test]
    fn comparisons_require_identical_source_area_and_reported_labels() {
        let original = sample(false);
        assert!(original.comparable(&sample(true)));
        for field in 0..7 {
            let mut other = sample(true);
            match field {
                0 => other.endpoint = "127.0.0.2:502".parse().unwrap(),
                1 => other.request.unit = 2,
                2 => other.request.function = Function::Coils,
                3 => other.request.address = 1,
                4 => other.request.count = 2,
                5 => other.labels.clear(),
                _ => other.values = Values::Registers(vec![1]),
            }
            assert!(!original.comparable(&other));
        }
    }
    #[test]
    fn failed_read_keeps_last_success_and_next_success_compares_against_it() {
        let mut inspector = Inspector {
            snapshot: Some(sample(false)),
            ..Default::default()
        };
        let queue = |result| {
            let (sender, receiver) = mpsc::sync_channel(1);
            sender.send(result).unwrap();
            let sample = sample(false);
            Pending {
                endpoint: sample.endpoint,
                request: sample.request,
                receiver,
                labels: sample.labels,
                selected_bit: None,
            }
        };
        inspector.pending = Some(queue(Err("timeout".into())));
        inspector.poll();
        assert_eq!(inspector.snapshot.as_ref().unwrap().raw(0), "FALSE");
        assert!(inspector.previous.is_none());
        inspector.pending = Some(queue(Ok(Values::Bits(vec![true]))));
        inspector.poll();
        assert_eq!(inspector.previous.as_ref().unwrap().raw(0), "FALSE");
        assert_eq!(inspector.snapshot.as_ref().unwrap().raw(0), "TRUE");
        assert!(inspector.error.is_empty());
    }
    #[test]
    fn changed_area_does_not_keep_a_comparison_sample() {
        let mut inspector = Inspector {
            snapshot: Some(sample(false)),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        sender.send(Ok(Values::Bits(vec![true]))).unwrap();
        let mut request = sample(false).request;
        request.unit = 2;
        inspector.pending = Some(Pending {
            endpoint: sample(false).endpoint,
            request,
            receiver,
            labels: sample(false).labels,
            selected_bit: None,
        });
        inspector.poll();
        assert!(inspector.previous.is_none());
    }

    #[test]
    fn wago_input_presets_use_separate_read_only_areas() {
        let digital = input_image_request(1, 12, true).unwrap();
        assert_eq!(
            (digital.function as u8, digital.address, digital.count),
            (2, 0, 12)
        );
        let analog = input_image_request(7, 96, false).unwrap();
        assert_eq!(
            (
                analog.unit,
                analog.function as u8,
                analog.address,
                analog.count
            ),
            (7, 4, 0, 6)
        );
    }
    #[test]
    fn wago_presets_reject_empty_misaligned_or_oversized_images() {
        for (bits, digital) in [
            (0, true),
            (0, false),
            (97, false),
            (513, true),
            (2016, false),
        ] {
            assert!(input_image_request(1, bits, digital).is_err());
        }
        assert!(input_image_request(1, 512, true).is_ok());
        assert!(input_image_request(1, 2000, false).is_ok());
    }

    #[test]
    #[ignore = "requires localhost socket permission; no hardware is contacted"]
    fn worker_reads_fixture_without_relabeling_result_after_settings_change() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = server.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = [0; 12];
            stream.read_exact(&mut request).unwrap();
            assert_eq!(request, [0, 1, 0, 0, 0, 6, 1, 3, 0, 12, 0, 1]);
            stream
                .write_all(&[0, 1, 0, 0, 0, 5, 1, 3, 2, 0, 42])
                .unwrap();
        });
        let mut inspector = Inspector {
            endpoint: endpoint.to_string(),
            address: 12,
            ..Default::default()
        };
        inspector.start();
        inspector.address = 999;
        let deadline = Instant::now() + Duration::from_secs(3);
        while inspector.pending.is_some() && Instant::now() < deadline {
            inspector.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        thread.join().unwrap();
        let snapshot = inspector.snapshot.unwrap();
        assert_eq!(snapshot.request.address, 12);
        assert_eq!(snapshot.endpoint, endpoint);
        assert_eq!(snapshot.values, Values::Registers(vec![42]));
        assert!(inspector.error.is_empty());
    }
    #[test]
    fn direct_read_needs_explicit_endpoint_and_protocol_valid_range() {
        let mut inspector = Inspector::default();
        assert!(inspector.parameters().is_err());
        inspector.endpoint = "127.0.0.1:1502".into();
        assert!(inspector.parameters().is_ok());
        inspector.function = 16;
        assert!(inspector.parameters().is_err());
        inspector.function = 3;
        inspector.count = 126;
        assert!(inspector.parameters().is_err());
        inspector.count = 2;
        inspector.address = 65535;
        assert!(inspector.parameters().is_err());
        assert!(inspector.pending.is_none());
    }
}
