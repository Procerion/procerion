use eframe::egui;
use plc_catalog::device_library::{self, Preview, Repository};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
enum Outcome {
    Preview(Preview),
    Installed(Repository, usize),
}
pub struct DevicePanel {
    path: String,
    root: PathBuf,
    repository: Option<Repository>,
    preview: Option<Preview>,
    pending: Option<mpsc::Receiver<Result<Outcome, String>>>,
    message: String,
    search: String,
    selected: Option<usize>,
}
impl Default for DevicePanel {
    fn default() -> Self {
        let root = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(plc_studio::state::path("device-library"));
        let (repository, message) = match Repository::open(root.clone()) {
            Ok(repository) => (Some(repository), String::new()),
            Err(error) => (None, error),
        };
        Self {
            path: String::new(),
            root,
            repository,
            preview: None,
            pending: None,
            message,
            search: String::new(),
            selected: None,
        }
    }
}
impl DevicePanel {
    pub fn channel_definitions(
        &self,
        hash: &str,
    ) -> Result<Vec<plc_catalog::device_library::ProcessChannel>, String> {
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("Invalid description hash".into());
        }
        let bytes = std::fs::read(self.root.join("sources").join(format!("{hash}.xml")))
            .map_err(|error| error.to_string())?;
        // Source identity is verified before interpreting vendor metadata.
        if !plc_catalog::device_library::source_matches(&bytes, hash) {
            return Err("Description hash mismatch".into());
        }
        plc_catalog::device_library::process_channels(&bytes)
    }
    fn work(&mut self, operation: impl FnOnce() -> Result<Outcome, String> + Send + 'static) {
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("device-library-import".into())
            .spawn(move || {
                let _ = sender.send(operation());
            }) {
            Ok(_) => {
                self.pending = Some(receiver);
                self.message.clear();
            }
            Err(error) => self.message = error.to_string(),
        }
    }
    fn poll(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Device description worker closed unexpectedly".into())
            }
        };
        self.pending = None;
        match result {
            Ok(Outcome::Preview(preview)) => self.preview = Some(preview),
            Ok(Outcome::Installed(repository, added)) => {
                self.repository = Some(repository);
                self.selected = None;
                self.message = crate::i18n::format(
                    "{} nye beskrivelser installert. Identiske kilder er slått sammen.",
                    &[&added.to_string()],
                );
            }
            Err(error) => self.message = error,
        }
    }
    pub fn selected_entry(&self) -> Option<plc_catalog::device_library::Entry> {
        self.selected
            .and_then(|index| self.repository.as_ref()?.entries.get(index).cloned())
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll();
        ui.heading(crate::i18n::tr("Enhetsbeskrivelser"));
        ui.weak(crate::i18n::tr("Passivt repository: enhetsmetadata og original XML. Ingen drivere eller kodebiblioteker aktiveres."));
        ui.weak(crate::i18n::tr("Enhetsbeskrivelser importert fra produsentfiler. Procerions egen modulkatalog med tegninger hentes og vises i enhetsvisningen."));
        crate::theme::note(ui, self.root.display().to_string());
        let busy = self.pending.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add(
                        crate::theme::field(&mut self.path)
                            .hint_text(crate::theme::hint(".package / .zip / .devdesc.xml"))
                            .desired_width((ui.available_width() - 250.).max(100.)),
                    )
                    .changed()
                {
                    self.preview = None;
                }
                if ui.button(crate::i18n::tr("Bla gjennom …")).clicked() {
                    let mut dialog = rfd::FileDialog::new()
                        .add_filter("Device packages", &["package", "zip", "xml"]);
                    let current = Path::new(self.path.trim().trim_matches('"'));
                    if let Some(parent) = current.parent().filter(|path| path.is_dir()) {
                        dialog = dialog.set_directory(parent);
                    } else if Path::new("3rd-party").is_dir() {
                        dialog = dialog.set_directory("3rd-party");
                    }
                    if let Some(path) = dialog.pick_file() {
                        self.path = path.display().to_string();
                        self.preview = None;
                    }
                }
                if ui
                    .add_enabled(
                        !self.path.trim().is_empty(),
                        egui::Button::new(crate::i18n::tr("Les og forhåndsvis")),
                    )
                    .clicked()
                {
                    let path = PathBuf::from(self.path.trim().trim_matches('"'));
                    self.preview = None;
                    self.work(move || device_library::inspect(&path).map(Outcome::Preview));
                }
            });
        });
        if busy {
            ui.spinner();
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if let Some(preview) = &self.preview {
            ui.label(crate::i18n::format("{} · {} XML · {} devices · {} rejected", &[&preview.origin.to_string(), &(preview.documents.len()).to_string(), &(preview.count()).to_string(), &preview.rejected.to_string()]));
            egui::CollapsingHeader::new(crate::i18n::tr("Importmerknader")).show(ui, |ui| {
                for warning in &preview.warnings {
                    ui.label(warning);
                }
            });
            if ui
                .add_enabled(
                    !busy && self.repository.is_some(),
                    egui::Button::new(crate::i18n::tr("Installer i enhetsbeskrivelsene")),
                )
                .clicked()
            {
                let preview = self.preview.take().unwrap();
                let root = self.root.clone();
                self.work(move || {
                    let mut repository = Repository::open(root)?;
                    let added = repository.install(preview)?;
                    Ok(Outcome::Installed(repository, added))
                });
            }
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                crate::theme::field(&mut self.search)
                    .hint_text(crate::theme::hint(crate::i18n::tr(
                        "Søk etter navn, leverandør, ID, versjon eller pakke …",
                    )))
                    .desired_width((ui.available_width() - 100.).max(100.)),
            );
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(crate::i18n::tr("Last inn på nytt")),
                )
                .clicked()
            {
                match Repository::open(self.root.clone()) {
                    Ok(repository) => {
                        self.repository = Some(repository);
                        self.message.clear();
                        self.selected = None;
                    }
                    Err(error) => self.message = error,
                }
            }
        });
        let Some(repository) = &self.repository else {
            return;
        };
        let matches: Vec<_> = repository
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.matches(&self.search))
            .collect();
        crate::theme::note(ui, format!("{} / {}", matches.len(), repository.entries.len()));
        egui::Frame::new()
            .stroke(egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgb(61, 78, 96),
            ))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let columns = [0.46, 0.16, 0.16, 0.22];
                crate::theme::table_row(
                    ui,
                    &[
                        crate::i18n::tr("Navn"),
                        crate::i18n::tr("Leverandør"),
                        crate::i18n::tr("Versjon"),
                        "Device ID",
                    ],
                    &columns,
                    0,
                    false,
                    true,
                );
                egui::ScrollArea::vertical()
                    .id_salt("device-library-results")
                    .auto_shrink([false, true])
                    .max_height((ui.available_height() * 0.55).max(120.))
                    .show_rows(ui, 28., matches.len(), |ui, rows| {
                        for row in rows {
                            let (index, entry) = matches[row];
                            if crate::theme::table_row(
                                ui,
                                &[
                                    &entry.device.name,
                                    &entry.device.vendor,
                                    &entry.device.version,
                                    &entry.device.id,
                                ],
                                &columns,
                                row,
                                self.selected == Some(index),
                                false,
                            )
                            .clicked()
                            {
                                self.selected = Some(index);
                            }
                        }
                    });
            });
        if let Some(entry) = self
            .selected
            .and_then(|index| repository.entries.get(index))
        {
            ui.separator();
            ui.strong(&entry.device.name);
            ui.label(format!(
                "{} · {}",
                entry.device.vendor, entry.device.version
            ));
            ui.monospace(format!(
                "Type {} / ID {}",
                entry.device.device_type, entry.device.id
            ));
            ui.monospace(format!("SHA-256 {}", entry.source_hash));
            egui::ScrollArea::vertical()
                .id_salt("device-library-details")
                .max_height(120.)
                .show(ui, |ui| {
                    for origin in &entry.origins {
                        ui.label(origin);
                    }
                    crate::theme::note(ui, 
                        repository
                            .root
                            .join("sources")
                            .join(format!("{}.xml", entry.source_hash))
                            .display()
                            .to_string(),
                    );
                });
            ui.weak(crate::i18n::tr(
                "Metadata gir ikke bekreftet kompatibilitet, kanal-mapping eller runtime-støtte.",
            ));
        }
    }
}
