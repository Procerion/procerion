//! Tools that extensions offer for a device: stand-alone programs with their own window
//! (see docs/INTEGRASJONER.md). Studio only knows what the package manifest says. A tool
//! starts on an explicit user action, directly and without a shell, and gets only the
//! values its arguments name. Passwords and tokens are never passed.
use crate::add_device::ProjectDevice;
use eframe::egui;
use plc_catalog::{Tool, ToolContext};
use std::path::Path;
use std::process::{Command, Stdio};

/// The values Studio fills in for a tool's placeholders.
pub fn context(device: &ProjectDevice, project: Option<&Path>) -> ToolContext {
    ToolContext {
        endpoint: device.runtime.endpoint().trim().to_owned(),
        device: device.name.clone(),
        project: project
            .and_then(Path::parent)
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        language: crate::i18n::code().to_owned(),
        ..Default::default()
    }
}

/// Starts the tool and returns at once; Studio does not wait for it.
pub fn launch(device: &ProjectDevice, tool: &Tool, project: Option<&Path>) -> Result<(), String> {
    let executable = device.entry.package.tool_executable(tool)?;
    let mut command = Command::new(&executable);
    command
        .args(tool.command_arguments(&context(device, project)))
        .env(procerion_ui::THEME_VARIABLE, crate::theme::palette().to_text())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| {
        crate::i18n::format("Could not start {}: {}", &[&tool.name, &e.to_string()])
    })?;
    // Reap the process when it ends so it never lingers as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The button text for a tool.
pub fn label(tool: &Tool) -> String {
    crate::i18n::format("Open in {}", &[tool.name_in(crate::i18n::code())])
}

/// Buttons for the device's tools. Returns the outcome of a click as (text, is_error).
pub fn buttons(
    ui: &mut egui::Ui,
    device: &ProjectDevice,
    project: Option<&Path>,
) -> Option<(String, bool)> {
    let mut outcome = None;
    for tool in device.entry.package.tools_for(&device.entry.model.id) {
        let available = device.entry.package.tool_executable(tool);
        let mut button = ui.add_enabled(available.is_ok(), egui::Button::new(label(tool)));
        if !tool.description.is_empty() {
            button = button.on_hover_text(tool.description_in(crate::i18n::code()));
        }
        if let Err(reason) = &available {
            button = button.on_disabled_hover_text(crate::i18n::tr(reason));
        }
        if button.clicked() {
            outcome = Some(match launch(device, tool, project) {
                Ok(()) => (crate::i18n::format("{} started.", &[&tool.name]), false),
                Err(error) => (error, true),
            });
        }
    }
    outcome
}

/// The connection page for a device whose package cannot hold programs: its address,
/// the device adapter's points for Watch, and the tools the package offers. Returns true
/// when the user asks to open Watch.
pub fn integration_page(
    ui: &mut egui::Ui,
    device: &mut ProjectDevice,
    project: Option<&Path>,
    message: &mut Option<(String, bool)>,
) -> bool {
    ui.strong(format!("{} · {}", device.name, device.entry.model.name_in(crate::i18n::code())));
    crate::theme::note(ui, device.entry.model.description_in(crate::i18n::code()));
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Address"));
        let mut endpoint = device.runtime.endpoint().to_owned();
        let editable = !device.runtime.connected() && !device.runtime.busy();
        if ui
            .add_enabled(editable, crate::theme::field(&mut endpoint).desired_width(220.0))
            .changed()
        {
            device.runtime.set_endpoint(&endpoint);
        }
    });
    crate::theme::note(ui, crate::i18n::format(
        "{} has no program build or download in Studio. Its own tools handle device settings.",
        &[device.entry.package.name_in(crate::i18n::code())],
    ));
    ui.add_space(6.0);
    let open_watch = points_section(ui, device);
    ui.add_space(6.0);
    ui.strong(crate::i18n::tr("Tools"));
    let has_tools = device
        .entry
        .package
        .tools_for(&device.entry.model.id)
        .next()
        .is_some();
    if has_tools {
        ui.horizontal_wrapped(|ui| {
            if let Some(outcome) = buttons(ui, device, project) {
                *message = Some(outcome);
            }
        });
    } else {
        ui.label(crate::i18n::tr(
            "The extension offers no tools for this device.",
        ));
    }
    if let Some((text, error)) = message {
        let color = if *error {
            crate::theme::error()
        } else {
            crate::theme::muted()
        };
        ui.colored_label(color, text.as_str());
    }
    open_watch
}

