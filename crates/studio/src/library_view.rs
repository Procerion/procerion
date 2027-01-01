#[path = "library_help.rs"]
mod help;
use super::*;
use crate::library_repository::{self as repository, Package};
#[derive(Clone, Default)]
struct View {
    packages: Vec<Package>,
    bundled: Vec<Package>,
    discovery_errors: Vec<String>,
    preview: Option<Package>,
    selected_export: usize,
    instance_name: String,
    selected_exports: std::collections::BTreeMap<String, usize>,
    instance_names: std::collections::BTreeMap<(String, String), String>,
    inspection_source: Option<Result<String, String>>,
    source_cache: Option<SourceCache>,
    message: String,
    query: String,
    loaded: bool,
    #[cfg(debug_assertions)]
    preview_args_applied: bool,
    versions: std::collections::BTreeMap<String, String>,
    removal: Option<(String, String, Vec<String>)>,
    /// The library added last: its message has a button to how the blocks are used.
    added: Option<Package>,
    /// The example program that lies beside a library, by the package's SHA-256.
    examples: std::collections::BTreeMap<String, String>,
}
/// `Main.st` beside a library's manifest: how its blocks are used.
fn example_program(folder: &std::path::Path) -> Option<String> {
    let path = folder.join("Main.st");
    (std::fs::metadata(&path).ok()?.len() <= 64 * 1024).then(|| std::fs::read_to_string(&path).ok()).flatten()
}

/// The name without the maker's: every library of the catalogue has it.
fn short_name(name: &str) -> &str {
    name.strip_prefix("Procerion ").unwrap_or(name)
}

