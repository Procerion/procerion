use super::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Information {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub customer: String,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub responsible: String,
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub notes: String,
    /// The rules of the static analysis switched off (Studio 0.999.333), by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analysis_off: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<Document>,
    /// The CNC setup of projects before Studio 0.999.321, read only to move it to the CNC
    /// tool's data ([`crate::project_tools::migrate`]).
    #[serde(default, skip_serializing)]
    pub motion: Option<toml::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visu: Option<plc_studio::visu_design::Design>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visualizations: Vec<crate::visualizations::Visualization>,
    /// The data of project tools (Studio 0.999.321), by `<package>/<tool>`: the tool's own,
    /// never read by Studio (`plc_runtime_client::project_tool`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tools: std::collections::BTreeMap<String, toml::Value>,
    /// The tests of the test manager (Studio 0.999.334). Last: an array of tables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<crate::test_manager::TestCase>,
    /// The settings of protection relays, drives and the like (Studio 0.999.363).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device_settings: Vec<crate::device_settings::Stored>,
    /// The diagrams are written as pages for the electrical design (Studio 0.999.374).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagrams: Option<crate::diagram_export::Settings>,
}
impl Information {
    pub(super) fn new(name: String) -> Self {
        use sha2::{Digest, Sha256};
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nonce = format!(
            "{:?}:{}:{}",
            std::time::SystemTime::now(),
            std::process::id(),
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let hash = format!("{:x}", Sha256::digest(nonce.as_bytes()));
        Self {
            id: format!("prj-{}", &hash[..32]),
            name,
            customer: String::new(),
            site: String::new(),
            responsible: String::new(),
            contact: String::new(),
            revision: String::new(),
            status: String::new(),
            description: String::new(),
            notes: String::new(),
            analysis_off: Vec::new(),
            tests: Vec::new(),
            device_settings: Vec::new(),
            diagrams: None,
            documents: Vec::new(),
            motion:None,
            visu:None,
            visualizations: Vec::new(),
            tools: Default::default(),
        }
    }
    pub(super) fn validate(&self) -> Result<(), String> {
        crate::project_tools::validate(&self.tools)?;
        crate::device_settings::validate(&self.device_settings)?;
        if let Some(visu) = &self.visu { visu.validate()?; }
        crate::visualizations::validate(&self.visualizations)?;
        if self.visu.is_some() && !self.visualizations.is_empty() {
            return Err("A project has either one legacy Visu design or visualizations".into());
        }
        if self.id.len() != 36
            || !self.id.starts_with("prj-")
            || !self.id[4..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid project information ID".into());
        }
        for (label, value, limit) in [
            (crate::i18n::tr("Name"), &self.name, 256),
            ("Customer", &self.customer, 256),
            ("Site", &self.site, 256),
            ("Responsible", &self.responsible, 256),
            ("Contact", &self.contact, 512),
            ("Revision", &self.revision, 128),
            ("Status", &self.status, 128),
            (crate::i18n::tr("Description"), &self.description, 8192),
            (crate::i18n::tr("Notes"), &self.notes, 16384),
        ] {
            if value.chars().count() > limit || value.contains('\0') {
                return Err(format!(
                    "Project information: {label} exceeds its limit or contains a null character"
                ));
            }
        }
        if self.documents.len() > 128 {
            return Err("At most 128 project document references are supported".into());
        }
        for document in &self.documents {
            document.validate()?;
        }
        let total: u64 = self.documents.iter().map(Document::embedded_size).sum();
        if total > MAX_DOCUMENTS_BYTES {
            return Err(format!(
                "Embedded documents total {}; a project holds at most {}",
                readable_size(total),
                readable_size(MAX_DOCUMENTS_BYTES)
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    pub title: String,
    /// The file name of an embedded document, or a path for a reference.
    pub path: String,
    /// The document itself, so the project carries it to another computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<Embedded>,
}
/// A file stored in the project as base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Embedded {
    pub sha256: String,
    pub data: String,
}
/// Largest document that is embedded in a project.
pub(super) const MAX_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;
/// Largest total of embedded documents in one project.
pub(super) const MAX_DOCUMENTS_BYTES: u64 = 24 * 1024 * 1024;
/// File types that are saved, never opened, because opening them runs code.
const RUNNABLE: &[&str] = &[
    "exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi",
    "msp", "scr", "pif", "lnk", "url", "hta", "cpl", "jar", "reg", "inf", "scf", "msc", "sh",
    "app", "command", "desktop", "appref-ms", "application", "gadget", "dll", "sys",
];
impl Embedded {
    fn size(&self) -> u64 {
        let padding = self.data.bytes().rev().take_while(|&byte| byte == b'=').count();
        (self.data.len() / 4 * 3).saturating_sub(padding) as u64
    }
    fn validate(&self) -> Result<(), String> {
        if self.sha256.len() != 64
            || !self.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            || self.data.len() as u64 > MAX_DOCUMENT_BYTES.div_ceil(3) * 4
            || !self.data.len().is_multiple_of(4)
            || !self
                .data
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
        {
            return Err("An embedded project document is damaged".into());
        }
        Ok(())
    }
    /// The file's bytes, checked against the fingerprint.
    fn bytes(&self) -> Result<Vec<u8>, String> {
        use sha2::{Digest, Sha256};
        let bytes = plc_studio::visu_image::decode_base64(&self.data)
            .ok_or("An embedded project document is damaged")?;
        if !format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(&self.sha256) {
            return Err("An embedded project document does not match its fingerprint".into());
        }
        Ok(bytes)
    }
}
/// A size in bytes for people.
fn readable_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
impl Document {
    /// Reads `file` into a new embedded document named after it.
    pub(super) fn embedded(file: &std::path::Path) -> Result<Self, String> {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .and_then(|handle| handle.take(MAX_DOCUMENT_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|error| format!("{}: {error}", file.display()))?;
        if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(format!(
                "{} is larger than {} and cannot be embedded",
                file.display(),
                readable_size(MAX_DOCUMENT_BYTES)
            ));
        }
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            title: name.clone(),
            path: name,
            file: Some(Embedded {
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                data: plc_studio::visu_image::encode_base64(&bytes),
            }),
        })
    }
    /// Embeds the file a reference points to. Returns the number of bytes embedded.
    pub(super) fn embed(&mut self, project: Option<&std::path::Path>) -> Result<u64, String> {
        if self.file.is_some() {
            return Ok(0);
        }
        let file = self
            .resolved(project)
            .ok_or_else(|| format!("document «{}» has no usable path", self.title))?;
        let embedded = Self::embedded(&file)?;
        let size = embedded.file.as_ref().map_or(0, Embedded::size);
        if self.title.trim().is_empty() {
            self.title = embedded.title;
        }
        self.path = embedded.path;
        self.file = embedded.file;
        Ok(size)
    }
    /// Bytes this document adds to the project.
    pub(super) fn embedded_size(&self) -> u64 {
        self.file.as_ref().map_or(0, Embedded::size)
    }
    /// Writes an embedded document to a private temporary folder under its own name.
    fn extract(&self) -> Result<std::path::PathBuf, String> {
        let file = self.file.as_ref().ok_or("The document is not embedded")?;
        let directory = std::env::temp_dir()
            .join("procerion-documents")
            .join(&file.sha256[..16]);
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let path = directory.join(&self.path);
        std::fs::write(&path, file.bytes()?).map_err(|error| error.to_string())?;
        Ok(path)
    }
    /// Whether opening the document would run it rather than show it.
    fn runnable(&self) -> bool {
        std::path::Path::new(&self.path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                RUNNABLE
                    .iter()
                    .any(|runnable| extension.eq_ignore_ascii_case(runnable))
            })
    }
    fn validate(&self) -> Result<(), String> {
        if self.title.chars().count() > 256
            || self.path.chars().count() > 4096
            || self.title.chars().any(char::is_control)
            || self.path.chars().any(char::is_control)
            || self.path.contains("://")
        {
            return Err("Document references require a local file path and a title of at most 256 characters".into());
        }
        if let Some(file) = &self.file {
            file.validate()?;
            let name = std::path::Path::new(&self.path);
            if self.path.is_empty()
                || name.file_name().is_none_or(|own| own != name.as_os_str())
                || self.path.contains(['/', '\\', ':'])
                || self.path == ".."
            {
                return Err("An embedded document needs a plain file name".into());
            }
        }
        Ok(())
    }
    fn selected(file: &std::path::Path, project: Option<&std::path::Path>) -> Self {
        let title = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = project
            .and_then(std::path::Path::parent)
            .and_then(|base| file.strip_prefix(base).ok())
            .unwrap_or(file);
        Self {
            title,
            path: path.to_string_lossy().into_owned(),
            file: None,
        }
    }
    fn resolved(&self, project: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        if self.path.trim().is_empty() || self.file.is_some() || self.validate().is_err() {
            return None;
        }
        let path = std::path::Path::new(&self.path);
        if path.is_absolute() {
            Some(path.to_owned())
        } else {
            project
                .and_then(std::path::Path::parent)
                .map(|base| base.join(path))
        }
    }
}
/// Opens a file with the program the operating system associates with it.
fn open_with_system(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer.exe");
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open {}: {error}", path.display()))
}
fn documents_ui(
    ui: &mut egui::Ui,
    documents: &mut Vec<Document>,
    project: Option<&std::path::Path>,
) {
    ui.separator();
    ui.heading(crate::i18n::tr("Documents"));
    let total: u64 = documents.iter().map(Document::embedded_size).sum();
    ui.weak(crate::i18n::format("Files are embedded in the project, so they travel with it. At most {} per file and {} in total; {} used.", &[&(readable_size(MAX_DOCUMENT_BYTES)).to_string(), &(readable_size(MAX_DOCUMENTS_BYTES)).to_string(), &(readable_size(total)).to_string()]));
    let message_id = egui::Id::unique("project-documents-message");
    let mut message: Option<String> = None;
    let mut remove = None;
    for (index, document) in documents.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::format("Document {}", &[&(index + 1).to_string()]));
                    if ui
                        .small_button(crate::i18n::tr("Remove"))
                        .on_hover_text(crate::i18n::tr("Remove the document from the project"))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
                ui.label(crate::i18n::tr("Title"));
                ui.add(
                    crate::theme::field(&mut document.title)
                        .char_limit(256)
                        .desired_width(f32::INFINITY),
                );
                if document.file.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::format("📎 {} · {} · embedded", &[&document.path.to_string(), &(readable_size(document.embedded_size())).to_string()]));
                        let runnable = document.runnable();
                        if ui
                            .add_enabled(!runnable, egui::Button::new(crate::i18n::tr("Open")))
                            .on_disabled_hover_text(
                                crate::i18n::tr("Programs and scripts are not opened from a project. Save the file and check it first."),
                            )
                            .clicked()
                        {
                            if let Err(error) =
                                document.extract().and_then(|path| open_with_system(&path))
                            {
                                message = Some(error);
                            }
                        }
                        if ui.button(crate::i18n::tr("Save as…")).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(&document.path)
                                .save_file()
                            {
                                message = Some(
                                    match document
                                        .file
                                        .as_ref()
                                        .unwrap()
                                        .bytes()
                                        .and_then(|bytes| {
                                            std::fs::write(&path, bytes)
                                                .map_err(|error| error.to_string())
                                        }) {
                                        Ok(()) => format!("Saved {}", path.display()),
                                        Err(error) => error,
                                    },
                                );
                            }
                        }
                        if ui.button(crate::i18n::tr("Replace…")).clicked() {
                            if let Some(file) = rfd::FileDialog::new().pick_file() {
                                match Document::embedded(&file) {
                                    Ok(replacement) => {
                                        document.path = replacement.path;
                                        document.file = replacement.file;
                                    }
                                    Err(error) => message = Some(error),
                                }
                            }
                        }
                    });
                    return;
                }
                ui.label(crate::i18n::tr("File path"));
                ui.add(
                    crate::theme::field(&mut document.path)
                        .char_limit(4096)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(220, 140, 40), crate::i18n::tr("Not embedded"))
                        .on_hover_text(crate::i18n::tr("The project only points to this file. It is missing on other computers until you embed it."));
                    if ui.button(crate::i18n::tr("Browse…")).clicked() {
                        if let Some(file) = rfd::FileDialog::new().pick_file() {
                            let selected = Document::selected(&file, project);
                            document.path = selected.path;
                            if document.title.trim().is_empty() {
                                document.title = selected.title;
                            }
                        }
                    }
                    if let Some(resolved) = document.resolved(project) {
                        if ui
                            .add_enabled(resolved.is_file(), egui::Button::new(crate::i18n::tr("Embed")))
                            .on_disabled_hover_text(crate::i18n::tr("The file was not found"))
                            .clicked()
                        {
                            if let Err(error) = document.embed(project) {
                                message = Some(error);
                            }
                        }
                        ui.label("ⓘ").on_hover_text(resolved.display().to_string());
                    } else {
                        ui.weak(crate::i18n::tr("Choose a file or enter a valid path."));
                    }
                });
                if let Err(error) = document.validate() {
                    ui.colored_label(crate::theme::error(), error);
                }
            });
        });
    }
    if let Some(index) = remove {
        documents.remove(index);
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(documents.len() < 128, egui::Button::new(crate::i18n::tr("Add file…")))
            .clicked()
        {
            if let Some(file) = rfd::FileDialog::new().pick_file() {
                match Document::embedded(&file) {
                    Ok(document)
                        if total + document.embedded_size() <= MAX_DOCUMENTS_BYTES =>
                    {
                        documents.push(document)
                    }
                    Ok(_) => {
                        message = Some(format!(
                            "The project already holds {} of documents; at most {} fit.",
                            readable_size(total),
                            readable_size(MAX_DOCUMENTS_BYTES)
                        ))
                    }
                    Err(error) => message = Some(error),
                }
            }
        }
        if ui
            .add_enabled(documents.len() < 128, egui::Button::new(crate::i18n::tr("Add reference")))
            .on_hover_text(crate::i18n::tr("Point to a file without embedding it, for example on a shared drive"))
            .clicked()
        {
            documents.push(Document {
                title: String::new(),
                path: String::new(),
                file: None,
            });
        }
    });
    if let Some(message) = message {
        ui.ctx().data_mut(|data| data.insert_temp(message_id, message));
    }
    if let Some(message) = ui.ctx().data(|data| data.get_temp::<String>(message_id)) {
        ui.horizontal_wrapped(|ui| {
            ui.label(&message);
            if ui
                .small_button("×")
                .on_hover_text(crate::i18n::tr("Skjul meldingen"))
                .clicked()
            {
                ui.ctx().data_mut(|data| data.remove::<String>(message_id));
            }
        });
    }
}
impl Studio {
    /// The Versions window (Studio 0.999.265), shown from every tab and the File menu.
    pub(super) fn versions_window(&mut self, ctx: &egui::Context) {
        let unsaved = self.project_git.is_open() && self.project_dirty;
        if self.project_git.show(ctx, self.project_path.as_deref(), unsaved) {
            let previous_message = self.project_message.clone();
            let saved = self.save_project(false);
            let result = if saved {
                self.project_dirty = self.has_unsaved_changes();
                self.dirty_checked = None;
                Ok(())
            } else if self.project_message != previous_message {
                Err(self.project_message.clone())
            } else {
                Err("Save cancelled. No Git action was performed.".into())
            };
            self.project_git
                .save_finished(self.project_path.as_deref(), result);
        }
        if let Some((path, name)) = self.project_git.take_open_copy() {
            if self.runtime.busy() || self.instances.iter().any(|d| d.runtime.busy()) {
                self.project_message = "Wait for the current runtime operation to finish.".into();
            } else {
                self.pending_template = Some(crate::project_templates::Prepared {
                    project: Some(path),
                    tools: Vec::new(),
                    runtime_io: Default::default(),
                    name,
                    main: String::new(),
                    device_main: Default::default(),
                    hardware: Vec::new(),
                    objects: Vec::new(),
                    catalog: Vec::new(),
                });
                self.pending_new = true;
                if !self.has_unsaved_changes() {
                    self.finish_project_change();
                }
            }
        }
    }
    pub(super) fn project_information_ui(&mut self, ui: &mut egui::Ui) {
        crate::page::header(
            ui,
            crate::icons::Icon::Project,
            crate::i18n::tr("Project information"),
            "",
            crate::i18n::tr("Project details are saved with the project. Use Ctrl+S to save your changes."),
            |ui| {
            self.project_report_menu(ui);
            if ui
                .button(crate::i18n::tr("Versions…"))
                .on_hover_text(crate::i18n::tr("Saved versions of the project, compare, synchronize with a server"))
                .clicked()
            {
                self.project_git.open(self.project_path.as_deref());
            }
        });
        self.report_pdf.show_status(ui);
        if self.project_message.starts_with("Report") {
            ui.label(&self.project_message);
        }
        ui.separator();
        if self.project_info.is_none() {
            ui.label(crate::i18n::tr("Add a project identity and details for documentation and future reports."));
            if ui.button(crate::i18n::tr("Add project information")).clicked() {
                self.project_info = Some(Information::new(self.project_name()));
            }
            return;
        }
        let project_path = self.project_path.clone();
        egui::ScrollArea::vertical()
            .id_salt("project-information")
            .show(ui, |ui| {
                let info = self.project_info.as_mut().unwrap();
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::tr("Project ID"));
                    ui.monospace(&info.id);
                    if ui.small_button(crate::i18n::tr("Copy")).on_hover_text(crate::i18n::tr("Copy the stable project ID")).clicked() {
                        ui.ctx().copy_text(info.id.clone());
                    }
                });
                ui.weak(crate::i18n::tr("The ID stays the same when the project is renamed or saved to another location."));
                ui.add_space(12.0);
                let field_width = (ui.available_width() - 150.0).clamp(100.0, 480.0);
                egui::Grid::new("project-information-fields").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                    for (label, value, limit) in [
                        ("Project name", &mut info.name, 256), ("Customer", &mut info.customer, 256),
                        ("Site / installation", &mut info.site, 256), ("Responsible", &mut info.responsible, 256),
                        ("Contact", &mut info.contact, 512), ("Revision", &mut info.revision, 128),
                        ("Status", &mut info.status, 128),
                    ] {
                        ui.label(crate::i18n::tr(label));
                        ui.add(crate::theme::field(value).char_limit(limit).desired_width(field_width));
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                crate::theme::note(ui, crate::i18n::tr("The revision is your own label, for drawings and reports. Saved versions of the project are under «Versions…» above."));
                ui.add_space(12.0);
                ui.label(crate::i18n::tr("Description"));
                ui.add(egui::TextEdit::multiline(&mut info.description).char_limit(8192).desired_rows(3).desired_width(f32::INFINITY));
                ui.add_space(8.0);
                ui.label(crate::i18n::tr("Notes"));
                ui.add(egui::TextEdit::multiline(&mut info.notes).char_limit(16384).desired_rows(3).desired_width(f32::INFINITY));
                documents_ui(ui, &mut info.documents, project_path.as_deref());
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_follow_project_folder_and_preserve_external_paths() {
        let base = std::env::temp_dir().join("procerion-reference-test");
        let first = base.join("Solar/Solar.procerion");
        let file = base.join("Solar/docs/IØ.pdf");
        let reference = Document::selected(&file, Some(&first));
        assert_eq!(
            std::path::Path::new(&reference.path),
            std::path::Path::new("docs/IØ.pdf")
        );
        assert_eq!(reference.resolved(Some(&first)).unwrap(), file);
        let moved = base.join("Archive/Solar/Renamed.procerion");
        assert_eq!(
            reference.resolved(Some(&moved)).unwrap(),
            base.join("Archive/Solar/docs/IØ.pdf")
        );
        assert!(reference.resolved(None).is_none());
        let external = base.join("Specifications/Grid.pdf");
        let reference = Document::selected(&external, Some(&first));
        assert_eq!(reference.resolved(Some(&moved)).unwrap(), external);
        assert_eq!(reference.resolved(None).unwrap(), external);
    }
    #[test]
    fn references_roundtrip_and_legacy_metadata_defaults_to_empty() {
        let mut info = Information::new("Solar".into());
        let legacy = toml::to_string(&info).unwrap();
        assert!(toml::from_str::<Information>(&legacy)
            .unwrap()
            .documents
            .is_empty());
        info.documents.push(Document {
            title: "Skjema Øst".into(),
            path: "docs/grid.pdf".into(),
            file: None,
        });
        assert_eq!(
            toml::from_str::<Information>(&toml::to_string(&info).unwrap()).unwrap(),
            info
        );
        let mut studio = Studio::new();
        studio.project_info = Some(info.clone());
        let path = std::env::temp_dir().join(format!(
            "procerion-documents-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, studio.project_text().unwrap()).unwrap();
        studio.load_project(&path);
        assert_eq!(studio.project_info, Some(info));
        assert!(!studio.has_unsaved_changes());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn references_reject_invalid_values_without_resolving_or_opening_files() {
        let mut info = Information::new(String::new());
        for path in ["https://example.com/file", "docs/\0file", "docs/\nfile"] {
            let document = Document {
                title: "Spec".into(),
                path: path.into(),
                file: None,
            };
            assert!(document.validate().is_err());
            assert!(document.resolved(None).is_none());
        }
        info.documents = vec![
            Document {
                title: String::new(),
                path: String::new(),
                file: None,
            };
            129
        ];
        assert!(info.validate().is_err());
    }
    #[test]
    fn referenced_documents_are_embedded_on_open_and_travel_with_the_project() {
        let root =
            std::env::temp_dir().join(format!("procerion-embed-docs-{}", std::process::id()));
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        let bytes: Vec<u8> = (0..=255).cycle().take(5000).collect();
        std::fs::write(root.join("docs/Skjema Øst.pdf"), &bytes).unwrap();
        let mut info = Information::new("Anlegg".into());
        info.documents = vec![
            Document {
                title: "Skjema".into(),
                path: "docs/Skjema Øst.pdf".into(),
                file: None,
            },
            Document {
                title: "Borte".into(),
                path: "docs/borte.pdf".into(),
                file: None,
            },
        ];
        let mut studio = Studio::new();
        studio.project_info = Some(info);
        let path = root.join("Anlegg.procerion");
        std::fs::write(&path, studio.project_text().unwrap()).unwrap();

        assert!(studio.load_project(&path));
        assert!(studio.has_unsaved_changes(), "embedding must be saved");
        assert!(studio.project_message.contains("borte.pdf"));
        let documents = &studio.project_info.as_ref().unwrap().documents;
        assert_eq!(documents[0].path, "Skjema Øst.pdf");
        assert_eq!(documents[0].title, "Skjema");
        assert_eq!(documents[0].embedded_size(), 5000);
        assert!(documents[1].file.is_none(), "a missing file stays a reference");
        let saved = studio.project_text().unwrap();
        assert!(saved.contains("schema_version = 13"));

        let moved = root.join("elsewhere/Anlegg.procerion");
        std::fs::write(&moved, &saved).unwrap();
        std::fs::remove_dir_all(root.join("docs")).unwrap();
        let mut colleague = Studio::new();
        assert!(colleague.load_project(&moved));
        let document = &colleague.project_info.as_ref().unwrap().documents[0];
        assert_eq!(document.file.as_ref().unwrap().bytes().unwrap(), bytes);
        let extracted = document.extract().unwrap();
        assert!(extracted.ends_with("Skjema Øst.pdf"));
        assert_eq!(std::fs::read(&extracted).unwrap(), bytes);

        let mut damaged = document.clone();
        damaged.file.as_mut().unwrap().data.replace_range(0..4, "AAAA");
        assert!(damaged.file.as_ref().unwrap().bytes().is_err());
        let mut escaping = document.clone();
        escaping.path = "../Skjema.pdf".into();
        assert!(escaping.validate().is_err());
        let program = Document {
            path: "setup.EXE".into(),
            ..document.clone()
        };
        assert!(program.runnable() && !document.runnable());
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn identity_and_unicode_roundtrip() {
        let mut info = Information::new("Anlegg Øst".into());
        info.customer = "ACDC Energy".into();
        info.description = "Sol og batteri – æøå".into();
        assert_ne!(info.id, Information::new(info.name.clone()).id);
        info.validate().unwrap();
        assert_eq!(
            toml::from_str::<Information>(&toml::to_string(&info).unwrap()).unwrap(),
            info
        );
    }
    #[test]
    fn bounds_and_identity_are_validated() {
        let mut info = Information::new(String::new());
        info.notes = "x".repeat(16385);
        assert!(info.validate().is_err());
        info.notes.clear();
        info.id = "invalid".into();
        assert!(info.validate().is_err());
    }
    #[test]
    fn project_roundtrip_legacy_reset_and_failed_load_are_atomic() {
        let mut studio = Studio::new();
        let path =
            std::env::temp_dir().join(format!("procerion-info-{}.procerion", std::process::id()));
        let legacy = studio.project_text().unwrap();
        assert!(!legacy.contains("[information]"));
        studio.project_info = Some(Information::new("Solar demo".into()));
        let info = studio.project_info.clone();
        let text = studio.project_text().unwrap();
        assert!(text.contains("schema_version = 8"));
        std::fs::write(&path, &text).unwrap();
        studio.load_project(&path);
        assert_eq!(studio.project_info, info);
        assert!(!studio.has_unsaved_changes());
        std::fs::write(
            &path,
            text.replacen("schema_version = 8", "schema_version = 7", 1),
        )
        .unwrap();
        studio.load_project(&path);
        assert_eq!(studio.project_info, info);
        assert!(studio.project_message.contains("schema 8"));
        std::fs::write(&path, legacy).unwrap();
        studio.load_project(&path);
        assert!(studio.project_info.is_none());
        studio.project_info = info;
        studio.pending_new = true;
        studio.finish_project_change();
        assert!(studio.project_info.is_none());
        std::fs::remove_file(path).unwrap();
    }
}
