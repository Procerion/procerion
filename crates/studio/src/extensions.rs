use eframe::egui::{self, RichText};
use plc_catalog::{local_package::Candidate, PackageStatus, RuntimeCatalog, RuntimePackage};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};

enum Completed {
    Inspected(Arc<Candidate>),
    Installed(String, PathBuf),
}
#[derive(Default)]
pub struct Extensions {
    selected: Option<String>,
    filter: String,
    path: String,
    preview: Option<Arc<Candidate>>,
    job: Option<mpsc::Receiver<Result<Completed, String>>>,
    trusted: bool,
    message: String,
}
impl Extensions {
    pub fn preview_file(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        self.path = path.display().to_string();
        self.preview = None;
        self.trusted = false;
        self.message = crate::i18n::tr("Leser pakken …").into();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ =
                sender.send(Candidate::inspect(&path).map(|p| Completed::Inspected(Arc::new(p))));
            ctx.request_repaint();
        });
        self.job = Some(receiver);
    }
    fn poll(&mut self, catalog: &mut RuntimeCatalog) {
        let result = self.job.as_ref().map(|job| job.try_recv());
        match result {
            Some(Ok(result)) => {
                self.job = None;
                match result {
                    Ok(Completed::Inspected(candidate)) => {
                        self.preview = Some(candidate);
                        self.message = crate::i18n::tr("Forhåndsvisning klar. Ingen programmer er startet.").into();
                    }
                    Ok(Completed::Installed(id, path)) => {
                        *catalog = crate::packages::discover();
                        self.selected = Some(id);
                        self.preview = None;
                        self.trusted = false;
                        self.message = crate::i18n::format("Installert i {}. Ingen adapter eller runtime er startet.", &[&path.display().to_string()]);
                    }
                    Err(error) => self.message = error,
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.job = None;
                self.message = crate::i18n::tr("Pakkejobben ble avsluttet uten resultat").into();
            }
            _ => {}
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &mut RuntimeCatalog,
    ) -> Option<RuntimePackage> {
        self.poll(catalog);
        if self
            .selected
            .as_ref()
            .is_none_or(|id| !catalog.packages.iter().any(|p| &p.id == id))
        {
            self.selected = catalog.packages.first().map(|p| p.id.clone());
        }
        ui.heading(crate::i18n::tr("Utvidelser"));
        ui.label(crate::i18n::tr(
            "Installer adaptere og enhetsprofiler uten å bygge IDE-en på nytt.",
        ));
        ui.horizontal(|ui| {
            crate::icons::icon(ui, crate::icons::Icon::Catalog);
            ui.strong(crate::i18n::tr("Lokale pakker"));
            ui.add_enabled(false, egui::Button::new(crate::i18n::tr("App Store …")))
                .on_hover_text(crate::i18n::tr(
                    "Katalogtjenesten er planlagt. Lokal installasjon fungerer uten konto.",
                ));
            if ui
                .add_enabled(
                    self.job.is_none(),
                    egui::Button::new(crate::i18n::tr("Oppdater oversikt")),
                )
                .clicked()
            {
                *catalog = crate::packages::discover();
            }
            if let Some(folder) = crate::packages::user_folder() {
                if ui
                    .button(crate::i18n::tr("My package folder"))
                    .on_hover_text(crate::i18n::format("Packages you install go here: {}", &[&folder.display().to_string()]))
                    .clicked()
                {
                    if let Err(error) = crate::user_templates::reveal(&folder) {
                        self.message = error;
                    }
                }
            }
        });
        ui.separator();
        crate::theme::note(ui, crate::i18n::tr("Velg package.toml i en egen pakkemappe. Alle filene i mappen følger med (maks. 512 filer / 64 MiB). Arkivpakker støttes senere."));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 240.).max(100.);
            if ui
                .add_enabled(
                    self.job.is_none(),
                    crate::theme::field(&mut self.path)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Sti til package.toml")))
                        .desired_width(width),
                )
                .changed()
            {
                self.preview = None;
                self.trusted = false;
            }
            if ui
                .add_enabled(
                    self.job.is_none(),
                    egui::Button::new(crate::i18n::tr("Bla gjennom …")),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("Velg package.toml i pakkemappen"))
                    .add_filter("Pakkemanifest", &["toml"])
                    .pick_file()
                {
                    self.preview_file(path, ui.ctx());
                }
            }
            if ui
                .add_enabled(
                    self.job.is_none() && !self.path.trim().is_empty(),
                    egui::Button::new(crate::i18n::tr("Forhåndsvis")),
                )
                .clicked()
            {
                self.preview_file(PathBuf::from(self.path.trim().trim_matches('"')), ui.ctx());
            }
        });
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::tr("Arbeider i bakgrunnen …"));
            });
        }
        if !self.message.is_empty() {
            ui.label(crate::i18n::tr(&self.message));
        }
        for warning in &catalog.warnings {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        ui.separator();
        let scope = ui.id();
        egui::SidePanel::left(scope.with("installed-packages"))
            .default_width(260.)
            .width_range(210. ..=380.)
            .resizable(true)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::header())
                    .inner_margin(8),
            )
            .show_inside(ui, |ui| {
                ui.strong(crate::i18n::tr("Installert / tilgjengelig lokalt"));
                ui.add(
                    crate::theme::field(&mut self.filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Søk etter pakke …")))
                        .desired_width(ui.available_width()),
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("package-list")
                    .show(ui, |ui| {
                        if catalog.packages.is_empty() {
                            ui.label(crate::i18n::tr("Ingen pakker funnet"));
                        }
                        for package in &catalog.packages {
                            if !format!("{} {}", package.id, package.name)
                                .to_lowercase()
                                .contains(&self.filter.to_lowercase())
                            {
                                continue;
                            }
                            let selected = self.preview.is_none()
                                && self.selected.as_ref() == Some(&package.id);
                            ui.horizontal(|ui| {
                                crate::icons::icon(ui, crate::icons::Icon::Device);
                                if ui.selectable_label(selected, package.name_in(crate::i18n::code())).clicked() {
                                    self.selected = Some(package.id.clone());
                                    self.preview = None;
                                    self.trusted = false;
                                }
                            });
                            crate::theme::note(ui, format!("{} · {}", package.version, status(&package.status)));
                            ui.separator();
                        }
                    });
            });
        let mut connect = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(crate::theme::editor()).inner_margin(12)).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("package-details").show(ui, |ui| {
                if let Some(candidate) = self.preview.clone() {
                    ui.colored_label(crate::theme::accent(), crate::i18n::tr("Forhåndsvisning · ikke installert"));
                    package_details(ui, &candidate.package);
                    ui.separator();
                    ui.label(crate::i18n::format("{} filer · {} MiB", &[&(candidate.file_count()).to_string(), &format!("{:.1}", candidate.total_bytes as f64 / (1024. * 1024.))]));
                    crate::theme::note(ui, crate::i18n::format("Kilde: {}", &[&(candidate.source.display()).to_string()]));
                    egui::CollapsingHeader::new(crate::i18n::tr("Filer som installeres")).show(ui, |ui| { for path in candidate.paths() { ui.monospace(path.display().to_string()); } });
                    if let Err(error) = &candidate.executable_ready { ui.label(crate::i18n::format("Adapter på denne maskinen: {}", &[&error.to_string()])); }
                    let duplicate = catalog.packages.iter().any(|p| p.id == candidate.package.id);
                    if duplicate { ui.colored_label(ui.visuals().warn_fg_color, crate::i18n::tr("Pakke-ID finnes allerede. Oppdatering og overskriving er ikke tilgjengelig i denne versjonen.")); }
                    let native = !candidate.package.executables.is_empty();
                    if native {
                        ui.label(crate::i18n::tr("Pakken inneholder en ekstern adapter. Signaturkontroll er ikke implementert."));
                        ui.checkbox(&mut self.trusted, crate::i18n::tr("Jeg stoler på kilden til denne pakken"));
                    }
                    crate::theme::note(ui, crate::i18n::format("Installing copies the package to {}. No program is started.", &[&crate::packages::install_root().display().to_string()]));
                    if ui.add_enabled(self.job.is_none() && !duplicate && (!native || self.trusted), egui::Button::new(crate::i18n::tr("Installer pakke"))).clicked() {
                        let (sender, receiver) = mpsc::channel(); let ctx = ui.ctx().clone();
                        self.message = "Installerer pakken …".into();
                        std::thread::spawn(move || { let id = candidate.package.id.clone(); let _ = sender.send(candidate.install(&crate::packages::install_root()).map(|path| Completed::Installed(id, path))); ctx.request_repaint(); });
                        self.job = Some(receiver);
                    }
                } else if let Some(package) = self.selected.as_ref().and_then(|id| catalog.packages.iter().find(|p| &p.id == id)).or_else(|| catalog.packages.first()) {
                    package_details(ui, package);
                    ui.separator();
                    if package.kind == "service" {
                        if let Some(service) = &package.service {
                            ui.label(local_service_description(package, service));
                        }
                        ui.label(crate::i18n::tr("Studio installerer tjenesten på PLS-en når et program bruker den, og oppdaterer den når pakken er nyere enn den på PLS-en."));
                    } else if package.kind=="integration" {
                        ui.label(crate::i18n::tr("Available through Add device. The engineering interface is provided by Studio; program build and deployment are unavailable."));
                    } else {
                        let ready = package.status == PackageStatus::AdapterReady && package.executable().is_ok();
                        if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Åpne tilkobling"))).on_hover_text(if ready { crate::i18n::tr("Åpner tilkoblingsinnstillinger. Adapteren startes først ved tilkobling.") } else { "Pakken har ingen installert adapter for dette operativsystemet" }).clicked() { connect = Some(package.clone()); }
                    }
                    ui.add_enabled(false, egui::Button::new(crate::i18n::tr("Oppdater / avinstaller …"))).on_hover_text(crate::i18n::tr("Versjonsbytte og avhengighetskontroll er planlagt"));
                } else { ui.label(crate::i18n::tr("Velg en lokal pakke eller bruk Browse for å forhåndsvise en ny.")); }
            });
        });
        connect
    }
}
/// The service's description in Studio's language (`[i18n.<code>] description`), else its own.
fn local_service_description<'a>(package: &'a RuntimePackage, service: &'a plc_catalog::ServicePackage) -> &'a str {
    package
        .i18n
        .get(crate::i18n::code())
        .and_then(|text| text.description.as_deref())
        .unwrap_or(&service.description)
}
fn status(status: &PackageStatus) -> &'static str {
    match status {
        PackageStatus::Planned => crate::i18n::tr("Planlagt"),
        PackageStatus::MetadataOnly => crate::i18n::tr("Kun metadata"),
        PackageStatus::AdapterReady => crate::i18n::tr("Adapter deklarert"),
        PackageStatus::IntegrationReady => crate::i18n::tr("Engineering-integrasjon"),
        PackageStatus::ServiceReady => crate::i18n::tr("Tjeneste for PLS-en"),
        PackageStatus::ToolsReady => crate::i18n::tr("Verktøy for prosjektet"),
    }
}
fn package_details(ui: &mut egui::Ui, package: &RuntimePackage) {
    ui.heading(package.name_in(crate::i18n::code()));
    ui.label(format!("{} · {}", package.id, package.version));
    ui.label(crate::i18n::format("Pakkestatus: {}", &[(status(&package.status))]));
    crate::theme::note(ui, crate::i18n::format("Mappe: {}", &[&(package.directory.display()).to_string()]));
    crate::theme::note(ui, if crate::packages::installed_by_user(package) {
        crate::i18n::tr("Installed by you")
    } else {
        crate::i18n::tr("Comes with Studio")
    });
    ui.separator();
    ui.strong(crate::i18n::tr("Enhetsmodeller og editorfunksjoner"));
    crate::theme::note(ui, crate::i18n::tr("Dette er pakkens erklæringer. Editorstøtte bekrefter ikke kompilering, deploy eller PLC-debugging."));
    if package.devices.is_empty() {
        ui.label(crate::i18n::tr("Ingen enhetsmodeller er deklarert"));
    }
    for device in &package.devices {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(format!("{} · {}", device.vendor, device.name_in(crate::i18n::code())));
            crate::theme::note(ui, format!(
                "{} · {} · {}",
                device.id,
                device.category_in(crate::i18n::code()),
                device.version
            ));
            ui.label(device.description_in(crate::i18n::code()));
            if device.editor.development_only {
                ui.colored_label(crate::theme::accent(), crate::i18n::tr("Utviklingsprofil / offline-editor"));
            }
            egui::Grid::new((&device.id, &device.version, "capabilities"))
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, values) in [
                        (crate::i18n::tr("Språk"), &device.editor.languages),
                        (crate::i18n::tr("Objekter"), &device.editor.objects),
                        (crate::i18n::tr("FBD-blokker"), &device.editor.fbd_blocks),
                        (crate::i18n::tr("Dynamisk timer-PT"), &device.editor.fbd_dynamic_timer_pt),
                        (crate::i18n::tr("LD-blokker"), device.editor.ld_blocks.as_ref().unwrap_or(&device.editor.fbd_blocks)),
                    ] {
                        ui.label(RichText::new(label).strong());
                        ui.label(if values.is_empty() {
                            crate::i18n::tr("Ingen erklært").into()
                        } else {
                            values.join(", ")
                        });
                        ui.end_row();
                    }
                });
        });
    }
    ui.separator();
    ui.strong(crate::i18n::tr("Adaptere per operativsystem"));
    if package.executables.is_empty() {
        ui.label(crate::i18n::tr("Ingen kjørbare adaptere i manifestet"));
    }
    for (os, executable) in &package.executables {
        ui.label(format!("{os}: {executable}"));
    }
    if package.libraries.is_empty() {
        crate::theme::note(ui, crate::i18n::tr("Ingen bibliotekpakker deklarert"));
    } else {
        ui.label(crate::i18n::format("Biblioteker: {}", &[&(package.libraries.join(", ")).to_string()]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn details_and_preview_render_without_starting_an_adapter() {
        let ctx = egui::Context::default();
        let mut panel = Extensions::default();
        let candidate = Candidate::inspect(Path::new(
            "../../packages/org.procerion.openplc/package.toml",
        ))
        .unwrap();
        panel.preview = Some(Arc::new(candidate));
        let mut catalog = RuntimeCatalog::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(panel.show(ui, &mut catalog).is_none());
            });
        });
        assert!(panel.job.is_none());
        assert!(catalog.packages.is_empty());
    }
}