/// What a library is for, in one line; the manifest's own description is longer and technical.
fn about(manifest: &repository::Manifest) -> String {
    let text = match manifest.id.strip_prefix("org.procerion.library.").unwrap_or_default() {
        "signal-processing" => "Scales, filters, ramps and checks measured values.",
        "foundation" => "Debounce, watchdog, running hours, alarm, pulses and a state machine.",
        "control" => "Two units that take turns, such as pumps, and weekly schedules.",
        "motion-cnc" => "Commands for axes and spindles: home, move, jog and stop.",
        "energy.solar-pv" => "Power limits, peak shaving with a battery, and tariffs.",
        "energy.prices" => "Electricity prices, and charging in the cheapest hours before a deadline.",
        "data.series" => "Forecasts and other values over time: now, ahead, lowest, highest and mean.",
        "energy.ev" => "Shares the power that is left between up to 8 car chargers.",
        "wago-dali" => "Light control through the WAGO DALI module 753-647.",
        "wago-mpbus" => "Belimo dampers and air volume controllers through the WAGO MP-Bus module 750-643.",
        "wago-power" => "Voltage, current and power from the WAGO power measurement module 750-495.",
        "wago-serial" => "Sends and receives through the WAGO serial modules 750-650 and 750-652.",
        "sync" => "Locks for tasks that share something (mutex and semaphore).",
        "serial" => "Opens a serial port or a network connection and sends and receives bytes.",
        "ams-han" => "Reads the electricity meter's HAN port: power, current, voltage and energy.",
        "mbus" => "Reads heat, water, gas and electricity meters over M-Bus.",
        "modbus" => "Reads and writes Modbus devices (RTU and TCP), or answers as one.",
        "ev-chargers" => "Runs a Vestel or Malmbergs EVC04 car charger over Modbus.",
        "model-railway" => "Trains, turnouts, signals and block sections through a Z21 command station.",
        _ => return manifest.description.clone(),
    };
    crate::i18n::tr(text).to_owned()
}
#[derive(Clone)]
struct SourceCache {
    package: String,
    export: usize,
    dialect: Dialect,
    dark: bool,
    job: egui::text::LayoutJob,
}
impl View {
    fn remember_instance(&mut self) {
        if let Some(package) = &self.preview {
            if let Some(export) = package.manifest.exports.get(self.selected_export) {
                self.selected_exports.insert(package.sha256.clone(), self.selected_export);
                self.instance_names.insert((package.sha256.clone(), export.name.clone()), self.instance_name.clone());
            }
        }
    }
    fn select_export(&mut self, index: usize) {
        if self.preview.as_ref().is_none_or(|package| index >= package.manifest.exports.len()) { return; }
        self.remember_instance();
        self.selected_export = index;
        let package = self.preview.as_ref().unwrap();
        self.selected_exports.insert(package.sha256.clone(), index);
        let export = &package.manifest.exports[index];
        self.instance_name = self.instance_names.get(&(package.sha256.clone(), export.name.clone())).cloned()
            .unwrap_or_else(|| crate::library_scaffold::suggested_instance(&export.name));
    }
    fn reset_instance(&mut self) {
        if let Some(export) = self.preview.as_ref().and_then(|package| package.manifest.exports.get(self.selected_export)) {
            self.instance_name = crate::library_scaffold::suggested_instance(&export.name);
            self.remember_instance();
        }
    }
    fn select_package(&mut self, package: Package) {
        self.remember_instance();
        let selected = self.selected_exports.get(&package.sha256).copied().filter(|index| *index < package.manifest.exports.len()).unwrap_or(0);
        self.instance_name = package.manifest.exports.get(selected).map(|export| self.instance_names
            .get(&(package.sha256.clone(), export.name.clone())).cloned()
            .unwrap_or_else(|| crate::library_scaffold::suggested_instance(&export.name))).unwrap_or_default();
        self.inspection_source = Some(inspection_source(&package));
        self.preview = Some(package);
        self.selected_export = selected;
        self.source_cache = None;
    }
}
const SOURCE_PREVIEW_LIMIT: usize = 64 * 1024;
fn preview_text(source: &str) -> &str {
    let mut end = source.len().min(SOURCE_PREVIEW_LIMIT);
    while !source.is_char_boundary(end) { end -= 1; }
    &source[..end]
}
fn source_job<'a>(package: &Package, index: usize, dialect: Dialect, dark: bool, cache: &'a mut Option<SourceCache>) -> Option<&'a egui::text::LayoutJob> {
    package.manifest.exports.get(index)?;
    let source = package.sources.get(index)?;
    if cache.as_ref().is_none_or(|old| old.package != package.sha256 || old.export != index || old.dialect != dialect || old.dark != dark) {
        *cache = Some(SourceCache { package: package.sha256.clone(), export: index, dialect, dark,
            job: crate::editor::highlight(preview_text(source), dialect, dark) });
    }
    cache.as_ref().map(|cache| &cache.job)
}
fn show_source(ui: &mut egui::Ui, package: &Package, index: usize, dialect: Dialect, cache: &mut Option<SourceCache>) -> bool {
    let Some((export, source)) = package.manifest.exports.get(index).zip(package.sources.get(index)) else {
        ui.label(crate::i18n::tr("Source is unavailable for this export.")); return false;
    };
    let mut copied = false;
    ui.horizontal_wrapped(|ui| {
        ui.strong(&export.file);
        crate::theme::note(ui, crate::i18n::format("{} bytes · read-only", &[&(source.len()).to_string()]));
        if ui.button(crate::i18n::tr("Copy ST source")).clicked() { ui.ctx().copy_text(source.clone()); copied = true; }
    });
    let mut text = preview_text(source);
    if text.len() < source.len() { ui.label(crate::i18n::tr("Showing the first 64 KiB. Copy ST source includes the complete verified source.")); }
    let dark = ui.visuals().dark_mode;
    let mut layouter = |ui: &egui::Ui, _: &dyn egui::TextBuffer, _: f32| {
        ui.fonts_mut(|fonts| fonts.layout_job(source_job(package, index, dialect, dark, cache).unwrap().clone()))
    };
    egui::ScrollArea::both().id_salt(("library-source-scroll", &package.sha256, index)).max_height(240.0).show(ui, |ui| {
        // An immutable &str TextBuffer supports selection/copy without edits.
        ui.add(egui::TextEdit::multiline(&mut text).id(egui::Id::unique(("library-source-text", &package.sha256, index)))
            .code_editor().font(egui::FontId::monospace(14.0)).desired_rows(12).desired_width(f32::INFINITY).layouter(&mut layouter));
    });
    copied
}
fn show_scaffold(ui: &mut egui::Ui, source: &str, dialect: Dialect) {
    let mut text = source;
    let job = crate::editor::highlight(source, dialect, ui.visuals().dark_mode);
    let mut layouter = |ui: &egui::Ui, _: &dyn egui::TextBuffer, _: f32| ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
    egui::ScrollArea::both().id_salt("library-scaffold-scroll").max_height(220.0).show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut text).id_salt("library-scaffold-text")
            .code_editor().font(egui::FontId::monospace(14.0)).desired_rows(10)
            .desired_width(f32::INFINITY).layouter(&mut layouter));
    });
}
const BUNDLED: &[&str] = &[
    "libraries/signal-processing/0.7.0/library.toml",
    "libraries/foundation/0.7.0/library.toml",
    "libraries/control/0.2.0/library.toml",
    "libraries/motion-cnc/0.8.0/library.toml",
    "libraries/energy-solar-pv/0.6.0/library.toml",
    "libraries/energy-prices/0.1.0/library.toml",
    "libraries/data-series/0.1.0/library.toml",
    "libraries/energy-ev/0.1.0/library.toml",
    "libraries/wago-dali/0.2.0/library.toml",
    "libraries/wago-mpbus/0.4.0/library.toml",
    "libraries/wago-power/0.1.0/library.toml",
    "libraries/wago-serial/0.1.0/library.toml",
    "libraries/sync/0.2.0/library.toml",
    "libraries/serial/0.1.1/library.toml",
    "libraries/ams-han/0.2.0/library.toml",
    "libraries/mbus/0.5.0/library.toml",
    "libraries/modbus/0.3.0/library.toml",
    "libraries/ev-chargers/0.2.0/library.toml",
    "libraries/model-railway/0.1.0/library.toml",
];
/// Whether the folder of a bundled library (`libraries/<name>`) is there; the installer lets the
/// user leave libraries out (Studio 0.999.325).
fn bundled_folder_present(manifest: &std::path::Path) -> bool {
    manifest.parent().and_then(|version| version.parent()).is_some_and(|folder| folder.is_dir())
}
/// The newest version of every bundled library that is there.
pub(crate) fn bundled_packages(base: &std::path::Path) -> Vec<Package> {
    BUNDLED.iter().filter_map(|path| repository::read(&base.join(path)).ok()).collect()
}
/// The package of the library catalogue with this id and version: the bundled libraries (also
/// the other versions in their folders), then the installed ones, read below `base` (Studio
/// 0.999.311, for project templates).
pub(crate) fn catalogue_package(base: &std::path::Path, id: &str, version: &str) -> Result<Package, String> {
    for path in BUNDLED {
        let latest = base.join(path);
        let Some(folder) = latest.parent().and_then(|version| version.parent()) else { continue };
        let manifest = folder.join(version).join("library.toml");
        if manifest.is_file() {
            if let Ok(package) = repository::read(&manifest) {
                if package.manifest.id == id && package.manifest.version == version {
                    return Ok(package);
                }
            }
        }
    }
    if let Ok(installed) = repository::installed(&base.join(root())) {
        if let Some(package) = installed.into_iter().find(|p| p.manifest.id == id && p.manifest.version == version) {
            return Ok(package);
        }
    }
    Err(crate::i18n::format("The library {} {} is not in the library catalogue.", &[id, version]))
}
fn matches_package(package: &Package, query: &str) -> bool { !matching_exports(package,query).is_empty() }
fn matching_exports(package:&Package,query:&str)->Vec<usize>{
    let m=&package.manifest;
    let metadata=format!("{} {} {} {} {}",m.name,m.id,m.version,m.namespace,m.description).to_lowercase();
    let names:Vec<_>=m.exports.iter().map(|e|e.name.to_lowercase()).collect();
    m.exports.iter().enumerate().filter_map(|(index,e)|{
        let text=format!("{metadata} {} {}",e.name,help::description(package,index)).to_lowercase();
        query.split_whitespace().all(|w|{let w=w.to_lowercase();if names.iter().any(|name|name.contains(&w)){names[index].contains(&w)}else{text.contains(&w)}}).then_some(index)
    }).collect()
}
fn version_key(version: &str) -> Vec<u32> {
    version.split('.').map(|part| part.parse::<u32>().unwrap_or(0)).collect()
}
fn catalogue(bundled: &[Package], installed: &[Package]) -> Vec<Vec<Package>> {
    let mut groups: std::collections::BTreeMap<String, Vec<Package>> = std::collections::BTreeMap::new();
    for package in bundled.iter().chain(installed) {
        let versions = groups.entry(package.manifest.id.clone()).or_default();
        if !versions.iter().any(|old| old.sha256 == package.sha256) { versions.push(package.clone()); }
    }
    for versions in groups.values_mut() {
        let key = |version: &str| version.split('.').map(|part| part.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        versions.sort_by(|a, b| key(&b.manifest.version).cmp(&key(&a.manifest.version)).then(a.sha256.cmp(&b.sha256)));
    }
    groups.into_values().collect()
}
#[derive(Debug, PartialEq, Eq)]
enum Installation { Missing, Exact, Conflict }
fn installation(package: &Package, installed: &[Package]) -> Installation {
    let same_version = |other: &&Package| other.manifest.id == package.manifest.id && other.manifest.version == package.manifest.version;
    if installed.iter().filter(same_version).any(|other| other.sha256 == package.sha256) { Installation::Exact }
    else if installed.iter().any(|other| other.manifest.id == package.manifest.id && other.manifest.version == package.manifest.version) { Installation::Conflict }
    else { Installation::Missing }
}
fn reference_label(package: &Package, objects: &[objects::Object], owner: Option<u64>) -> Option<String> {
    let lock = objects.iter().filter(|o| o.owner == owner).filter_map(|o| o.library.as_ref()).find(|lock| lock.id == package.manifest.id)?;
    Some(if lock.version != package.manifest.version { format!("Target uses version {}", lock.version) }
        else if lock.package_sha256 != package.sha256 { format!("Target uses {} with different contents", lock.version) }
        else { "Referenced by target".into() })
}
fn project_export(package: &Package, export_index: usize, objects: &[objects::Object], owner: Option<u64>) -> Option<usize> {
    let export = package.manifest.exports.get(export_index)?;
    package.sources.get(export_index)?;
    let expected = package.lock(export_index);
    let mut matches = objects.iter().enumerate().filter(|(_, object)| {
        object.owner == owner && object.kind == package.export_kind(export_index) && object.language == objects::Language::St
            && object.name.eq_ignore_ascii_case(&export.name) && object.library.as_ref() == Some(&expected)
            && expected.validate(&object.source).is_ok()
    });
    let (index, _) = matches.next()?;
    if matches.next().is_some() { None } else { Some(index) }
}
fn inspection_source(package: &Package) -> Result<String, String> {
    if package.manifest.exports.is_empty() || package.manifest.exports.len() != package.sources.len() {
        return Err("Package exports and sources do not match".into());
    }
    if package.sources.iter().try_fold(0usize, |sum, source| sum.checked_add(source.len())).is_none_or(|size| size > 1_000_000) {
        return Err("Package exceeds the 1 MB analysis limit".into());
    }
    let mut source = format!("(* Package snapshot {} *)\n", package.sha256);
    for (index, (export, text)) in package.manifest.exports.iter().zip(&package.sources).enumerate() {
        package.lock(index).validate(text)?;
        source.push_str(&crate::build_diagnostics::marker(&export.name, None));
        source.push_str(text);
        source.push_str("\n(* @procerion-end-source *)\n");
    }
    let mut suffix = 0;
    let name = loop {
        let name = format!("__ProcerionLibraryInspection{suffix}");
        if !package.manifest.exports.iter().any(|export| export.name.eq_ignore_ascii_case(&name)) { break name; }
        suffix += 1;
    };
    source.push_str(&format!("PROGRAM {name} END_PROGRAM\n"));
    if source.len() > 1_000_000 { return Err("Package exceeds the 1 MB analysis limit".into()); }
    Ok(source)
}
fn inspected_parameters<'a>(expected: &str, result_source: &str, result: Option<&'a Result<semantic::Report, String>>, name: &str) -> Result<&'a [semantic::Parameter], String> {
    if expected != result_source { return Err("Analyse this package to inspect its compiler interface.".into()); }
    let report = result.ok_or("No interface analysis result is available.")?.as_ref().map_err(Clone::clone)?;
    if let Some(error) = report.diagnostics.iter().find(|error| error.severity == "error") {
        return Err(format!("{}:{}: {}", error.location.source, error.location.line, error.location.message));
    }
    let mut matches = report.symbols.iter().filter(|symbol| (symbol.kind == "functionBlock" || symbol.kind == "function") && !symbol.external
        && symbol.name.eq_ignore_ascii_case(name) && symbol.location.source.eq_ignore_ascii_case(name) && symbol.location.object.is_none());
    let symbol = matches.next().ok_or("Compiler did not resolve this exported function block or function.")?;
    if matches.next().is_some() { return Err("Compiler returned ambiguous export identities.".into()); }
    Ok(&symbol.parameters)
}
fn root() -> std::path::PathBuf {
    plc_studio::state::path("library-repository")
}
impl Studio {
    pub(super) fn validate_library_sources(&self) -> Result<(), String> {
        for object in self
            .objects
            .iter()
            .filter(|object| object.owner == self.active_device)
        {
            if let Some(lock) = &object.library {
                lock.validate(&object.source)?;
            }
        }
        // OpenPLC builds with STruC++ 0.7.0, which stops at a property in an interface with a
        // parser message that does not say why (0.999.177).
        if self.current_runtime().openplc_toolchain() {
            if let Some(property) = source_bundle::interface_property(self.active_device, &self.objects) {
                return Err(crate::i18n::format(
                    "{}: a property in an interface needs the Procerion runtime; OpenPLC builds with STruC++ 0.7.0, which does not take it.",
                    &[&property],
                ));
            }
            // Classes are rewritten to function blocks for STruC++ 0.8.1 only (0.999.181).
            if let Some(class) = source_bundle::first_class(self.active_device, &self.objects) {
                return Err(crate::i18n::format(
                    "The class {} needs the Procerion runtime; OpenPLC builds with STruC++ 0.7.0, which has no classes.",
                    &[&class],
                ));
            }
            if let Some(union) = source_bundle::first_union(self.active_device, &self.objects) {
                return Err(crate::i18n::format(
                    "The union {} needs the Procerion runtime; OpenPLC builds with STruC++ 0.7.0, which has no unions.",
                    &[&union],
                ));
            }
        }
        source_bundle::check(self.active_device, &self.objects)
    }
    /// A library made for STruC++ 0.8.1 does not build for OpenPLC, which uses 0.7.0 (0.999.178).
    fn library_compiler_fits(&self, package: &Package) -> Result<(), String> {
        if package.manifest.compiler != "strucpp-0.7.0" && self.current_runtime().openplc_toolchain() {
            return Err(crate::i18n::format(
                "{} {} needs the Procerion runtime ({}); OpenPLC builds with STruC++ 0.7.0.",
                &[&package.manifest.name, &package.manifest.version, &package.manifest.compiler],
            ));
        }
        Ok(())
    }
    pub(super) fn add_library(&mut self, package: &Package) -> Result<(), String> {
        let caps = self.editor_capabilities(self.active_device);
        if !objects::permitted(&caps, objects::Kind::FunctionBlock, objects::Language::St) {
            return Err("This target profile does not support ST function blocks".into());
        }
        self.library_compiler_fits(package)?;
        if self
            .objects
            .iter()
            .filter(|o| o.owner == self.active_device)
            .any(|o| {
                o.library
                    .as_ref()
                    .is_some_and(|l| l.id == package.manifest.id)
            })
        {
            return Err("This library is already referenced by this target; automatic replacement is not supported".into());
        }
        let mut names = self.object_names(self.active_device);
        for export in &package.manifest.exports {
            add_device::valid_name(&export.name, &names)?;
            names.push(export.name.clone());
        }
        let mut additions = Vec::new();
        for (index, export) in package.manifest.exports.iter().enumerate() {
            let lock = package.lock(index);
            lock.validate(&package.sources[index])?;
            let mut object = objects::Object::new(
                self.active_device,
                export.name.clone(),
                package.export_kind(index),
                objects::Language::St,
                "BOOL",
            );
            object.source = package.sources[index].clone();
            object.library = Some(lock);
            additions.push(object);
        }
        self.objects.extend(additions);
        Ok(())
    }
    /// The version of a library the active target uses, if any.
    pub(super) fn library_version_in_target(&self, id: &str) -> Option<String> {
        self.objects
            .iter()
            .filter(|o| o.owner == self.active_device)
            .find_map(|o| o.library.as_ref().filter(|l| l.id == id).map(|l| l.version.clone()))
    }
    /// The libraries `package` needs that the active target lacks, in the order to add them
    /// (what they need first), from the library catalogue under `base`. A required library the
    /// target has in a version that does not suit stops it.
    fn missing_requirements(&self, package: &Package, base: &std::path::Path) -> Result<Vec<Package>, String> {
        fn visit(
            studio: &Studio,
            package: &Package,
            base: &std::path::Path,
            plan: &mut Vec<Package>,
            depth: usize,
        ) -> Result<(), String> {
            if depth > 8 {
                return Err(crate::i18n::tr("The libraries require each other in a circle.").to_owned());
            }
            for required in &package.manifest.requires {
                if let Some(have) = studio.library_version_in_target(&required.id) {
                    if !required.met_by(&have) {
                        return Err(crate::i18n::format(
                            "{} needs {} {} or newer; this target has {}. Upgrade it first.",
                            &[&package.manifest.name, &required.id, &required.version, &have],
                        ));
                    }
                    continue;
                }
                if let Some(planned) = plan.iter().find(|p| p.manifest.id == required.id) {
                    if !required.met_by(&planned.manifest.version) {
                        return Err(crate::i18n::format(
                            "{} needs {} {} or newer; this target has {}. Upgrade it first.",
                            &[&package.manifest.name, &required.id, &required.version, &planned.manifest.version],
                        ));
                    }
                    continue;
                }
                let found = catalogue_package(base, &required.id, &required.version)?;
                visit(studio, &found, base, plan, depth + 1)?;
                plan.push(found);
            }
            Ok(())
        }
        let mut plan = Vec::new();
        visit(self, package, base, &mut plan, 0)?;
        Ok(plan)
    }
    /// Adds a library and the libraries it needs that the target lacks, all or none. Gives the
    /// names and versions of the needed libraries it added.
    pub(super) fn add_library_with_requirements(
        &mut self,
        package: &Package,
        base: &std::path::Path,
    ) -> Result<Vec<String>, String> {
        let plan = self.missing_requirements(package, base)?;
        // add_library only appends, and upgrade_library changes nothing when it fails.
        let before = self.objects.len();
        let mut added = Vec::new();
        for required in &plan {
            if let Err(error) = self.add_library(required) {
                self.objects.truncate(before);
                return Err(format!("{} {}: {}", required.manifest.name, required.manifest.version, crate::i18n::tr(&error)));
            }
            added.push(format!("{} {}", required.manifest.name, required.manifest.version));
        }
        if let Err(error) = self.add_library(package) {
            self.objects.truncate(before);
            return Err(error);
        }
        Ok(added)
    }
    /// Upgrades a library after adding the libraries the new version needs, all or none.
    pub(super) fn upgrade_library_with_requirements(
        &mut self,
        package: &Package,
        base: &std::path::Path,
    ) -> Result<((usize, usize), Vec<String>), String> {
        let plan = self.missing_requirements(package, base)?;
        // add_library only appends, and upgrade_library changes nothing when it fails.
        let before = self.objects.len();
        let mut added = Vec::new();
        for required in &plan {
            if let Err(error) = self.add_library(required) {
                self.objects.truncate(before);
                return Err(format!("{} {}: {}", required.manifest.name, required.manifest.version, crate::i18n::tr(&error)));
            }
            added.push(format!("{} {}", required.manifest.name, required.manifest.version));
        }
        match self.upgrade_library(package) {
            Ok(counts) => Ok((counts, added)),
            Err(error) => {
                self.objects.truncate(before);
                Err(error)
            }
        }
    }
    /// Replaces the version of a library the active target already uses: every export keeps
    /// its project object (name and identity), gets the new source and lock, and new exports
    /// are added. Refused when the new version drops an export the target has. FBD blocks keep
    /// their old interface until updated in the editor. Returns (replaced, added).
    pub(super) fn upgrade_library(&mut self, package: &Package) -> Result<(usize, usize), String> {
        self.library_compiler_fits(package)?;
        let owner = self.active_device;
        let id = &package.manifest.id;
        let current: Vec<usize> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == owner && o.library.as_ref().is_some_and(|l| &l.id == id))
            .map(|(index, _)| index)
            .collect();
        if current.is_empty() {
            return Err("This library is not used by this target; add it instead".into());
        }
        if current.iter().all(|&i| {
            let lock = self.objects[i].library.as_ref().unwrap();
            lock.version == package.manifest.version && lock.package_sha256 == package.sha256
        }) {
            return Err(format!("This target already uses version {}", package.manifest.version));
        }
        let exports: Vec<_> = package.manifest.exports.iter().map(|e| e.name.to_ascii_lowercase()).collect();
        for &i in &current {
            if !exports.contains(&self.objects[i].name.to_ascii_lowercase()) {
                return Err(format!(
                    "Version {} no longer has {}; remove the library and add the new version instead",
                    package.manifest.version, self.objects[i].name
                ));
            }
        }
        let mut names: Vec<String> = self
            .object_names(owner)
            .into_iter()
            .filter(|name| !current.iter().any(|&i| self.objects[i].name.eq_ignore_ascii_case(name)))
            .collect();
        let mut additions = Vec::new();
        let mut replaced = Vec::new();
        for (index, export) in package.manifest.exports.iter().enumerate() {
            let lock = package.lock(index);
            lock.validate(&package.sources[index])?;
            if let Some(&i) = current.iter().find(|&&i| self.objects[i].name.eq_ignore_ascii_case(&export.name)) {
                if self.objects[i].kind != package.export_kind(index) {
                    return Err(format!(
                        "{} changes between function block and function in version {}; remove the library and add the new version instead",
                        export.name, package.manifest.version
                    ));
                }
                replaced.push((i, package.sources[index].clone(), lock));
            } else {
                add_device::valid_name(&export.name, &names)?;
                names.push(export.name.clone());
                let mut object = objects::Object::new(owner, export.name.clone(), package.export_kind(index), objects::Language::St, "BOOL");
                object.source = package.sources[index].clone();
                object.library = Some(lock);
                additions.push(object);
            }
        }
        let counts = (replaced.len(), additions.len());
        for (i, source, lock) in replaced {
            self.objects[i].source = source;
            self.objects[i].library = Some(lock);
        }
        self.objects.extend(additions);
        Ok(counts)
    }
    /// The example beside a library as a program of its own, opened, with the libraries it uses
    /// that the project does not have; all or nothing. Gives the names of those libraries.
    fn add_library_example(&mut self, library: &str, text: &str, bundled: &[Package]) -> Result<Vec<String>, String> {
        let before = self.objects.len();
        let added = self.add_example_and_libraries(library, text, bundled);
        if added.is_err() { self.objects.truncate(before); }
        added
    }
    fn add_example_and_libraries(&mut self, library: &str, text: &str, bundled: &[Package]) -> Result<Vec<String>, String> {
        let owner = self.active_device;
        let mut added = Vec::new();
        for token in st_language::lex(text, self.dialect).into_iter().filter(|token| token.kind == st_language::Kind::Identifier) {
            let name = &text[token.bytes];
            if self.objects.iter().any(|object| object.owner == owner && object.name.eq_ignore_ascii_case(name)) { continue; }
            let newest = bundled.iter().filter(|package| package.manifest.exports.iter().any(|export| export.name.eq_ignore_ascii_case(name)))
                .max_by_key(|package| version_key(&package.manifest.version));
            if let Some(package) = newest {
                added.extend(self.add_library_with_requirements(package, std::path::Path::new(""))?);
                added.push(format!("{} {}", package.manifest.name, package.manifest.version));
            }
        }
        let base: String = library.chars().filter(char::is_ascii_alphanumeric).collect();
        let name = objects::free_name(&format!("{base}Example"), &self.object_names(owner));
        let mut example = objects::Object::new(owner, "Main".into(), objects::Kind::Program, objects::Language::St, "");
        example.source = text.to_owned();
        let source = crate::object_actions::renamed_source(&example, &name)?;
        self.add_object(objects::Request { owner, name, kind: objects::Kind::Program, language: objects::Language::St, return_type: String::new() })?;
        if let Some(object) = self.objects.last_mut() { object.source = source; }
        Ok(added)
    }
    pub(super) fn library_view(&mut self, ui: &mut egui::Ui) {
        if let Some(client) = &mut self.library_inspection { client.poll(); }
        let id = egui::Id::unique(("library-repository", self.active_device, self.main_epoch));
        let mut view = ui
            .ctx()
            .data_mut(|data| data.get_temp::<View>(id))
            .unwrap_or_default();
        crate::page::header(
            ui,
            crate::icons::Icon::Library,
            crate::i18n::tr("Libraries"),
            "",
            &format!(
                "{}\n{}\n{}",
                crate::i18n::tr("Local Library Repository · verified ST source snapshots"),
                crate::i18n::tr("Packages are passive. Adding a library does not build, upload or contact devices."),
                crate::i18n::tr("Latest available versions are selected initially. «Upgrade to» replaces the version this target uses."),
            ),
            |_| (),
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(crate::theme::field(&mut view.query).hint_text(crate::theme::hint(crate::i18n::tr("Search libraries, versions or function blocks…"))).desired_width(332.0));
            if ui.button(crate::i18n::tr("Browse library.toml…")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("ST library manifest", &["toml"])
                    .pick_file()
                {
                    match repository::read(&path) {
                        Ok(package) => {
                            view.select_package(package);
                            view.message.clear();
                        }
                        Err(error) => {
                            view.preview = None;
                            view.message = error;
                        }
                    }
                }
            }
            if ui.button(crate::i18n::tr("Reload")).clicked() {
                view.loaded = false;
            }
        });
        if !view.loaded {
            view.discovery_errors.clear();
            match repository::installed(&root()) {
                Ok(packages) => view.packages = packages,
                Err(error) => { view.packages.clear(); view.discovery_errors.push(error); }
            }
            view.bundled.clear();
            for path in BUNDLED {
                let latest = std::path::Path::new(path);
                // The installer lets a library be left out: then its folder is not there at all.
                if !bundled_folder_present(latest) {
                    continue;
                }
                let mut paths = vec![latest.to_path_buf()];
                if let Some(parent) = latest.parent().and_then(|version| version.parent()) {
                    if let Ok(entries) = std::fs::read_dir(parent) {
                        for entry in entries.take(128).flatten() {
                            if entry.file_type().is_ok_and(|kind| kind.is_dir() && !kind.is_symlink()) {
                                let manifest = entry.path().join("library.toml");
                                if manifest.is_file() && !paths.contains(&manifest) { paths.push(manifest); }
                            }
                        }
                    }
                }
                for path in paths {
                    match repository::read(&path) {
                        Ok(package) => if !view.bundled.iter().any(|old| old.sha256 == package.sha256) {
                            if let Some(example) = path.parent().and_then(example_program) {
                                view.examples.insert(package.sha256.clone(), example);
                            }
                            view.bundled.push(package);
                        },
                        Err(error) => view.discovery_errors.push(format!("{}: {error}", path.display())),
                    }
                }
            }
            view.loaded = true;
        }
        #[cfg(debug_assertions)]
        if !view.preview_args_applied {
            view.preview_args_applied=true;
            let args:Vec<_>=std::env::args().collect();
            if let Some(pair)=args.windows(2).find(|p|p[0]=="--library-search"){view.query=pair[1].clone();}
            if let Some(pair)=args.windows(2).find(|p|p[0]=="--library-export") {
                let matches:Vec<_>=catalogue(&view.bundled,&view.packages).into_iter().filter_map(|versions|{
                    let package=versions.first()?;let index=package.manifest.exports.iter().position(|e|e.name.eq_ignore_ascii_case(&pair[1]))?;Some((package.clone(),index))
                }).collect();
                if matches.len()==1{view.select_package(matches[0].0.clone());view.select_export(matches[0].1);}
            }
        }
        let mut add = None;
        let mut upgrade: Option<Package> = None;
        let mut preview = None;
        let mut add_example = None;
        let mut open_source = None;
        let mut refresh_blocks = false;
        let mut analyse_package = None;
        let permitted = objects::permitted(&self.editor_capabilities(self.active_device), objects::Kind::FunctionBlock, objects::Language::St);
        if let Some(package) = view.preview.clone() {
            ui.separator();
            ui.group(|ui| {
                if ui.button(crate::i18n::tr("← Back to libraries")).clicked() { view.remember_instance();view.preview = None; }
                ui.heading(format!("{} · {}", short_name(&package.manifest.name), package.manifest.version));
                ui.label(about(&package.manifest)).on_hover_text(&package.manifest.description);
                ui.label(crate::i18n::format("{} function blocks · {}", &[&(package.manifest.exports.len()).to_string(), &package.manifest.license.to_string()]));
                if view.selected_export >= package.manifest.exports.len() { view.selected_export = 0; }
                ui.horizontal_wrapped(|ui| {
                    for (index, export) in package.manifest.exports.iter().enumerate() {
                        if ui.selectable_label(view.selected_export == index, &export.name)
                            .on_hover_text(help::description(&package,index)).clicked() {
                            view.select_export(index);
                        }
                    }
                });
                if let Some(export)=package.manifest.exports.get(view.selected_export) {
                    ui.separator();ui.heading(&export.name);
                    let description=help::description(&package,view.selected_export);
                    ui.label(help::first_sentence(&description));
                    egui::CollapsingHeader::new(crate::i18n::tr("Behavior and limits")).id_salt("library-behaviour").show(ui,|ui|{ui.label(&description);});
                    if let Some(text) = view.examples.get(&package.sha256) {
                        egui::CollapsingHeader::new(crate::i18n::tr("Example program")).id_salt(("library-example", &package.sha256)).default_open(true).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let here = reference_label(&package, &self.objects, self.active_device).is_some();
                                // One with VAR_EXTERNAL needs global variables of its own first.
                                let whole = !text.contains("VAR_EXTERNAL");
                                if whole && ui.add_enabled(here, egui::Button::new(crate::i18n::tr("Add the example as a program")))
                                    .on_hover_text(crate::i18n::tr("A new program you can change. It runs when a task calls it, or when you build it open."))
                                    .on_disabled_hover_text(crate::i18n::tr("Add the library to the project first.")).clicked() {
                                    add_example = Some((short_name(&package.manifest.name).to_owned(), text.clone()));
                                }
                                if ui.button(crate::i18n::tr("Copy")).clicked() {
                                    ui.ctx().copy_text(text.clone());
                                }
                            });
                            show_scaffold(ui, text, self.dialect);
                        });
                    }
                    help::preview(ui,&package,view.selected_export,self.dialect);
                }
                let project_source = project_export(&package, view.selected_export, &self.objects, self.active_device);
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(project_source.is_some(), egui::Button::new(crate::i18n::tr("Open project source")))
                        .on_hover_text(crate::i18n::tr("Open this exact library export in the active target. Version, package/source hashes and identity must match.")).clicked() {
                        open_source = Some((package.clone(), view.selected_export));
                    }
                    if project_source.is_none() {
                        crate::theme::note(ui, if reference_label(&package, &self.objects, self.active_device).is_some() {
                            crate::i18n::tr("The selected export does not match this package snapshot in the active target.")
                        } else { "Add this package version to the target to navigate to its source." });
                    }
                });
                if project_source.is_some() {
                    let fbd_permitted = objects::permitted(&self.editor_capabilities(self.active_device), objects::Kind::Program, objects::Language::Fbd);
                    if fbd_permitted {
                        let (definitions, message) = self.project_fb_definitions();
                        let ready = package.manifest.exports.get(view.selected_export).is_some_and(|export| definitions.iter().any(|definition| definition.type_name.eq_ignore_ascii_case(&export.name)));
                        ui.horizontal_wrapped(|ui| {
                            if ready { ui.label(crate::i18n::tr("Ready in FBD toolbox → Project blocks")); }
                            else if self.project_fbs.client.busy { ui.label(crate::i18n::tr("Analysing FBD interfaces…")); }
                            else { ui.label(crate::i18n::tr("FBD interface is not available yet")).on_hover_text(&message); }
                            if ui.add_enabled(!self.project_fbs.client.busy, egui::Button::new(crate::i18n::tr("Refresh FBD blocks"))).clicked() { refresh_blocks = true; }
                        });
                    } else { crate::theme::note(ui, crate::i18n::tr("This target profile does not support FBD programs.")); }
                }
                egui::CollapsingHeader::new(crate::i18n::tr("Compiler interface")).id_salt(("library-interface", &package.sha256)).default_open(!view.examples.contains_key(&package.sha256)).show(ui, |ui| {
                    let inspection = view.inspection_source.as_ref().cloned().unwrap_or_else(|| inspection_source(&package));
                    match inspection {
                        Err(error) => { ui.colored_label(crate::theme::warning(), error); }
                        Ok(source) => {
                            let busy = self.library_inspection.as_ref().is_some_and(|client| client.busy);
                            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Analyse interface"))).clicked() { analyse_package = Some(source.clone()); }
                            if busy { ui.spinner();ui.label(crate::i18n::tr("Analysing package interfaces…")); }
                            else if let Some(export) = package.manifest.exports.get(view.selected_export) {
                                let parameters = self.library_inspection.as_ref().ok_or_else(|| "Analyse this package to inspect its compiler interface.".into())
                                    .and_then(|client| inspected_parameters(&source, &client.result_source, client.result.as_ref(), &export.name));
                                match parameters {
                                    Ok(parameters) => {
                                        if parameters.is_empty() { ui.label(crate::i18n::tr("This block has no declared interface parameters.")); }
                                        egui::ScrollArea::vertical().id_salt(("library-ports", &package.sha256, view.selected_export)).max_height(180.0).show(ui, |ui| {
                                            egui::Grid::new(("library-interface-table", &package.sha256, view.selected_export)).striped(true).show(ui, |ui| {
                                                crate::theme::column(ui, crate::i18n::tr("Direction"));crate::theme::column(ui, crate::i18n::tr("Name"));crate::theme::column(ui, crate::i18n::tr("Type"));ui.end_row();
                                                for parameter in parameters {
                                                    ui.label(match parameter.direction.as_str() { "VAR_INPUT" => "Input", "VAR_OUTPUT" => "Output", "VAR_IN_OUT" => "In/out", other => other });
                                                    ui.label(&parameter.name);ui.monospace(&parameter.datatype);ui.end_row();
                                                }
                                            });
                                        });
                                        if package.export_kind(view.selected_export) == objects::Kind::Function {
                                            crate::theme::note(ui, crate::i18n::tr("A function has no instance: call it in ST with its inputs."));
                                        } else {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(crate::i18n::tr("Instance name"));
                                                if ui.add(crate::theme::field(&mut view.instance_name).desired_width(252.0)).changed() { view.remember_instance(); }
                                                let suggested = crate::library_scaffold::suggested_instance(&export.name);
                                                if ui.add_enabled(view.instance_name != suggested, egui::Button::new(crate::i18n::tr("Reset name")))
                                                    .on_hover_text(crate::i18n::tr("Restore the suggested instance name for this block. Copied code is unchanged.")).clicked() { view.reset_instance(); }
                                            });
                                            let declaration = crate::library_scaffold::declaration(&export.name, &view.instance_name);
                                            let scaffold = crate::library_scaffold::scaffold(&export.name, &view.instance_name, parameters);
                                            ui.horizontal_wrapped(|ui| {
                                                if ui.add_enabled(declaration.is_ok(), egui::Button::new(crate::i18n::tr("Copy instance declaration"))).clicked() {
                                                    ui.ctx().copy_text(declaration.as_ref().unwrap().clone());view.message = crate::i18n::tr("The declaration is copied. Paste it between VAR and END_VAR.").into();
                                                }
                                                if ui.add_enabled(scaffold.is_ok(), egui::Button::new(crate::i18n::tr("Copy ST scaffold"))).clicked() {
                                                    ui.ctx().copy_text(scaffold.as_ref().unwrap().clone());view.message = crate::i18n::tr("The example is copied. Paste it into a program and fill in the inputs.").into();
                                                }
                                            });
                                            if let Ok(source) = &scaffold {
                                                egui::CollapsingHeader::new(crate::i18n::tr("ST scaffold preview · read-only"))
                                                    .id_salt(("library-scaffold-preview", &package.sha256, view.selected_export)).show(ui, |ui| {
                                                        show_scaffold(ui, source, self.dialect);
                                                    });
                                            }
                                            if let Err(error) = declaration.as_ref().map(|_| ()).and_then(|_| scaffold.as_ref().map(|_| ())) { ui.label(error); }
                                            crate::theme::note(ui, crate::i18n::tr("Scaffold retains FB input defaults. Bind optional inputs as needed; initialize in/out variables. No code is inserted automatically."));
                                        }
                                    }
                                    Err(message) => { ui.label(message); }
                                }
                            }
                        }
                    }
                });
                egui::CollapsingHeader::new(crate::i18n::tr("ST source · read-only")).id_salt(("library-source", &package.sha256)).default_open(false).show(ui, |ui| {
                    if show_source(ui, &package, view.selected_export, self.dialect, &mut view.source_cache) {
                        view.message = crate::i18n::tr("The source is copied.").into();
                    }
                });
                ui.collapsing(crate::i18n::tr("Package verification"), |ui| {
                    crate::theme::note(ui, crate::i18n::format("{} · {} · namespace {}", &[&package.manifest.id.to_string(), &package.manifest.compiler.to_string(), &package.manifest.namespace.to_string()]));
                    crate::theme::note(ui, format!("SHA-256 {}", package.sha256));
                    crate::theme::note(ui, crate::i18n::tr("Namespace is descriptive; ST type names are global. Dependencies and automatic updates are not supported."));
                });
                if let Some(label) = reference_label(&package, &self.objects, self.active_device) { ui.strong(label); }
                ui.horizontal_wrapped(|ui| {
                    match installation(&package, &view.packages) {
                        Installation::Exact => {
                            ui.label(crate::i18n::tr("Installed locally"));
                            let referenced = reference_label(&package, &self.objects, self.active_device).is_some();
                            if ui.add_enabled(permitted && !referenced, egui::Button::new(crate::i18n::tr("Add to target"))).clicked() { add = Some(package.clone()); }
                        }
                        Installation::Conflict => { ui.colored_label(crate::theme::warning(), crate::i18n::tr("This version is installed with different contents. It will not be overwritten.")); }
                        Installation::Missing => {
                            if ui.button(crate::i18n::tr("Install verified package")).clicked() {
                                match package.install(&root()) {
                                    Ok(_) => { view.message = crate::i18n::tr("The library is installed on this computer. Add to target puts it in the project.").into(); view.loaded = false; }
                                    Err(error) => view.message = error,
                                }
                            }
                        }
                    }
                    if ui.button(crate::i18n::tr("Close details")).clicked() { view.preview = None; view.source_cache = None; }
                });
            });
        }
        if !permitted { ui.label(crate::i18n::tr("This target profile does not support ST function blocks. Libraries can still be inspected and installed locally.")); }
        if !view.message.is_empty() {
            let good = view.added.is_some();
            let (text, close) = (view.message.clone(), crate::i18n::tr("Dismiss"));
            if procerion_ui::message(ui, if good { crate::theme::success() } else { crate::theme::info() }, &text, Some(close)) {
                view.message.clear();
                view.added = None;
            } else if view.preview.is_none() {
                if let Some(package) = view.added.clone() {
                    if ui.link(crate::i18n::tr("How the blocks are used")).clicked() { preview = Some((package, Some(0))); }
                }
            }
        }
        if !view.discovery_errors.is_empty() {
            ui.collapsing(crate::i18n::format("Library discovery issues ({})", &[&view.discovery_errors.len().to_string()]), |ui| {
                for error in &view.discovery_errors { ui.colored_label(crate::theme::warning(), error); }
            });
        }
        let mut remove = None;
        if view.preview.is_none() {
            let mut referenced = std::collections::BTreeMap::new();
            for object in self.objects.iter().filter(|object| object.owner == self.active_device) {
                if let Some(lock) = &object.library { referenced.entry(lock.id.clone()).or_insert(lock.clone()); }
            }
            ui.separator();
            let all_groups = catalogue(&view.bundled, &view.packages);
            let known_ids:std::collections::BTreeSet<_>=all_groups.iter().map(|v|v[0].manifest.id.clone()).collect();
            let groups: Vec<_> = all_groups.into_iter()
                .filter(|versions| versions.iter().any(|package| matches_package(package, &view.query))).collect();
            if groups.is_empty() {
                if view.query.trim().is_empty() {
                    crate::page::empty(ui, crate::icons::Icon::Library, crate::i18n::tr("No libraries here yet"), crate::i18n::tr("Choose a library.toml to look at a library and install it. Studio's own libraries are in the folder «libraries» beside the program."), None);
                } else {
                    crate::page::empty(ui, crate::icons::Icon::Library, crate::i18n::tr("No libraries match your search."), "", None);
                }
            } else {
            // What the library is for takes the width the other columns leave.
            let about_width = (ui.available_width() - 500.).clamp(240., 620.);
            crate::wide_table::scroll(ui, "library-table-scroll", f32::INFINITY, |ui| {
                egui::Grid::new("library-catalogue-table").striped(true).min_col_width(100.0).spacing([18.0, 12.0]).show(ui, |ui| {
                    crate::theme::column(ui, crate::i18n::tr("Library"));crate::theme::column(ui, crate::i18n::tr("Version"));crate::theme::column(ui, crate::i18n::tr("Blocks"));crate::theme::column(ui, crate::i18n::tr("Actions"));ui.end_row();
                    for versions in groups {
                        let id = versions[0].manifest.id.clone();
                        let selected = view.versions.entry(id.clone()).or_insert_with(|| versions[0].sha256.clone());
                        if !versions.iter().any(|package| package.sha256 == *selected && matches_package(package,&view.query)) { *selected = versions.iter().find(|package|matches_package(package,&view.query)).unwrap().sha256.clone(); }
                        let selected_package=versions.iter().find(|package|package.sha256==*selected).unwrap();
                        let status=if let Some(lock)=referenced.get(&id){crate::i18n::format("In project: {}",&[&lock.version])}else if installation(selected_package,&view.packages)==Installation::Exact{crate::i18n::tr("Installed").to_string()}else{String::new()};
                        ui.allocate_ui_with_layout(egui::vec2(about_width, 42.), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(about_width);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(short_name(&versions[0].manifest.name)).strong());
                                if referenced.contains_key(&id) { crate::theme::pill(ui, &status, crate::theme::success()); }
                            });
                            ui.add(egui::Label::new(egui::RichText::new(about(&selected_package.manifest)).small().color(crate::theme::muted())).wrap())
                                .on_hover_text(&selected_package.manifest.description);
                        });
                        egui::ComboBox::from_id_salt(("library-version", &id)).width(110.0)
                            .selected_text(&versions.iter().find(|package| package.sha256 == *selected).unwrap().manifest.version).show_ui(ui, |ui| {
                                for package in &versions {
                                    let duplicate = versions.iter().filter(|other| other.manifest.version == package.manifest.version).count() > 1;
                                    let label = if duplicate { format!("{} · {}", package.manifest.version, &package.sha256[..8.min(package.sha256.len())]) } else { package.manifest.version.clone() };
                                    ui.selectable_value(selected, package.sha256.clone(), label).on_hover_text(&package.sha256);
                                }
                            });
                        let package = versions.iter().find(|package| package.sha256 == *selected).unwrap();
                        ui.label(package.manifest.exports.len().to_string()).on_hover_text(package.manifest.exports.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join("\n"));
                        ui.horizontal(|ui| {
                            if ui.add_enabled(permitted && !referenced.contains_key(&id) && installation(package, &view.packages) != Installation::Conflict, egui::Button::new(crate::i18n::tr("+ Add")))
                                .on_hover_text(crate::i18n::tr("Add this verified version to the active target. No build or deployment is started.")).clicked() { add = Some(package.clone()); }
                            if ui.button(crate::i18n::tr("Details →")).clicked() {
                                let matches = matching_exports(package, &view.query);
                                preview = Some((package.clone(), (matches.len() == 1).then(|| matches[0])));
                            }
                            if let Some(lock)=referenced.get(&id).filter(|lock| lock.version != package.manifest.version || lock.package_sha256 != package.sha256) {
                                let newer = version_key(&package.manifest.version) > version_key(&lock.version);
                                let label = if newer { crate::i18n::format("Upgrade to {}", &[&package.manifest.version]) } else { crate::i18n::format("Change to {}", &[&package.manifest.version]) };
                                if ui.add_enabled(permitted && installation(package, &view.packages) != Installation::Conflict, egui::Button::new(label))
                                    .on_hover_text(crate::i18n::format("Replace version {} in this target. The function blocks keep their names; FBD blocks are then updated with «Update all blocks…» in each diagram.", &[&lock.version.to_string()])).clicked() { upgrade = Some(package.clone()); }
                            }
                            if let Some(lock)=referenced.get(&id) {
                                if ui.button(crate::i18n::tr("Remove…")).on_hover_text(crate::i18n::format("Review removal of project version {}. The version dropdown does not change this target.", &[&lock.version.to_string()])).clicked(){remove=Some(id.clone());}
                            }
                        });ui.end_row();
                        if !view.query.trim().is_empty() {
                            for index in matching_exports(package,&view.query) {
                                let export=&package.manifest.exports[index];
                                let description=help::description(package,index);
                                ui.label(egui::RichText::new(format!("    {}",export.name)).strong()).on_hover_text(&description);
                                ui.label(&package.manifest.version);
                                ui.label(crate::i18n::tr("Function block")).on_hover_text(&description);
                                if ui.button(crate::i18n::tr("Details →")).on_hover_text(&description).clicked(){preview=Some((package.clone(),Some(index)));}
                                ui.end_row();
                            }
                        }
                    }
                    for (id,lock) in referenced.iter().filter(|(id,_)|!known_ids.contains(*id)) {
                        let text=format!("{id} {}",lock.version).to_lowercase();
                        if !view.query.split_whitespace().all(|w|text.contains(&w.to_lowercase())){continue;}
                        ui.vertical(|ui|{ui.label(id);crate::theme::note(ui, crate::i18n::tr("In project · package unavailable"));});ui.label(&lock.version);ui.label("—");
                        if ui.button(crate::i18n::tr("Remove…")).on_hover_text(crate::i18n::tr("Review usages before removing embedded sources. The local package is unavailable.")).clicked(){remove=Some(id.clone());}ui.end_row();
                    }
                });
            });
            }
        }
        if let Some(id) = remove {
            match self.library_removal_review(&id).and_then(|(_, labels)| self.library_removal_snapshot().map(|snapshot| (id, snapshot, labels))) {
                Ok(review) => view.removal = Some(review), Err(error) => view.message = error,
            }
        }
        if let Some((id, snapshot, references)) = view.removal.clone() {
            let mut close = false;
            egui::Window::new(crate::i18n::tr("Remove project library")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).id(egui::Id::unique("remove-project-library")).collapsible(false).resizable(true).show(ui.ctx(), |ui| {
                ui.label(&id);
                ui.label(crate::i18n::tr("Removes the embedded library sources from this target. The local repository is kept."));
                if references.is_empty() { ui.label(crate::i18n::tr("No external references found. Remove this library from the project?")); }
                else {
                    ui.colored_label(crate::theme::warning(), crate::i18n::tr("Library is in use. Resolve these references before removal."));
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| { for reference in &references { ui.label(reference); } });
                }
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, references.is_empty(), crate::i18n::tr("Remove library")).clicked() {
                        match self.remove_project_library(&id, &snapshot) { Ok(count) => { view.added = None; view.message = crate::i18n::format("The library is taken out of the project, with its {} blocks.", &[&count.to_string()]); }, Err(error) => view.message = error }
                        close = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() { close = true; }
                });
            });
            if close { view.removal = None; }
        }
        if let Some((package, index)) = preview {
            view.select_package(package);
            if let Some(index) = index { view.select_export(index); }
        }
        if let Some(package) = upgrade {
            match self.upgrade_library_with_requirements(&package, std::path::Path::new("")) {
                Ok(((replaced, added), required)) => {
                    view.added = None;
                    view.message = crate::i18n::format("{} is now version {}: {} blocks replaced, {} new. Diagrams that use them show «Update all blocks…».", &[short_name(&package.manifest.name), &package.manifest.version, &replaced.to_string(), &added.to_string()]);
                    if !required.is_empty() {
                        view.message = format!("{} {}", crate::i18n::format("Also added, as the library needs them: {}.", &[&required.join(", ")]), view.message);
                    }
                    self.project_fbs.owner = self.active_device;
                    self.project_fbs.client.request(self.project_fb_source(), ui.ctx());
                }
                Err(error) => view.message = error,
            }
        }
        if let Some(package) = add {
            match self.add_library_with_requirements(&package, std::path::Path::new("")) {
                Ok(required) => {
                    view.message = crate::i18n::format("{} is in the project. Declare one of its blocks in a program and call it, or pick it from the toolbox of a diagram.", &[short_name(&package.manifest.name)]);
                    view.added = Some(package.clone());
                    if !required.is_empty() {
                        view.message = format!("{} {}", crate::i18n::format("Also added, as the library needs them: {}.", &[&required.join(", ")]), view.message);
                    }
                    self.project_fbs.owner = self.active_device;
                    self.project_fbs.client.request(self.project_fb_source(), ui.ctx());
                }
                Err(error) => view.message = error,
            }
        }
        if let Some((library, text)) = add_example {
            match self.add_library_example(&library, &text, &view.bundled) {
                Ok(added) if added.is_empty() => {}
                Ok(added) => {
                    self.project_message = crate::i18n::format("Also added, as the example uses them: {}.", &[&added.join(", ")]);
                    refresh_blocks = true;
                }
                Err(error) => view.message = error,
            }
        }
        if let Some(source) = analyse_package {
            self.library_inspection.get_or_insert_with(semantic::Client::default).request(source, ui.ctx());
        }
        if refresh_blocks {
            self.project_fbs.owner = self.active_device;
            self.project_fbs.client.request(self.project_fb_source(), ui.ctx());
        }
        if let Some((package, index)) = open_source {
            if let Some(object) = project_export(&package, index, &self.objects, self.active_device) {
                self.open(Tab::Object(object));
            } else { view.message = crate::i18n::tr("The project has another version of this library. Choose that version to see its source.").into(); }
        }
        ui.ctx().data_mut(|data| data.insert_temp(id, view));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn package() -> Package { repository::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml").as_path()).unwrap() }
    #[test]
    fn catalogue_search_combines_words_across_namespace_description_and_exports() {
        let package = package();
        assert!(matches_package(&package, " CONTROL schedule 0.2.0 "));
        assert!(matches_package(&package, "lead WEEKLY"));
        assert!(!matches_package(&package, "schedule battery"));
        assert!(matches_package(&package, ""));
    }
    #[test]
    fn installation_distinguishes_missing_exact_and_conflicting_snapshot() {
        let package = package();
        assert_eq!(installation(&package, &[]), Installation::Missing);
        assert_eq!(installation(&package, std::slice::from_ref(&package)), Installation::Exact);
        let mut different = package.clone();different.sha256 = "0".repeat(64);
        assert_eq!(installation(&package, &[different]), Installation::Conflict);
        let mut older = package.clone();older.manifest.version = "0.1.0".into();
        assert_eq!(installation(&package, &[older]), Installation::Missing);
    }
    #[test]
    fn references_are_scoped_to_target_and_check_both_version_and_hash() {
        let package = package();let mut studio = Studio::new();studio.add_library(&package).unwrap();
        assert_eq!(reference_label(&package, &studio.objects, None).as_deref(), Some("Referenced by target"));
        assert!(reference_label(&package, &studio.objects, Some(99)).is_none());
        let mut other = package.clone();other.manifest.version = "0.3.0".into();
        assert_eq!(reference_label(&other, &studio.objects, None).as_deref(), Some("Target uses version 0.2.0"));
        other.manifest.version = "0.2.0".into();other.sha256 = "0".repeat(64);
        assert!(reference_label(&other, &studio.objects, None).unwrap().contains("different contents"));
    }
    #[test]
    fn included_catalogue_paths_load_verified_distinct_packages() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ids = std::collections::BTreeSet::new();
        for path in BUNDLED {
            let package = repository::read(&root.join(path)).unwrap();
            assert!(ids.insert(package.manifest.id));
            assert!(!package.manifest.exports.is_empty());
        }
        assert_eq!(ids.len(), 19);
    }
    #[test]
    fn a_library_says_what_it_is_for_and_gives_its_example_as_a_program() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bundled: Vec<Package> = BUNDLED.iter().map(|path| repository::read(&root.join(path)).unwrap()).collect();
        for path in BUNDLED {
            let package = repository::read(&root.join(path)).unwrap();
            assert_ne!(about(&package.manifest), package.manifest.description, "{path} has no line of its own");
            for index in 0..package.manifest.exports.len() {
                assert!(!help::first_sentence(&help::description(&package, index)).is_empty());
            }
            let Some(example) = example_program(root.join(path).parent().unwrap()) else { continue };
            let mut studio = Studio::new();
            studio.add_library_with_requirements(&package, &root).unwrap();
            studio.add_library_example(short_name(&package.manifest.name), &example, &bundled).unwrap();
            let object = studio.objects.last().unwrap();
            assert!(object.name.ends_with("Example") && object.kind == objects::Kind::Program, "{}", object.name);
            assert_eq!(task::program_name(&object.source).as_deref(), Some(object.name.as_str()), "{path}");
            studio.add_library_example(short_name(&package.manifest.name), &example, &bundled).unwrap();
            if path.contains("ev-chargers") {
                assert!(studio.objects.iter().any(|o| o.name == "FB_HAN_DECODE"), "the example reads the meter too");
            }
            assert!(studio.objects.last().unwrap().name.ends_with("Example2"));
        }
    }
    #[test]
    fn a_library_left_out_by_the_installer_is_not_an_error() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert!(bundled_folder_present(&root.join(BUNDLED[0])));
        assert!(!bundled_folder_present(&root.join("libraries/not-installed/0.1.0/library.toml")));
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;
    fn package() -> Package { repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml")).unwrap() }
    #[test]
    fn preview_bounds_preserve_unicode_and_do_not_truncate_small_sources() {
        assert_eq!(preview_text("(* måling *)"), "(* måling *)");
        let source = format!("{}ø rest", "a".repeat(SOURCE_PREVIEW_LIMIT - 1));
        let preview = preview_text(&source);
        assert_eq!(preview.len(), SOURCE_PREVIEW_LIMIT - 1);
        assert!(source.starts_with(preview));
    }
    #[test]
    fn source_selection_and_package_changes_invalidate_highlight_cache() {
        let package = package();
        let before = package.sources.clone();
        let mut view = View::default();view.select_package(package.clone());
        let first = source_job(&package, 0, Dialect::Portable, true, &mut view.source_cache).unwrap().text.clone();
        assert!(first.contains("FUNCTION_BLOCK FB_LEAD_LAG"));
        let second = source_job(&package, 1, Dialect::Portable, true, &mut view.source_cache).unwrap().text.clone();
        assert!(second.contains("FUNCTION_BLOCK FB_SCHEDULE"));
        assert_ne!(first, second);
        assert!(source_job(&package, usize::MAX, Dialect::Portable, true, &mut view.source_cache).is_none());
        view.selected_export = 1;view.select_package(package.clone());
        assert_eq!(view.selected_export, 1);assert!(view.source_cache.is_none());
        assert_eq!(package.sources, before);
    }
    #[test]
    fn rendering_source_preview_does_not_change_project_or_package() {
        let package = package();let mut studio = Studio::new();
        let before = studio.project_text().unwrap();
        let context = egui::Context::default();
        let id = egui::Id::unique(("library-repository", studio.active_device, studio.main_epoch));
        let mut view = View { loaded: true, ..Default::default() };view.select_package(package.clone());
        context.data_mut(|data| data.insert_temp(id, view));
        let _ = procerion_ui::preview::run(&context, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.library_view(ui));
        });
        let result = context.data_mut(|data| data.get_temp::<View>(id)).unwrap();
        assert_eq!(result.preview.unwrap().sources, package.sources);
        assert!(result.source_cache.is_none(), "Source stays collapsed until requested");
        assert_eq!(studio.project_text().unwrap(), before);
        assert!(!studio.runtime.busy());
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    fn package() -> Package { repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml")).unwrap() }
    #[test]
    fn navigation_requires_exact_export_identity_in_active_target() {
        let package = package();let mut studio = Studio::new();studio.add_library(&package).unwrap();
        assert_eq!(project_export(&package, 0, &studio.objects, None), Some(0));
        assert_eq!(project_export(&package, 1, &studio.objects, None), Some(1));
        assert!(project_export(&package, 0, &studio.objects, Some(99)).is_none());
        assert!(project_export(&package, usize::MAX, &studio.objects, None).is_none());
        let before = studio.project_text().unwrap();
        studio.open(Tab::Object(project_export(&package, 1, &studio.objects, None).unwrap()));
        assert_eq!(studio.active, Tab::Object(1));
        assert_eq!(studio.project_text().unwrap(), before);
        assert!(!studio.runtime.busy());
    }
    #[test]
    fn mismatched_version_snapshot_or_modified_source_never_opens_a_name_match() {
        let package = package();let mut studio = Studio::new();studio.add_library(&package).unwrap();
        let mut other = package.clone();other.manifest.version = "0.3.0".into();
        assert!(project_export(&other, 0, &studio.objects, None).is_none());
        other = package.clone();other.sha256 = "0".repeat(64);
        assert!(project_export(&other, 0, &studio.objects, None).is_none());
        studio.objects[0].source.push_str("\n(* modified *)");
        assert!(project_export(&package, 0, &studio.objects, None).is_none());
        assert_eq!(project_export(&package, 1, &studio.objects, None), Some(1));
    }
    #[test]
    fn duplicate_exports_are_ambiguous_and_other_target_copies_are_ignored() {
        let package = package();let mut studio = Studio::new();studio.add_library(&package).unwrap();
        let mut other = Studio::new();other.add_library(&package).unwrap();
        let mut duplicate = other.objects.remove(0);duplicate.owner = Some(99);studio.objects.push(duplicate);
        assert_eq!(project_export(&package, 0, &studio.objects, None), Some(0));
        assert_eq!(project_export(&package, 0, &studio.objects, Some(99)), Some(2));
        studio.objects[2].owner = None;
        assert!(project_export(&package, 0, &studio.objects, None).is_none());
    }
}

