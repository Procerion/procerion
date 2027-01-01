use eframe::egui;
use procerion_modbus::wago::{self, Discovery};
use std::{
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Scanner {
    pending: Option<mpsc::Receiver<Result<Discovery, String>>>,
    target: Option<(SocketAddr, u8)>,
    result: Option<Discovery>,
    error: String,
    at: Option<Instant>,
    readers: [crate::modbus_view::Inspector; 3],
    read_errors: [String; 3],
    selected_only: [bool; 3],
    pub view: usize,
    pub values_area: usize,
    pub proposals_open: bool,
    pub rack_search: String,
    pub rack: crate::io_rack::Rack,
}
impl Scanner {
    pub fn proposal_scan(&self, endpoint: &str, unit: u8) -> Option<&Discovery> {
        let target = endpoint
            .parse::<SocketAddr>()
            .ok()
            .map(|address| (address, unit));
        if target.is_none() || target != self.target || self.busy() || !self.error.is_empty() {
            return None;
        }
        self.result.as_ref()
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.readers.iter().any(|reader| reader.busy())
    }
    pub fn poll(&mut self) {
        for reader in &mut self.readers {
            reader.poll();
        }
        if self.pending.is_some() {
            let result = match self.pending.as_ref().unwrap().try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Discovery worker closed".into())),
            };
            if let Some(result) = result {
                self.pending = None;
                match result {
                    Ok(value) => {
                        self.result = Some(value);
                        self.at = Some(Instant::now());
                    }
                    Err(error) => self.error = error,
                }
            }
        }
    }
    pub fn show_toolbar(&mut self, ui: &mut egui::Ui, endpoint: &str, unit: u8) {
        self.poll();
        if self.busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let target = endpoint
            .parse::<SocketAddr>()
            .ok()
            .map(|address| (address, unit));
        if ui.add_enabled(target.is_some() && self.pending.is_none() && !self.readers.iter().any(|reader|reader.busy()),egui::Button::new(crate::i18n::tr("Remote Scan")))
            .on_hover_text(crate::i18n::tr("Read WAGO identity, process-image sizes and rack descriptors. Does not change the project or device.")).clicked() {
            let (address,unit)=target.unwrap();
            let (sender,receiver)=mpsc::sync_channel(1);
            match std::thread::Builder::new().name("wago-discovery".into()).spawn(move||{
                let _=sender.send(wago::discover(address,unit).map_err(|e|e.to_string()));
            }) {
                Ok(_)=>{self.pending=Some(receiver);self.target=target;self.result=None;self.at=None;self.error.clear();self.readers=Default::default();self.read_errors=Default::default();},
                Err(error)=>self.error=error.to_string(),
            }
        }
        if self.target != target {
            return;
        }

        if self.pending.is_some() {
            ui.label(crate::i18n::tr("Reading device…"));
        }
        if !self.error.is_empty() {
            ui.colored_label(crate::theme::error(), &self.error);
        }
        if let Some(scan) = &self.result {
            crate::theme::note(ui, crate::i18n::format("FW {}.{} (index {}) · {} modules · scan {} s ago", &[&(scan.firmware[0]).to_string(), &(scan.firmware[1]).to_string(), &(scan.firmware[2]).to_string(), &(scan.modules.len()).to_string(), &(self.at.map_or(0,|at|at.elapsed().as_secs())).to_string()]))
                .on_hover_text(crate::i18n::format("Word output/input bits: {} / {}\nDigital output/input bits: {} / {}\nI/O error: {} / {}\nHistorical scan; terminal identity and scaling require confirmation.", &[&(scan.sizes[0]).to_string(), &(scan.sizes[1]).to_string(), &(scan.sizes[2]).to_string(), &(scan.sizes[3]).to_string(), &(scan.errors[0]).to_string(), &(scan.errors[1]).to_string()]));
            if scan.errors != [0, 0] {
                ui.colored_label(
                    crate::theme::error(),
                    crate::i18n::format("I/O error {} / {}", &[&(scan.errors[0]).to_string(), &(scan.errors[1]).to_string()]),
                );
            }
        } else if !self.busy() && self.error.is_empty() {
            ui.weak(crate::i18n::tr("Not scanned"));
        }
    }
    pub fn display_scan(&self, endpoint: &str, unit: u8) -> Option<&Discovery> {
        let target = endpoint
            .parse::<SocketAddr>()
            .ok()
            .map(|address| (address, unit));
        if target.is_some() && target == self.target {
            self.result.as_ref()
        } else {
            None
        }
    }
    pub fn show_values(
        &mut self,
        ui: &mut egui::Ui,
        endpoint: &str,
        unit: u8,
        selected_slot: &mut u16,
    ) {
        let target = endpoint
            .parse::<SocketAddr>()
            .ok()
            .map(|address| (address, unit));
        ui.strong(crate::i18n::tr("Process area"));
        crate::theme::view_tabs(ui, &mut self.values_area, &["Digital inputs", "Raw words", "Digital outputs"], "Areas are independent historical samples, not a simultaneous process snapshot. Reads do not confirm physical terminal identity.");
        ui.add_space(4.);
        if target.is_none() || target != self.target || self.result.is_none() {
            ui.weak(crate::i18n::tr("Run Remote Scan to read this coupler's process image."));
            return;
        }

        if let Some(scan) = &self.result {
            for (index, title, bits, digital, output) in [
                (
                    0,
                    "Digital inputs · including diagnostics",
                    scan.sizes[3],
                    true,
                    false,
                ),
                (
                    1,
                    "Word-based inputs · raw / unscaled",
                    scan.sizes[1],
                    false,
                    false,
                ),
                (
                    2,
                    "Digital outputs · readback only",
                    scan.sizes[2],
                    true,
                    true,
                ),
            ] {
                if index != self.values_area {
                    continue;
                }
                ui.push_id(index,|ui| {
                    let positions=if output {scan.digital_output_positions()} else {scan.digital_input_positions()};
                    if digital && positions.is_none() {self.selected_only[index]=false;}
                    ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.readers[index].busy() && bits>0,egui::Button::new(crate::i18n::tr("Read once")))
                        .on_hover_text(crate::i18n::tr("Read this area without clearing the other area's values or comparison history.")).clicked() {
                        let positions=if output {scan.digital_output_positions()} else {scan.digital_input_positions()};
                        let labels=if digital {positions.map(|positions|positions.into_iter().map(|(slot,bit)|format!("Slot {slot} · {} bit {bit} (role unverified)",if output {"output"} else {"input"})).collect()).unwrap_or_default()} else {Vec::new()};
                        let result=if output {self.readers[index].read_output_image(endpoint,unit,bits,labels)} else {self.readers[index].read_input_image(endpoint,unit,bits,digital,labels)};
                        self.read_errors[index]=result.err().unwrap_or_default();
                    }

                        if digital {ui.add_enabled(positions.is_some(),egui::Checkbox::new(&mut self.selected_only[index],"Selected module only")).on_hover_text(crate::i18n::format("Slot {}. Filtering does not change read addresses or comparison history.", &[&(*selected_slot).to_string()]));}
                        let rows:Option<Vec<_>>=if digital && self.selected_only[index] {positions.as_ref().map(|positions|positions.iter().enumerate().filter(|(_,position)|position.0==usize::from(*selected_slot)).map(|(row,_)|row).collect())} else {None};
                        self.readers[index].export_menu(ui,rows.as_deref());
                        crate::theme::note(ui, "Info").on_hover_text(if output {crate::i18n::tr("Output image readback does not confirm terminal state.")} else if digital {"Digital inputs include feedback/diagnostics; terminal roles require confirmation."} else {"Raw words have no confirmed channel or engineering-unit scaling."});
                    });
                    crate::theme::note(ui, title);
                    if bits==0 {ui.weak(crate::i18n::tr("No values reported in this area."));}
                    if digital && positions.is_none() {ui.weak(crate::i18n::tr("Slot positions unavailable; showing raw addresses."));}
                    if !self.read_errors[index].is_empty() {ui.colored_label(crate::theme::error(),&self.read_errors[index]);}
                    let rows:Option<Vec<_>>=if digital && self.selected_only[index] {positions.as_ref().map(|positions|positions.iter().enumerate().filter(|(_,position)|position.0==usize::from(*selected_slot)).map(|(row,_)|row).collect())} else {None};
                    self.readers[index].show_values(ui,rows.as_deref());
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_value_areas_preserves_results_and_never_starts_reads() {
        let mut scanner = queued("127.0.0.1:502", 2);
        scanner.poll();
        scanner.read_errors[0] = "input sample context".into();
        scanner.read_errors[2] = "output sample context".into();
        let ctx = egui::Context::default();
        let mut slot = 1;
        for area in 0..3 {
            scanner.values_area = area;
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    scanner.show_values(ui, "127.0.0.1:502", 1, &mut slot)
                });
            });
            assert!(!scanner.busy());
        }
        assert_eq!(scanner.result.as_ref().unwrap().modules.len(), 2);
        assert_eq!(scanner.read_errors[0], "input sample context");
        assert_eq!(scanner.read_errors[2], "output sample context");
    }

    fn queued(endpoint: &str, count: usize) -> Scanner {
        let (sender, receiver) = mpsc::sync_channel(1);
        sender
            .send(Ok(Discovery {
                firmware: [1, 6, 11],
                sizes: [0, 0, 0, 0],
                errors: [0, 0],
                modules: vec![466; count],
            }))
            .unwrap();
        Scanner {
            pending: Some(receiver),
            target: Some((endpoint.parse().unwrap(), 1)),
            ..Default::default()
        }
    }
    #[test]
    fn separate_couplers_keep_their_own_worker_results_even_with_same_local_id() {
        let mut scanners = std::collections::BTreeMap::from([
            ((1u64, 1u64), queued("127.0.0.1:502", 2)),
            ((2, 1), queued("127.0.0.2:502", 3)),
        ]);
        for scanner in scanners.values_mut() {
            scanner.poll();
        }
        assert_eq!(scanners[&(1, 1)].result.as_ref().unwrap().modules.len(), 2);
        assert_eq!(scanners[&(2, 1)].result.as_ref().unwrap().modules.len(), 3);
        assert_ne!(scanners[&(1, 1)].target, scanners[&(2, 1)].target);
        assert!(scanners.values().all(|scanner| !scanner.busy()));
    }
    #[test]
    fn disconnected_worker_reaches_error_state_without_visible_panel() {
        let (sender, receiver) = mpsc::sync_channel(1);
        drop(sender);
        let mut scanner = Scanner {
            pending: Some(receiver),
            ..Default::default()
        };
        scanner.poll();
        assert!(!scanner.busy());
        assert!(scanner.error.contains("closed"));
    }
}