/// Reading the device's own points through the package's device adapter (plugin API
/// v1.12): connect, list the points, then read them in Watch. Returns true for «Open Watch».
fn points_section(ui: &mut egui::Ui, device: &mut ProjectDevice) -> bool {
    ui.strong(crate::i18n::tr("Points"));
    if let Err(reason) = device.entry.package.executable() {
        crate::theme::note(ui, crate::i18n::format(
            "The extension has no device adapter for reading points here: {}",
            &[crate::i18n::tr(&reason)],
        ));
        return false;
    }
    let runtime = &mut device.runtime;
    let mut open_watch = false;
    ui.horizontal_wrapped(|ui| {
        let label = if runtime.connected() { "Koble fra" } else { "Koble til" };
        if ui
            .add_enabled(!runtime.busy(), egui::Button::new(crate::i18n::tr(label)))
            .clicked()
        {
            runtime.quick_connect();
        }
        if ui
            .add_enabled(runtime.can_list_points(), egui::Button::new(crate::i18n::tr("List points")))
            .on_hover_text(crate::i18n::tr(
                "Reads the list of points the device's application exposes. Values are read in Watch; nothing is written to the device.",
            ))
            .clicked()
        {
            runtime.list_points();
        }
        if ui
            .add_enabled(runtime.listed_points().is_some(), egui::Button::new(crate::i18n::tr("Open Watch")))
            .clicked()
        {
            open_watch = true;
        }
        if runtime.busy() {
            ui.spinner();
        }
    });
    if let Some(version) = runtime.connected_version() {
        crate::theme::note(ui, crate::i18n::format("Connected: {}", &[version]));
    }
    if let Some(count) = runtime.listed_points() {
        crate::theme::note(ui, crate::i18n::format("{} points available in Watch.", &[&count.to_string()]));
    }
    let status = runtime.status_message();
    if !status.is_empty() {
        crate::theme::note(ui, crate::i18n::tr(status));
    }
    open_watch
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_catalog::RuntimeCatalog;

    fn integration_device() -> ProjectDevice {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/packages");
        let catalog = RuntimeCatalog::discover(&packages);
        let entry = catalog
            .models()
            .into_iter()
            .find(|m| !m.package.programmable() && !m.package.tools.is_empty())
            .expect("an integration package with a tool");
        ProjectDevice::new(
            1,
            crate::add_device::DeviceSelection {
                name: "Controller_A".into(),
                entry,
            },
        )
    }

    #[test]
    fn the_tool_gets_endpoint_device_and_language_but_never_secrets() {
        let mut device = integration_device();
        device.runtime.set_endpoint(" 192.168.10.50 ");
        let tool = device
            .entry
            .package
            .tools_for(&device.entry.model.id)
            .next()
            .unwrap()
            .clone();
        let arguments =
            tool.command_arguments(&context(&device, Some(Path::new("C:/p/plant.procerion"))));
        assert!(arguments
            .windows(2)
            .any(|w| w == ["--endpoint", "192.168.10.50"]));
        assert!(arguments.windows(2).any(|w| w == ["--device", "Controller_A"]));
        assert!(arguments.iter().any(|a| a == "--language"));
        assert!(!arguments
            .iter()
            .any(|a| a.to_lowercase().contains("password")));
    }
}