#[cfg(test)]
mod interface_tests {
    use super::*;
    fn package() -> Package { repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml")).unwrap() }
    #[test]
    fn inspection_is_verified_package_only_and_snapshot_specific() {
        let package = package();let source = inspection_source(&package).unwrap();
        for export in &package.manifest.exports { assert!(source.contains(&crate::build_diagnostics::marker(&export.name, None))); }
        assert!(!source.contains("MainInstance"));
        let mut other = package.clone();other.sha256 = "0".repeat(64);
        assert_ne!(inspection_source(&other).unwrap(), source);
        other = package.clone();other.sources[0].push_str("changed");assert!(inspection_source(&other).is_err());
        other = package.clone();other.sources.pop();assert!(inspection_source(&other).is_err());
    }
    fn report() -> Result<semantic::Report, String> {
        Ok(serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,"symbols":[{
            "name":"FB_SCHEDULE","kind":"functionBlock","scope":"GLOBAL","datatype":"FB_SCHEDULE",
            "location":{"source":"FB_SCHEDULE","object":null,"line":1,"column":1,"message":"","code_line":""},
            "parameters":[{"name":"Shared","datatype":"ARRAY[1..3] OF REAL","direction":"VAR_IN_OUT"}]
        }]})).unwrap())
    }
    #[test]
    fn compiler_interface_rejects_stale_ambiguous_and_error_results() {
        let mut result = report();
        let parameters = inspected_parameters("snapshot", "snapshot", Some(&result), "FB_SCHEDULE").unwrap();
        assert_eq!(parameters[0].datatype, "ARRAY[1..3] OF REAL");assert_eq!(parameters[0].direction, "VAR_IN_OUT");
        assert!(inspected_parameters("new snapshot", "snapshot", Some(&result), "FB_SCHEDULE").is_err());
        assert!(inspected_parameters("snapshot", "snapshot", Some(&result), "FB_OTHER").is_err());
        let report = result.as_mut().unwrap();report.symbols.push(report.symbols[0].clone());
        assert!(inspected_parameters("snapshot", "snapshot", Some(&result), "FB_SCHEDULE").is_err());
        let report = result.as_mut().unwrap();report.symbols.pop();
        report.diagnostics.push(semantic::Finding { location: report.symbols[0].location.clone(), severity:"error".into(), suggestion:String::new() });
        assert!(inspected_parameters("snapshot", "snapshot", Some(&result), "FB_SCHEDULE").is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_library_inspection_before_installation_preserves_project_and_palette() {
        let previous = std::env::current_dir().unwrap();std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = std::panic::catch_unwind(|| {
            let mut studio = Studio::new();let before = studio.project_text().unwrap();
            let palette = studio.project_fbs.client.source.clone();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            for (path, name, inputs, outputs) in [("libraries/control/0.2.0/library.toml", "FB_SCHEDULE", 7, 5), ("libraries/foundation/0.7.0/library.toml", "FB_STATE_MACHINE", 9, 6)] {
                let package = repository::read(&root.join(path)).unwrap();let source = inspection_source(&package).unwrap();
                let client = studio.library_inspection.get_or_insert_with(semantic::Client::default);
                client.request(source.clone(), &egui::Context::default());
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                while client.busy && std::time::Instant::now() < deadline { client.poll();std::thread::sleep(std::time::Duration::from_millis(5)); }
                assert!(!client.busy);
                let parameters = inspected_parameters(&source, &client.result_source, client.result.as_ref(), name).unwrap();
                assert_eq!(parameters.iter().filter(|p| p.direction == "VAR_INPUT").count(), inputs);
                assert_eq!(parameters.iter().filter(|p| p.direction == "VAR_OUTPUT").count(), outputs);
            }
            assert_eq!(studio.project_text().unwrap(), before);assert!(studio.objects.is_empty());
            assert_eq!(studio.project_fbs.client.source, palette);assert!(!studio.runtime.busy());
        });
        std::env::set_current_dir(previous).unwrap();if let Err(error) = result { std::panic::resume_unwind(error); }
    }
}

#[cfg(test)]
mod scaffold_compiler_tests {
    use super::*;
    #[test]
    #[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
    fn real_library_scaffolds_typecheck_compile_and_execute_with_inout_arrays() {
        let previous = std::env::current_dir().unwrap();std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = std::panic::catch_unwind(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let package = repository::read(&root.join("libraries/control/0.2.0/library.toml")).unwrap();
            let custom = "TYPE T_SharedValues : ARRAY[1..3] OF REAL; END_TYPE\nFUNCTION_BLOCK FB_SCAFFOLD_INOUT\nVAR_INPUT Enable:BOOL:=TRUE; END_VAR\nVAR_IN_OUT Shared:T_SharedValues; END_VAR\nVAR_OUTPUT Value:REAL; END_VAR\nIF Enable THEN Shared[1]:=Shared[1]+1.0; END_IF; Value:=Shared[1];\nEND_FUNCTION_BLOCK";
            let anonymous = custom.replace("TYPE T_SharedValues : ARRAY[1..3] OF REAL; END_TYPE\n", "").replace("FB_SCAFFOLD_INOUT", "FB_SCAFFOLD_ANONYMOUS").replace("Shared:T_SharedValues", "Shared:ARRAY[1..3] OF REAL");
            for (type_name, base) in [("FB_SCHEDULE", package.sources.join("\n")), ("FB_SCAFFOLD_INOUT", custom.to_owned()), ("FB_SCAFFOLD_ANONYMOUS", anonymous)] {
                let mut client = semantic::Client::default();
                let source = format!("{}{}\n(* @procerion-end-source *)\nPROGRAM __ScaffoldAnalysis END_PROGRAM", crate::build_diagnostics::marker(type_name, None), base);
                client.request(source.clone(), &egui::Context::default());
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                while client.busy && std::time::Instant::now() < deadline { client.poll();std::thread::sleep(std::time::Duration::from_millis(5)); }
                assert!(!client.busy);
                let parameters = inspected_parameters(&source, &client.result_source, client.result.as_ref(), type_name).unwrap();
                let instance = crate::library_scaffold::suggested_instance(type_name);
                if type_name == "FB_SCAFFOLD_ANONYMOUS" {
                    assert!(crate::library_scaffold::scaffold(type_name, &instance, parameters).is_err());
                    continue;
                }
                let snippet = crate::library_scaffold::scaffold(type_name, &instance, parameters).unwrap();
                let artifact = crate::build::compile(format!("{base}\nPROGRAM Main\n{snippet}END_PROGRAM")).unwrap();
                let generated = std::fs::read_dir(std::path::Path::new(&artifact.zip).parent().unwrap()).unwrap()
                    .filter_map(Result::ok).map(|entry| entry.path().join("generated")).find(|path| path.is_dir()).unwrap();
                let run = std::process::Command::new("node").arg("scripts/run-native-check.mjs").arg(generated).arg("scripts/library-scaffold-native-harness.cpp").output().unwrap();
                assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
                assert!(String::from_utf8_lossy(&run.stdout).contains("Library scaffold passed"));
            }
        });
        std::env::set_current_dir(previous).unwrap();if let Err(error) = result { std::panic::resume_unwind(error); }
    }
}

#[cfg(test)]
mod instance_selection_tests {
    use super::*;
    #[test]
    fn names_survive_export_package_and_repeated_selection() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let package = repository::read(&root.join("libraries/control/0.2.0/library.toml")).unwrap();
        let other = repository::read(&root.join("libraries/foundation/0.6.0/library.toml")).unwrap();
        let mut view = View::default();view.select_package(package.clone());
        view.instance_name = "CustomPump".into();view.select_export(0);
        assert_eq!(view.instance_name, "CustomPump");
        view.select_export(1);view.instance_name = "CustomClock".into();view.select_export(0);
        assert_eq!(view.instance_name, "CustomPump");
        view.select_package(other);view.select_package(package.clone());
        assert_eq!(view.selected_export, 0);view.select_export(1);
        assert_eq!(view.instance_name, "CustomClock");
        view.select_export(usize::MAX);assert_eq!(view.instance_name, "CustomClock");
        let mut different = package;different.sha256.push('x');view.select_package(different);
        assert_ne!(view.instance_name, "CustomPump");
    }
    #[test]
    fn scaffold_preview_preserves_generated_text() {
        let source = "VAR\n    Pump : FB_PUMP;\nEND_VAR\nPump();\n";
        let original = source.to_owned();let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show_scaffold(ui, source, Dialect::default()));
        });
        assert_eq!(source, original);
    }
}

#[cfg(test)]
mod remembered_export_tests {
    use super::*;
    #[test]
    fn restores_export_after_package_switch_and_reset_is_scoped() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let package = repository::read(&root.join("libraries/control/0.2.0/library.toml")).unwrap();
        let other = repository::read(&root.join("libraries/foundation/0.6.0/library.toml")).unwrap();
        let mut view = View::default();view.select_package(package.clone());
        view.instance_name = "PumpCustom".into();view.select_export(1);view.instance_name = "ClockCustom".into();
        view.select_package(other);view.select_package(package.clone());
        assert_eq!(view.selected_export, 1);assert_eq!(view.instance_name, "ClockCustom");
        view.reset_instance();assert_eq!(view.instance_name, crate::library_scaffold::suggested_instance(&package.manifest.exports[1].name));
        view.select_export(0);assert_eq!(view.instance_name, "PumpCustom");
        view.select_export(1);assert_ne!(view.instance_name, "ClockCustom");
        view.selected_exports.insert(package.sha256.clone(), usize::MAX);
        view.preview = None;view.select_package(package);assert_eq!(view.selected_export, 0);
    }
}

#[cfg(test)]
mod export_search_tests {
    use super::*;
    #[test]
    fn search_selects_exact_export_with_package_metadata_and_preserves_names() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let package = repository::read(&root.join("libraries/control/0.2.0/library.toml")).unwrap();
        let matches = matching_exports(&package, " CONTROL schedule 0.2.0 ");
        assert_eq!(matches.len(), 1);assert_eq!(package.manifest.exports[matches[0]].name, "FB_SCHEDULE");
        assert_eq!(matching_exports(&package, "").len(), package.manifest.exports.len());
        assert!(matching_exports(&package, "missing-block").is_empty());
        let mut view = View::default();view.select_package(package.clone());view.select_export(matches[0]);
        view.instance_name = "ClockCustom".into();view.remember_instance();
        view.select_export(0);view.select_package(package);view.select_export(matches[0]);
        assert_eq!(view.instance_name, "ClockCustom");
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;
    fn package() -> Package { repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml")).unwrap() }
    #[test]
    fn catalogue_groups_identity_deduplicates_hash_and_orders_versions_numerically() {
        let package = package();let mut older = package.clone();older.manifest.version = "0.9.0".into();older.sha256 = "older".into();
        let mut latest = package.clone();latest.manifest.version = "0.10.0".into();latest.sha256 = "latest".into();
        let grouped = catalogue(&[package.clone(), latest], &[package, older]);
        assert_eq!(grouped.len(), 1);assert_eq!(grouped[0].len(), 3);
        assert_eq!(grouped[0][0].manifest.version, "0.10.0");assert_eq!(grouped[0][1].manifest.version, "0.9.0");
    }
    #[test]
    fn removing_library_blocks_external_uses_and_stale_reviews_and_remaps_tabs() {
        let package = package();let mut studio = Studio::new();studio.add_library(&package).unwrap();
        let id = &package.manifest.id;let name = &package.manifest.exports[0].name;
        let (_, references) = studio.library_removal_review(id).unwrap();assert!(references.is_empty());
        let snapshot = studio.library_removal_snapshot().unwrap();
        studio.active_device = Some(999);
        assert!(studio.remove_project_library(id, &snapshot).is_err());
        studio.active_device = None;
        let mut consumer = objects::Object::new(None, "Consumer".into(), objects::Kind::Program, objects::Language::St, "BOOL");
        consumer.source = format!("PROGRAM Consumer VAR Pump : {name}; END_VAR END_PROGRAM");studio.objects.push(consumer);
        assert!(studio.remove_project_library(id, &snapshot).is_err());
        let snapshot = studio.library_removal_snapshot().unwrap();assert!(!studio.library_removal_review(id).unwrap().1.is_empty());
        assert!(studio.remove_project_library(id, &snapshot).is_err());
        studio.objects.last_mut().unwrap().source = "PROGRAM Consumer END_PROGRAM".into();
        studio.tabs = vec![Tab::Main, Tab::Object(0), Tab::Object(2)];studio.active = Tab::Object(2);
        let snapshot = studio.library_removal_snapshot().unwrap();assert_eq!(studio.remove_project_library(id, &snapshot).unwrap(), 2);
        assert_eq!(studio.objects.len(), 1);assert_eq!(studio.objects[0].name, "Consumer");
        assert_eq!(studio.active, Tab::Object(0));assert_eq!(studio.tabs, vec![Tab::Main, Tab::Object(0)]);
    }
}

#[cfg(test)]
mod catalogue_ui_tests {
 use super::*;
 #[test]
 fn scale_query_renders_export_and_single_project_catalogue_without_mutating_sources(){
  let package=repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/signal-processing/0.6.0/library.toml")).unwrap();
  let hits=matching_exports(&package,"scale");assert!(hits.iter().any(|&i|package.manifest.exports[i].name=="FB_ANALOG_SCALE"));
  assert!(matching_exports(&package,"scaling REAL").iter().any(|&i|package.manifest.exports[i].name=="FB_ANALOG_SCALE"));
  let mut app=Studio::new();app.add_library(&package).unwrap();let before=app.project_text().unwrap();
  let ctx=egui::Context::default();let id=egui::Id::unique(("library-repository",app.active_device,app.main_epoch));
  ctx.data_mut(|d|d.insert_temp(id,View{bundled:vec![package],loaded:true,query:"scale".into(),..Default::default()}));
  let output=procerion_ui::preview::run(&ctx, egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,1200.))),..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|app.library_view(ui));});
  fn texts(shape:&egui::epaint::Shape,out:&mut String){match shape {egui::epaint::Shape::Text(t)=>out.push_str(t.galley.text()),egui::epaint::Shape::Vec(v)=>for shape in v{texts(shape,out)},_=>{}}}
  let mut rendered=String::new();for shape in output.shapes{texts(&shape.shape,&mut rendered);}
  assert!(rendered.contains("FB_ANALOG_SCALE"),"{rendered}");assert!(rendered.contains("Remove"));assert!(!rendered.contains("Project libraries"));
  assert_eq!(app.project_text().unwrap(),before);
 }
}

#[cfg(test)]
mod upgrade_tests {
    use super::*;
    fn foundation(version: &str) -> Package {
        repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../libraries/foundation/{version}/library.toml"))).unwrap()
    }
    #[test]
    fn upgrade_keeps_the_objects_replaces_sources_and_adds_new_exports() {
        let mut studio = Studio::new();
        let old = foundation("0.5.0");
        studio.add_library(&old).unwrap();
        let before: Vec<_> = studio.objects.iter().enumerate().filter(|(_, o)| o.library.is_some()).map(|(index, o)| (index, o.name.clone())).collect();
        assert_eq!(before.len(), 5);
        let new = foundation("0.7.0");
        assert_eq!(studio.upgrade_library(&new).unwrap(), (5, 1));
        let library: Vec<_> = studio.objects.iter().filter(|o| o.library.is_some()).collect();
        assert_eq!(library.len(), 6);
        // Every export keeps its place in the object list (open tabs refer to it).
        for (index, name) in &before {
            let object = &studio.objects[*index];
            assert_eq!(&object.name, name);
            let lock = object.library.as_ref().unwrap();
            assert_eq!(lock.version, "0.7.0");
            lock.validate(&object.source).unwrap();
            assert!(object.source.contains(": TIME"), "{name} still has REAL seconds");
        }
        assert!(library.iter().any(|o| o.name == "FB_STATE_MACHINE"));
        studio.validate_library_sources().unwrap();
        // The same version again, and a version without FB_STATE_MACHINE, are refused unchanged.
        let text = studio.project_text().unwrap();
        assert!(studio.upgrade_library(&new).unwrap_err().contains("already uses"));
        assert!(studio.upgrade_library(&old).unwrap_err().contains("FB_STATE_MACHINE"));
        assert_eq!(text, studio.project_text().unwrap());
        // A library the target does not use is added, not upgraded.
        let mut empty = Studio::new();
        assert!(empty.upgrade_library(&new).is_err());
        assert!(empty.objects.iter().all(|o| o.library.is_none()));
    }
    /// Studio 0.999.178: a library may export functions; sync 0.2.0 adds LOCK(m) and the rest,
    /// which come in as functions, also when the target upgrades from 0.1.0.
    #[test]
    fn functions_are_exported_and_added_as_functions() {
        let sync = |version: &str| repository::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../libraries/sync/{version}/library.toml"))).unwrap();
        let new = sync("0.2.0");
        let kinds: Vec<_> = (0..new.manifest.exports.len()).map(|i| (new.manifest.exports[i].name.as_str(), new.export_kind(i))).collect();
        assert_eq!(kinds[0], ("MUTEX", objects::Kind::FunctionBlock));
        assert_eq!(kinds[2], ("LOCK", objects::Kind::Function));
        assert_eq!(kinds.iter().filter(|(_, kind)| *kind == objects::Kind::Function).count(), 6);
        let mut studio = Studio::new();
        studio.add_library(&sync("0.1.0")).unwrap();
        assert_eq!(studio.upgrade_library(&new).unwrap(), (2, 6));
        let lock = studio.objects.iter().position(|o| o.name == "LOCK").unwrap();
        assert_eq!(studio.objects[lock].kind, objects::Kind::Function);
        assert!(studio.objects[lock].source.contains("FUNCTION LOCK : BOOL"));
        studio.validate_library_sources().unwrap();
        // The library view finds the exact export again by its kind.
        assert_eq!(project_export(&new, 2, &studio.objects, None), Some(lock));
        // A source with two POUs, or one that is not a POU, is still refused.
        let dir = std::env::temp_dir().join(format!("procerion-function-library-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (source, ok) in [("FUNCTION F : INT\nF := 1;\nEND_FUNCTION\n", true), ("FUNCTION F : INT\nF := 1;\nEND_FUNCTION\nFUNCTION_BLOCK G\nEND_FUNCTION_BLOCK\n", false), ("TYPE F : INT; END_TYPE\n", false)] {
            std::fs::write(dir.join("F.st"), source).unwrap();
            let sha = repository::hash_for_test(source.as_bytes());
            std::fs::write(dir.join("library.toml"), format!("schema_version = 1\nid = \"org.example.f\"\nversion = \"1.0.0\"\nname = \"F\"\nnamespace = \"F\"\ncompiler = \"strucpp-0.8.1\"\nlicense = \"MIT\"\ndescription = \"\"\n\n[[exports]]\nname = \"F\"\nfile = \"F.st\"\nsha256 = \"{sha}\"\n")).unwrap();
            assert_eq!(repository::read(&dir.join("library.toml")).is_ok(), ok, "{source}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    /// A library that names others under [[requires]] brings those the target lacks, all or
    /// none; a target with a version that does not suit is told to upgrade it first.
    #[test]
    fn a_library_brings_the_libraries_it_needs() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let chargers = catalogue_package(&base, "org.procerion.library.ev-chargers", "0.1.1").unwrap();
        assert_eq!(chargers.manifest.requires.len(), 2);
        let mut studio = Studio::new();
        let added = studio.add_library_with_requirements(&chargers, &base).unwrap();
        assert_eq!(added, ["Procerion Serial 0.1.0", "Procerion Modbus 0.3.0"]);
        for name in ["FB_SERIAL_PORT", "FB_MODBUS_MASTER", "FB_MODBUS_POLL", "FB_VESTEL_EVC04"] {
            assert!(studio.objects.iter().any(|o| o.name == name), "{name}");
        }
        // The project with the libraries' functions (MB_TO_REAL …) opens again after saving.
        assert!(studio.objects.iter().any(|o| o.kind == objects::Kind::Function && o.library.is_some()));
        let path = std::env::temp_dir().join(format!("procerion-required-libraries-{}.procerion", std::process::id()));
        std::fs::write(&path, studio.project_text().unwrap()).unwrap();
        let opened = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(opened.unwrap().4.len(), studio.objects.len());
        // A target that has them already gets only the library itself.
        let mut again = Studio::new();
        again.add_library(&catalogue_package(&base, "org.procerion.library.serial", "0.1.0").unwrap()).unwrap();
        assert_eq!(again.add_library_with_requirements(&chargers, &base).unwrap(), ["Procerion Modbus 0.3.0"]);
        // An older modbus does not suit: nothing is added.
        let mut old = Studio::new();
        old.add_library(&catalogue_package(&base, "org.procerion.library.modbus", "0.2.0").unwrap()).unwrap();
        let before = old.objects.len();
        let error = old.add_library_with_requirements(&chargers, &base).unwrap_err();
        assert!(error.contains("0.2.0"), "{error}");
        assert_eq!(old.objects.len(), before);
        // An upgrade from 0.1.0 brings them too.
        let mut upgrade = Studio::new();
        upgrade.add_library(&catalogue_package(&base, "org.procerion.library.ev-chargers", "0.1.0").unwrap()).unwrap();
        let (_, required) = upgrade.upgrade_library_with_requirements(&chargers, &base).unwrap();
        assert_eq!(required.len(), 2);
        let requirement = repository::Requirement { id: "x".into(), version: "0.3.0".into() };
        assert!(requirement.met_by("0.3.0") && requirement.met_by("0.3.2"));
        assert!(!requirement.met_by("0.2.9") && !requirement.met_by("0.4.0"));
        let stable = repository::Requirement { id: "x".into(), version: "1.2.0".into() };
        assert!(stable.met_by("1.5.0") && !stable.met_by("2.0.0"));
    }
}
