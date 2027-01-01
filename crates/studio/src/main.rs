mod add_device;
mod page;
mod assistant;
mod assistant_api;
mod dock_layout;
mod bindings;
mod cli;
mod headless;
mod headless_design;
mod headless_run;
mod mcp_server;
mod bus_devices;
mod block_symbols;
mod branding;
mod build;
mod codesys_import;
mod electrical_files;
mod diagram_export;
mod diagram_json;
mod diagram_pages;
mod electrical_import;
mod electrical_plan;
mod build_diagnostics;
mod build_output;
mod build_workflow;
mod channel_batch;
mod conversion_dialog;
mod device_analysis;
mod device_removal;
mod device_tools;
mod devices;
mod document_tab;
mod editor;
mod execute_edit;
mod extension_catalog;
mod extension_store;
mod preferences;
mod fb_interface;
mod fbd;
mod fbd_arrange;
mod fbd_compile;
mod fbd_fragment;
mod fbd_messages;
mod fbd_types;
mod fbd_ui;
mod module_ports;
mod pin_values;
mod git_update;
mod i18n;
mod icons;
mod io_address_proposals;
mod device_catalog;
mod device_drawing;
mod status_messages;
mod device_view;
mod diagram_tools;
mod io_addresses;
mod io_declare;
mod io_mapping;
mod io_messages;
mod io_rack;
mod io_topology;
mod field_points;
mod field_list;
mod bacnet_list;
mod bacnet_view;
mod eip_view;
mod eds;
mod esi;
// The PROFINET driver's GSDML reader, for the GSDML files the user imports (own devices).
#[allow(dead_code)]
#[path = "../../../drivers/profinet/src/gsdml.rs"]
mod gsdml;
mod own_devices;
mod profinet_parameters;
mod knx_setup;
mod plc_extensions;
mod plc_hmi;
mod plc_opcua;
mod plc_services;
#[cfg(test)]
mod lab_example;
mod ladder;
mod ladder_blocks;
mod ladder_file;
mod ladder_messages;
mod ladder_variables;
mod library_repository;
mod library_scaffold;
mod library_view;
mod main_document;
mod message_filter;
mod message_navigation;
mod modbus_view;
mod networks;
mod object_actions;
mod objects;
mod online_values;
mod preview;
#[cfg(test)]
mod ui_preview;
#[cfg(test)]
mod template_brewing;
#[cfg(test)]
mod template_ventilation;
#[cfg(test)]
mod template_brewing_sfc;
#[cfg(test)]
mod template_ev_charging;
#[cfg(test)]
mod example_projects;
use plc_studio::profiles;
mod plcopen;
mod plcopen_fbd;
mod plcopen_import;
mod plcopen_ld;
mod plcopen_sfc;
mod plcopen_fbd_import;
mod project;
mod project_backup;
mod project_git;
mod project_info;
mod visu_designer;
mod visu_symbols;
mod visualizations;
mod project_recovery;
mod project_report;
mod project_search;
mod project_shortcuts;
mod project_templates;
mod recent;
mod help_view;
mod rename_view;
mod commissioning;
mod commissioning_report;
mod commissioning_ui;
mod report_pdf;
mod runtime;
mod runtime_certificates;
mod runtime_users;
mod service_log;
mod scope;
mod comtrade;
mod logger_csv;
mod records;
mod records_ui;
mod scope_analysis;
mod scope_panels;
mod scope_view_templates;
mod scope_views;
mod scope_math;
mod scope_expr;
mod scope_filter;
mod scope_flicker;
mod scope_icons;
mod recipes;
mod online_change;
mod outside_change;
mod plc_compare;
mod cross_reference;
mod cross_reference_view;
mod static_analysis;
mod profiler;
mod debugger;
mod test_manager;
mod retained_view;
mod alarm_config;
mod data_examples;
mod data_sources;
mod extension_setup;
mod alarm_history;
mod scope_trace;
mod traces;
mod tree_view;
mod symbol_config;
mod var_access;
use procerion_ui::wide_table;
mod sfc;
mod sfc_ui;
mod simulation;
mod runtime_io;
mod runtime_io_source;
mod semantic;
mod semantic_completion;
mod signature_help;
mod source_bundle;
mod splash;
mod st_assignments;
mod st_commands;
mod st_comments;
mod st_delimiters;
mod st_diagnostics;
mod st_documentation;
mod st_duplicate;
mod st_enter;
mod st_file;
mod st_goto;
mod st_guides;
mod st_hover;
mod st_indent;
mod st_marks;
mod st_messages;
mod st_move;
mod st_navigation;
mod st_outline;
mod st_pairing;
mod st_peek;
mod st_position;
mod st_references;
mod st_reindent;
mod st_rename;
mod st_search;
mod st_selection;
mod st_snippets;
mod st_spacing;
mod st_spacing_preview;
mod start_recent;
mod start_screen;
mod project_tools;
mod engineering;
mod device_settings;
mod spelling;
mod startup;
mod symbol_search;
mod symbols_panel;
mod task;
mod task_examples;
mod task_view;
mod template_loading;
mod template_dialog;
mod ribbon;
mod template_import;
mod template_setup;
mod packages;
mod user_templates;
mod theme;
mod tree_issues;
mod user_fb;
mod wago_view;
mod watch_export;
mod watch_force;
mod watch_format;
mod variable_drag;
mod variable_picker;
mod watch_requests;
mod watch_selection;
mod watch_trend;
#[cfg(test)]
mod workflow_tests;
#[cfg(test)]
mod first_steps;
mod zoom;

use crate::ladder::LadderEditor as _;
use eframe::egui::{self, RichText};
use icons::Icon;
use tree_view::Row;
use plc_catalog::RuntimeCatalog;
use st_language::Dialect;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Tab {
    Main,
    Object(usize),
    ProjectInfo,
    Visu(usize),
    Libraries,
    Tasks,
    Io,
    Devices,
    Runtimes,
    Connection,
    Knx,
    DeviceView,
    /// The scope (Studio 0.999.134).
    Scope,
    /// The PLC's symbol configuration (Studio 0.999.193).
    Symbols,
    /// A recipe definition of the selected PLC (Studio 0.999.194).
    Recipes(usize),
    /// The selected PLC's alarm configuration (Studio 0.999.195).
    Alarms,
    DataSources,
    /// The settings of a device that is not a PLC, by its number (Studio 0.999.363).
    Settings(u32),
}
impl Tab {
    fn label(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::ProjectInfo => crate::i18n::tr("Project information"),
            Self::Visu(_) => "Visualisering",
            Self::Main => "Main (PRG)",
            Self::Object(_) => "POU",
            Self::Libraries => "Biblioteker",
            Self::Tasks => "Task-konfigurasjon",
            Self::Io => "I/O-konfigurasjon",
            Self::Devices => "Enhetsbeskrivelser",
            Self::Runtimes => crate::i18n::tr("Utvidelser"),
            Self::Connection => "Runtime-tilkobling",
            Self::Knx => "KNX",
            Self::DeviceView => "Enhetsvisning",
            Self::Scope => "Skop",
            Self::Symbols => crate::i18n::tr("Symbol Configuration"),
            Self::Recipes(_) => crate::i18n::tr("Recipes"),
            Self::Alarms => crate::i18n::tr("Alarm Configuration"),
            Self::DataSources => crate::i18n::tr("Data Sources"),
            Self::Settings(_) => crate::i18n::tr("Device settings"),
        })
    }
}

struct Studio {
    start: start_screen::StartScreen,
    /// Simulate was pressed in a project that got its PLC then.
    simulate_when_ready: bool,
    splash: splash::State,
    pending_template: Option<project_templates::Prepared>,
    project_info: Option<project_info::Information>,
    project_tools: project_tools::Tools,
    engineering: engineering::Engineering,
    settings_pages: device_settings::Pages,
    visu_designers: std::collections::BTreeMap<String, visu_designer::Designer>,
    visu_dialogs: visualizations::Dialogs,
    trace_dialogs: traces::Dialogs,
    template_dialog: Option<template_dialog::Dialog>,
    template_import: Option<template_import::Dialog>,
    ribbon: ribbon::Ribbon,
    symbol_view: symbol_config::View,
    symbol_remove: Option<u64>,
    recipe_view: recipes::View,
    alarm_view: alarm_config::View,
    data_view: data_sources::View,
    extension_tools: extension_setup::Tools,
    project_package: project_git::package::Job,
    report_pdf: report_pdf::Exporter,
    project_git: project_git::Panel,
    /// The outcome of the last extension tool start, shown on the connection page.
    tool_message: Option<(String, bool)>,
    git_update: git_update::Gate,
    io_mapping_search: String,
    io_module_selection: std::collections::BTreeMap<(u64, u64), u16>,
    modbus_inspector: modbus_view::Inspector,
    knx_view: knx_setup::View,
    device_view: device_view::View,
    channel_reads: std::collections::BTreeMap<(u64, u64, u16), modbus_view::Inspector>,
    io_address_history: std::collections::BTreeMap<(u64, u64, u16), io_address_proposals::History>,
    wago_scanners: std::collections::BTreeMap<(u64, u64), wago_view::Scanner>,
    project_fbs: user_fb::Catalog,
    library_inspection: Option<semantic::Client>,
    main_owner: Option<u64>,
    main_epoch: u64,
    local_main: String,
    local_main_editor: editor::StEditor,
    zoom: zoom::Zoom,
    recovery: project_recovery::Recovery,
    semantic: semantic::Client,
    task_semantic: semantic::Client,
    device_semantic: semantic::Client,
    device_semantic_owner: Option<u64>,
    task_semantic_owner: Option<u64>,
    task_auto_check: semantic::AutoCheck,
    task_auto_owner: Option<u64>,
    task_navigation: task_view::Navigation,
    rename: Option<rename_view::Preview>,
    help: help_view::HelpWindow,
    assistant: assistant::Assistant,
    symbol_search: symbol_search::Search,
    project_search: project_search::Search,
    cross_reference: cross_reference_view::View,
    static_analysis: static_analysis::View,
    test_manager: test_manager::View,
    profiler: profiler::View,
    semantic_info: Option<semantic::Info>,
    generated_diagnostic: Option<st_messages::GeneratedView>,
    auto_check: semantic::AutoCheck,
    live_analysis_key: String,
    semantic_entry: Option<usize>,
    semantic_check_on_open: bool,
    pending_exit: bool,
    exit_approved: bool,
    pending_new: bool,
    project_path: Option<std::path::PathBuf>,
    saved_project: String,
    /// The project's file as Studio last read or wrote it.
    watched: outside_change::Watched,
    project_dirty: bool,
    dirty_checked: Option<std::time::Instant>,
    viewport_title: String,
    pending_open: Option<std::path::PathBuf>,
    project_message: String,
    /// The status bar's copy of `project_message`, with the earlier ones.
    messages: status_messages::Messages,
    source: String,
    editor: editor::StEditor,
    dialect: Dialect,
    runtimes: RuntimeCatalog,
    devices: devices::DevicePanel,
    tabs: Vec<Tab>,
    active: Tab,
    show_messages: bool,
    show_properties: bool,
    inspector_tab: usize,
    symbols: symbols_panel::Symbols,
    show_help: bool,
    /// The project tree pane is shown.
    show_tree: bool,
    /// The Watch pane is shown, and Watch is in a window of its own (another screen).
    show_watch: bool,
    watch_window: bool,
    /// The dockable layout and the user's saved layouts.
    layouts: dock_layout::Layouts,
    /// The panel switches last seen by the dock, to bring a requested pane to the front.
    dock_seen: (bool, usize, bool, usize),
    dock_focus_watch: bool,
    /// The document shown in the Documents pane; others may have panes of their own, and the
    /// focused one is `active`.
    main_active: Option<Tab>,
    dock_active_seen: Tab,
    dock_focus_seen: Option<egui_dock::NodePath>,
    /// Documents opened beside the others, with their names when opened: a document whose
    /// tab now names something else (objects removed or reordered) goes back.
    beside: Vec<(Tab, String)>,
    beside_request: Option<(Tab, bool)>,
    task_picker_open: bool,
    task_picker_bind: bool,
    task_picker_edit: Option<usize>,
    task_picker_owner: Option<u64>,
    task_program_filter: String,
    message_tab: usize,
    tree_tab: usize,
    capture: preview::Capture,
    #[cfg(debug_assertions)]
    preview_watch_full: bool,
    runtime: runtime::RuntimePanel,
    picker: add_device::DevicePicker,
    instances: Vec<add_device::ProjectDevice>,
    active_device: Option<u64>,
    next_device_id: u64,
    objects: Vec<objects::Object>,
    object_picker: objects::Picker,
    object_dialog: Option<object_actions::Dialog>,
    plcopen_import: Option<plcopen_import::Pending>,
    codesys_import: Option<codesys_import::State>,
    electrical_import: electrical_import::Dialog,
    diagram_dialog: diagram_export::Dialog,
    electrical_watch: electrical_files::Watch,
    extensions: extension_store::Store,
    preferences: preferences::Window,
}

impl Studio {
    fn new() -> Self {
        i18n::load();
        let mut studio = Self {
            start: start_screen::StartScreen::default(),
            simulate_when_ready: false,
            splash: splash::State::default(),
            pending_template: None,
            project_info: None,
            project_tools: Default::default(),
            engineering: Default::default(),
            settings_pages: Default::default(),
            visu_designers: Default::default(),
            visu_dialogs: Default::default(),
            trace_dialogs: Default::default(),
            template_dialog: None,
            template_import: None,
            ribbon: ribbon::Ribbon::default(),
            symbol_view: Default::default(),
            symbol_remove: None,
            recipe_view: Default::default(),
            alarm_view: Default::default(),
            data_view: Default::default(),
            extension_tools: Default::default(),
            project_package: Default::default(),
            report_pdf: report_pdf::Exporter::default(),
            project_git: project_git::Panel::default(),
            tool_message: None,
            git_update: git_update::Gate::default(),
            io_mapping_search: String::new(),
            io_module_selection: Default::default(),
            modbus_inspector: modbus_view::Inspector::default(),
            knx_view: knx_setup::View::default(),
            device_view: device_view::View::default(),
            channel_reads: Default::default(),
            io_address_history: Default::default(),
            wago_scanners: Default::default(),
            project_fbs: user_fb::Catalog::default(),
            library_inspection: None,
            main_owner: None,
            main_epoch: 0,
            local_main: String::new(),
            local_main_editor: editor::StEditor::default(),
            zoom: zoom::Zoom::default(),
            recovery: project_recovery::Recovery::default(),
            semantic: semantic::Client::default(),
            task_semantic: semantic::Client::default(),
            device_semantic: semantic::Client::default(),
            device_semantic_owner: None,
            task_semantic_owner: None,
            task_auto_check: semantic::AutoCheck::default(),
            task_auto_owner: None,
            task_navigation: task_view::Navigation::default(),
            rename: None,
            help: help_view::HelpWindow::default(),
            assistant: assistant::Assistant::default(),
            symbol_search: symbol_search::Search::default(),
            project_search: project_search::Search::default(),
            cross_reference: cross_reference_view::View::default(),
            static_analysis: static_analysis::View::default(),
            test_manager: test_manager::View::default(),
            profiler: profiler::View::default(),
            semantic_info: None,
            generated_diagnostic: None,
            auto_check: semantic::AutoCheck::live(),
            live_analysis_key: String::new(),
            semantic_entry: None,
            semantic_check_on_open: false,
            pending_exit: false,
            exit_approved: false,
            pending_new: false,
            project_path: None,
            saved_project: String::new(),
            watched: Default::default(),
            project_dirty: false,
            dirty_checked: None,
            viewport_title: String::new(),
            pending_open: None,
            project_message: String::new(),
            messages: Default::default(),
            source: include_str!("../../../examples/blink/src/Main.st").into(),
            editor: editor::StEditor::default(),
            dialect: Dialect::Portable,
            runtimes: crate::packages::discover(),
            devices: devices::DevicePanel::default(),
            tabs: vec![Tab::Main, Tab::Libraries, Tab::Tasks],
            active: Tab::Main,
            show_messages: true,
            show_properties: true,
            inspector_tab: 0,
            symbols: symbols_panel::Symbols::default(),
            show_help: false,
            show_tree: true,
            show_watch: true,
            watch_window: false,
            layouts: Default::default(),
            dock_seen: (true, 0, true, 0),
            dock_focus_watch: false,
            main_active: None,
            dock_active_seen: Tab::Main,
            dock_focus_seen: None,
            beside: Vec::new(),
            beside_request: None,
            task_picker_open: false,
            task_picker_bind: false,
            task_picker_edit: None,
            task_picker_owner: None,
            task_program_filter: String::new(),
            message_tab: 0,
            tree_tab: 0,
            capture: preview::Capture::from_args(),
            #[cfg(debug_assertions)]
            preview_watch_full: false,
            runtime: runtime::RuntimePanel::default(),
            picker: add_device::DevicePicker::default(),
            instances: Vec::new(),
            active_device: None,
            next_device_id: 1,
            objects: Vec::new(),
            object_picker: objects::Picker::default(),
            object_dialog: None,
            plcopen_import: None,
            codesys_import: None,
            electrical_import: Default::default(),
            diagram_dialog: Default::default(),
            electrical_watch: Default::default(),
            extensions: extension_store::Store::default(),
            preferences: preferences::Window::default(),
        };
        let args: Vec<_> = std::env::args().collect();
        if let Some(id) = args
            .windows(2)
            .find(|a| a[0] == "--open-runtime")
            .map(|a| &a[1])
        {
            if let Some(package) = studio
                .runtimes
                .packages
                .iter()
                .find(|p| &p.id == id)
                .cloned()
            {
                studio.runtime.select(package);
                studio.open(Tab::Connection);
            }
        }
        if args.iter().any(|a| a == "--check-st") {
            studio.semantic_check_on_open = true;
            studio.message_tab = 3;
            studio.show_messages = true;
            studio.active = Tab::Main;
        }
        if args.iter().any(|a| a == "--show-watch") {
            studio.message_tab = 2;
            studio.show_messages = true;
            studio.active = Tab::Main;
        }
        if args.iter().any(|a| a == "--show-extensions") {
            studio.open(Tab::Runtimes);
        }
        #[cfg(debug_assertions)]
        if args.iter().any(|a|a=="--preview-capture") && args.iter().any(|a|a=="--preview-integration-project") {
            if let Some(entry)=studio.runtimes.models().into_iter().find(|m|!m.package.programmable()) {
                let _=studio.add_instance(add_device::DeviceSelection{name:"Integration_Lab".into(),entry});
            }
        }
        if args.iter().any(|a| a == "--show-add-device") {
            {
                let models = studio.runtimes.models();
                studio.picker.begin(&models, &[]);
            }
        }
        // Screenshot QA: the assistant panel (`--show-assistant`), or its Ollama settings
        // (`--show-assistant-ollama`, which lists the local models and never reads the keyring).
        if args.iter().any(|arg| arg == "--show-assistant") {
            studio.assistant.open = true;
        }
        if args.iter().any(|arg| arg == "--show-assistant-ollama") {
            studio.assistant.show_ollama_settings();
        }
        // Screenshot QA: the help window on a word (`--show-help TON`), or its contents (`-`).
        studio.load_extension_help();
        if let Some(word) = args.windows(2).find(|pair| pair[0] == "--show-help").map(|pair| &pair[1]) {
            if word == "-" {
                studio.help.show_contents();
            } else if !studio.help.open_word(word) {
                studio.help.open_page(word);
            }
        }
        if let Some(path) = args
            .windows(2)
            .find(|pair| pair[0] == "--project")
            .map(|pair| pair[1].clone())
        {
            studio.load_project(std::path::Path::new(&path));
            // An object of the project by name (screenshots).
            if let Some(name) = args.windows(2).find(|pair| pair[0] == "--open-object").map(|pair| pair[1].clone()) {
                if let Some(index) = studio.objects.iter().position(|object| object.name == name) {
                    studio.select_device(studio.objects[index].owner);
                    studio.open(Tab::Object(index));
                }
            }
            if args.iter().any(|arg| arg == "--show-project-comparison") {
                studio.open(Tab::ProjectInfo);
                studio
                    .project_git
                    .open_comparison(studio.project_path.as_deref());
            } else if args.iter().any(|arg| arg == "--show-project-git") {
                studio.project_git.open(studio.project_path.as_deref());
            }
            if args.iter().any(|arg| arg == "--show-project-info") {
                studio.open(Tab::ProjectInfo);
            }
            // Screenshot QA: the first ST object beside Main.
            if args.iter().any(|arg| arg == "--show-split") {
                if let Some(index) = studio.objects.iter().position(|o| o.language == objects::Language::St) {
                    studio.open(Tab::Main);
                    studio.open(Tab::Object(index));
                    studio.beside_request = Some((Tab::Object(index), false));
                }
            }
            // Screenshot QA: the first visualization, in the editor, in preview with sample
            // data, or in preview with live data.
            let visu_mode = ["--show-visu", "--show-visu-preview", "--show-visu-live"]
                .iter()
                .position(|flag| args.iter().any(|arg| arg == flag));
            if let Some(mode) = visu_mode {
                if let Some(visu) = studio.visualization_list().first() {
                    let mut designer = visu_designer::Designer::default();
                    if mode > 0 {
                        designer.start_preview(&visu.design, mode == 2);
                    }
                    studio.visu_designers.insert(visu.id.clone(), designer);
                    studio.open(Tab::Visu(0));
                }
            }
            // Screenshot QA: the device view or KNX page of the first device.
            for (flag, tab) in [("--show-device-view", Tab::DeviceView), ("--show-knx", Tab::Knx)] {
                if args.iter().any(|arg| arg == flag) {
                    if let Some(id) = studio.instances.first().map(|device| device.id) {
                        studio.select_device(Some(id));
                        studio.open(tab);
                        // The device view's network instead of a station (screenshots).
                        if args.iter().any(|arg| arg == "--show-device-network") {
                            studio.device_view.network.insert(id, true);
                        }
                    }
                }
            }
        }
        if let Some(name) = args
            .windows(2)
            .find(|pair| pair[0] == "--show-pou")
            .map(|pair| &pair[1])
        {
            if let Some(index) = studio
                .objects
                .iter()
                .position(|object| object.owner == studio.active_device && &object.name == name)
            {
                studio.open(Tab::Object(index));
            }
        }
        if let Some(cursor) = args
            .windows(2)
            .find(|pair| pair[0] == "--preview-st-caret")
            .and_then(|pair| pair[1].parse::<usize>().ok())
        {
            if studio.active == Tab::Main {
                studio.editor.reveal(cursor..cursor);
            }
        }
        if args.iter().any(|a| a == "--show-fbd-declarations") {
            if let Tab::Object(index) = studio.active {
                if studio.objects[index].language == objects::Language::Fbd {
                    studio.objects[index].open_declarations();
                }
            }
        }
        if let Some(query) = args
            .windows(2)
            .find(|pair| pair[0] == "--search-project")
            .map(|pair| &pair[1])
        {
            studio.search_project_text(query);
        }
        #[cfg(debug_assertions)]
        if args.iter().any(|arg| {
            arg == "--show-watch-preview"
                || arg == "--show-watch-popout-preview"
                || arg == "--show-watch-full-preview"
        }) {
            let popout = args.iter().any(|arg| arg == "--show-watch-popout-preview");
            studio.current_runtime_mut().watch_preview(popout);
            studio.preview_watch_full = args.iter().any(|arg| arg == "--show-watch-full-preview");
            studio.message_tab = 2;
            studio.show_messages = true;
        }
        if args.iter().any(|a| a == "--show-libraries") {
            studio.open(Tab::Libraries);
        }
        if args.iter().any(|a| a == "--show-device-library") {
            studio.open(Tab::Devices);
        }
        if args.iter().any(|a| a == "--show-io") {
            studio.open(Tab::Io);
        }
        if args.iter().any(|arg| {
            arg == "--show-io-setup" || arg == "--show-io-values" || arg == "--show-io-compact"
        }) {
            let view = if args.iter().any(|arg| arg == "--show-io-setup") {
                2
            } else if args.iter().any(|arg| arg == "--show-io-values") {
                1
            } else {
                0
            };
            for device in &studio.instances {
                for coupler in &device.remote_io {
                    studio
                        .wago_scanners
                        .entry((device.id, coupler.id))
                        .or_default()
                        .view = view;
                    if args.iter().any(|arg| arg == "--show-io-compact") {
                        studio
                            .wago_scanners
                            .entry((device.id, coupler.id))
                            .or_default()
                            .rack
                            .hidden = true;
                    }
                }
            }
            studio.open(Tab::Io);
        }

        if args
            .iter()
            .any(|a| a == "--show-ladder" || a == "--show-ladder-comparison")
        {
            studio.inspector_tab = 1;
            let _ = studio.add_object(objects::Request {
                owner: None,
                name: "LadderDemo".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Ld,
                return_type: "BOOL".into(),
            });
            if let Some(object) = studio
                .objects
                .last_mut()
                .filter(|object| object.language == objects::Language::Ld)
            {
                object.declarations =
                    "VAR\n    Enable, Stop, Lamp, Alarm, CounterReset, CountDown, CounterLoad : BOOL;\n    CountValue : INT;\n    AlarmElapsed : TIME;\nEND_VAR\n".into();
                object.ladder.rungs[0].name = "Start / hold circuit".into();
                object.ladder.rungs[0].comment="Rising edges count towards the preset. The parallel branch holds the output until Stop.".into();
                object.ladder.rungs[0].branches[0].push(ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                    variable: "Stop".into(),
                    normally_closed: true,
                    edge: Default::default(),
                });
                object.ladder.rungs[0].branches.push(
                    vec![
                        ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                            variable: "Lamp".into(),
                            normally_closed: false,
                            edge: Default::default(),
                        },
                        ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                            variable: "Stop".into(),
                            normally_closed: true,
                            edge: Default::default(),
                        },
                    ]
                    .into(),
                );
                object.ladder.rungs.push(ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(), block: None, more_blocks: Vec::new(),
                    name: "Disabled indication".into(),
                    comment: String::new(),
                    enabled: true,
                    output: "Alarm".into(),
                    coil: ladder::Coil::Normal,
                    comparison: None,
                    timer: None,
                    counter: None,
                    branches: vec![vec![ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                        variable: "Enable".into(),
                        normally_closed: true,
                        edge: Default::default(),
                    }]
                    .into()],
                });
            }
            if let Some(object) = studio
                .objects
                .last_mut()
                .filter(|object| object.language == objects::Language::Ld)
            {
                object.ladder.rungs[0].name = "Start pulses / counter".into();
                object.ladder.rungs[0].comment="The rung drives CU; CounterReset clears the count. QU drives Lamp at the preset.".into();
                object.ladder.rungs[0].counter = Some(ladder::Counter {
                    down: "CountDown".into(),
                    load: "CounterLoad".into(),
                    lower_output: false,
                    kind: ladder::CounterKind::Ctud,
                    preset: 3,
                    control: "CounterReset".into(),
                    value: "CountValue".into(),
                });
                object.ladder.rungs[0].branches[0][0].edge = ladder::Edge::Rising;
                object.ladder.rungs[1].name = "Falling edge / timed pulse".into();
                object.ladder.rungs[1].comment =
                    "A falling edge starts a one-second pulse. AlarmElapsed receives the timer ET."
                        .into();
                object.ladder.rungs[1].timer = Some(ladder::Timer {
                    elapsed: "AlarmElapsed".into(),
                    kind: ladder::TimerKind::Tp,
                    preset_ms: 1000,
                });
                object.ladder.rungs[1].branches[0][0].normally_closed = false;
                object.ladder.rungs[1].branches[0][0].edge = ladder::Edge::Falling;
                if args.iter().any(|arg| arg == "--show-ladder-comparison") {
                    let example: ladder_file::ProgramFile =
                        toml::from_str(include_str!("../../../examples/ld/int-limits.ld.toml"))
                            .expect("Valid comparison example");
                    object.name = example.name;
                    object.declarations = example.declarations;
                    object.ladder = example.diagram;
                }
            }
        }
        if args.iter().any(|arg| arg == "--show-ladder-issues") {
            if let Some(object) = studio
                .objects
                .last_mut()
                .filter(|object| object.language == objects::Language::Ld)
            {
                let mut rung = ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                    name: "Configure new network".into(),
                    output: String::new(),
                    ..Default::default()
                };
                rung.branches[0][0].variable.clear();
                object.ladder.rungs.push(rung);
                object.ladder_reveal = Some(object.ladder.rungs.len() - 1);
            }
            studio.message_tab = 0;
            studio.show_messages = true;
        }
        if args.iter().any(|a| a == "--show-fbd") {
            let _ = studio.add_object(objects::Request {
                owner: None,
                name: "FbdDemo".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Fbd,
                return_type: "BOOL".into(),
            });
            if let Some(object) = studio.objects.last_mut() {
                object.fbd.document = networks::Document::demo();
                if args.iter().any(|a| a == "--show-multiinputs") {
                    object.fbd.document = networks::Document::default();
                    let graph = &mut object.fbd.document.networks[0].graph;
                    *graph = fbd::Graph::default();
                    graph.blocks[1].kind = fbd::BlockKind::And;
                    graph.blocks[1].name = "AllConditions".into();
                    graph.blocks[1].input_count = 4;
                    for pin in 1..4 {
                        graph.wires.push(fbd::Wire {
                            from_pin: 0,
                            from: 1,
                            to: 2,
                            pin,
                            feedback: false,
                            inverted: false,
                        });
                    }
                }
                if args.iter().any(|a| a == "--show-bindings") {
                    object.fbd.document = networks::Document::default();
                    let graph = &mut object.fbd.document.networks[0].graph;
                    *graph = fbd::Graph::default();
                    graph.blocks[0].binding = "Enable".into();
                    graph.blocks[2].binding = "Lamp".into();
                    object.declarations =
                        "VAR\n    Enable : BOOL := TRUE;\n    Lamp : BOOL;\nEND_VAR\n".into();
                }
                if args.iter().any(|a| a == "--show-symbols") {
                    object.fbd.document = networks::Document::default();
                    let graph = &mut object.fbd.document.networks[0].graph;
                    *graph = fbd::Graph::default();
                    graph.blocks[1].kind = fbd::BlockKind::Ton;
                    object.fbd.document.add_network().unwrap();
                    let graph = &mut object.fbd.document.networks[1].graph;
                    *graph = fbd::Graph::default();
                    graph.blocks[1].kind = fbd::BlockKind::Ctu;
                    graph.wires.push(fbd::Wire {
                        from_pin: 0,
                        from: 1,
                        to: 2,
                        pin: 1,
                        feedback: false,
                        inverted: false,
                    });
                }
                if args.iter().any(|a| a == "--show-feedback") {
                    object.fbd.document = networks::Document::from_toml(include_str!(
                        "../../../examples/fbd/feedback-demo.toml"
                    ))
                    .expect("Valid built-in feedback example");
                }
            }
        }
        if args.iter().any(|arg| arg == "--show-task-calls") {
            let mut logic = objects::Object::new(
                None,
                "CycleLogic".into(),
                objects::Kind::Program,
                objects::Language::St,
                "BOOL",
            );
            logic.source =
                "PROGRAM CycleLogic\nVAR Counter:INT; END_VAR\nCounter:=Counter+1;\nEND_PROGRAM"
                    .into();
            let mut diagram = objects::Object::new(
                None,
                "SignalLogic".into(),
                objects::Kind::Program,
                objects::Language::Fbd,
                "BOOL",
            );
            diagram.fbd.document.networks[0].graph = fbd::Graph::default();
            studio.objects.extend([logic, diagram]);
            studio.runtime.task.set_calls(vec![
                task::Call {
                    program: "CycleLogic".into(),
                    instance: "FirstCycle".into(),
                },
                task::Call {
                    program: "SignalLogic".into(),
                    instance: "Signals".into(),
                },
                task::Call {
                    program: "CycleLogic".into(),
                    instance: "SecondCycle".into(),
                },
            ]);
            studio.open(Tab::Tasks);
        }
        if args.iter().any(|arg| arg == "--show-shared-signals") {
            let (objects, calls) = task_examples::shared_signals(None);
            studio.objects = objects;
            studio.runtime.task.set_calls(calls);
            studio.open(Tab::Tasks);
        }
        if args.iter().any(|arg| arg == "--show-tasks") {
            studio.open(Tab::Tasks);
        }
        if args.iter().any(|arg| arg == "--show-task-diagnostics") {
            studio.message_tab = 4;
            studio.show_messages = true;
            studio.open(if studio.objects.len() > 1 {
                Tab::Object(1)
            } else {
                Tab::Main
            });
        }
        if args.iter().any(|arg| arg == "--show-inline-diagnostics") && studio.objects.len() > 1 {
            studio.objects[1].source = studio.objects[1]
                .source
                .replace("Runs := Runs + 1;", "Runs := 'wrong';");
            studio.open(Tab::Object(1));
            studio.semantic_entry = Some(1);
            studio.semantic_check_on_open = true;
            studio.message_tab = 3;
            studio.show_messages = true;
        }
        if args.iter().any(|arg| arg == "--show-symbol-search") {
            studio.symbol_search.begin();
        }
        studio
    }
    fn editor_capabilities(&self, owner: Option<u64>) -> plc_catalog::EditorCapabilities {
        match owner {
            None => objects::offline_capabilities(),
            Some(id) => self
                .instances
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.entry.model.editor.clone())
                .unwrap_or_default(),
        }
    }
    fn add_object(&mut self, request: objects::Request) -> Result<(), &'static str> {
        let names = self.object_names(request.owner);
        add_device::valid_name(&request.name, &names)?;
        if !objects::permitted(
            &self.editor_capabilities(request.owner),
            request.kind,
            request.language,
        ) {
            return Err(crate::i18n::tr("Objekttypen eller språket støttes ikke av målprofilen"));
        }
        let index = self.objects.len();
        self.objects.push(objects::Object::new(
            request.owner,
            request.name,
            request.kind,
            request.language,
            &request.return_type,
        ));
        self.select_device(request.owner);
        self.open(Tab::Object(index));
        Ok(())
    }
    /// The tasks a new program of `owner` can be called from: name and how often. None when Main
    /// writes its own CONFIGURATION, which the task settings do not change.
    fn tasks_for_new_program(&self, owner: Option<u64>) -> Vec<String> {
        let main = self.main_source(owner);
        let own = st_language::lex(main, self.dialect)
            .iter()
            .any(|token| token.kind == st_language::Kind::Keyword && main[token.bytes.clone()].eq_ignore_ascii_case("CONFIGURATION"));
        let runtime = match owner {
            None => &self.runtime,
            Some(id) => match self.instances.iter().find(|device| device.id == id) {
                Some(device) => &device.runtime,
                None => return Vec::new(),
            },
        };
        if own { Vec::new() } else { runtime.task.tasks().iter().map(|task| format!("{} · {}", task.name, runtime::task_timing_text(task))).collect() }
    }
    fn import_ladder(&mut self, request: ladder_file::ImportRequest) -> Result<String, String> {
        request.program.validate()?;
        let index = self.objects.len();
        let name = request.program.name.clone();
        self.add_object(objects::Request {
            owner: request.owner,
            name: name.clone(),
            kind: objects::Kind::Program,
            language: objects::Language::Ld,
            return_type: String::new(),
        })
        .map_err(str::to_owned)?;
        self.objects[index].declarations = request.program.declarations;
        self.objects[index].ladder = request.program.diagram;
        Ok(name)
    }
    fn object_names(&self, owner: Option<u64>) -> Vec<String> {
        // Methods and properties are named within their function block or interface.
        std::iter::once("Main".into())
            .chain(
                self.objects
                    .iter()
                    .filter(|o| o.owner == owner && !o.kind.is_member())
                    .map(|o| o.name.clone()),
            )
            .collect()
    }
    /// The names of the methods and properties of `parent` (0.999.168).
    fn member_names(&self, owner: Option<u64>, parent: &str) -> Vec<String> {
        self.objects
            .iter()
            .filter(|o| o.owner == owner && o.kind.is_member() && o.parent.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(parent)))
            .map(|o| o.name.clone())
            .collect()
    }
    /// Adds a method or property to `parent` and opens it.
    fn add_member(&mut self, owner: Option<u64>, parent: &str, kind: objects::Kind, name: &str, return_type: &str) -> Result<usize, String> {
        let parent_object = self
            .objects
            .iter()
            .find(|o| o.owner == owner && o.kind.has_members() && o.name.eq_ignore_ascii_case(parent))
            .ok_or("The function block or interface no longer exists.")?;
        if parent_object.library.is_some() || parent_object.language == objects::Language::Fbd || parent_object.language == objects::Language::Ld {
            return Err("Methods and properties belong to editable ST or SFC function blocks and to interfaces.".into());
        }
        // A property in an interface builds for the Procerion runtime (STruC++ 0.8.1, 0.999.177);
        // an OpenPLC build stops with a message (`validate_library_sources`).
        let in_interface = parent_object.kind == objects::Kind::Interface;
        let parent = parent_object.name.clone();
        add_device::valid_name(name, &self.member_names(owner, &parent)).map_err(String::from)?;
        let index = self.objects.len();
        self.objects.push(objects::Object::member(owner, &parent, in_interface, name.into(), kind, return_type));
        self.select_device(owner);
        self.open(Tab::Object(index));
        Ok(index)
    }
    fn tab_label(&self, tab: Tab) -> String {
        match tab {
            Tab::Object(i) => self
                .objects
                .get(i)
                // A method or property with its block: Motor.Run (0.999.168).
                .map(|o| match (&o.parent, o.kind.is_member()) {
                    (Some(parent), true) => format!("{parent}.{}", o.name),
                    _ => o.name.clone(),
                })
                .unwrap_or_else(|| "POU".into()),
            Tab::Visu(i) => self
                .visualization_list()
                .get(i)
                .map_or_else(|| tab.label().into(), |v| v.name.clone()),
            Tab::Recipes(i) => self
                .current_runtime()
                .recipes
                .get(i)
                .map_or_else(|| tab.label().into(), |d| d.name.clone()),
            Tab::Settings(id) => self
                .device_settings(id)
                .map_or_else(|| tab.label().into(), |s| s.settings.name.clone()),
            _ => crate::i18n::tr(tab.label()).into(),
        }
    }
    fn current_runtime(&self) -> &runtime::RuntimePanel {
        self.instances
            .iter()
            .find(|d| Some(d.id) == self.active_device)
            .map(|d| &d.runtime)
            .unwrap_or(&self.runtime)
    }
    fn current_runtime_mut(&mut self) -> &mut runtime::RuntimePanel {
        if let Some(index) = self
            .instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
        {
            return &mut self.instances[index].runtime;
        }
        &mut self.runtime
    }
    fn add_instance(&mut self, selection: add_device::DeviceSelection) -> Result<(), &'static str> {
        let names: Vec<_> = self.instances.iter().map(|d| d.name.clone()).collect();
        add_device::valid_name(&selection.name, &names)?;
        let id = self.next_device_id;
        self.next_device_id += 1;
        self.instances
            .push(add_device::ProjectDevice::new(id, selection));
        let (new, others) = self.instances.split_last().unwrap();
        let first = new.entry.package.programmable() && !others.iter().any(|d| d.entry.package.programmable());
        if first {
            self.give_program_to(id);
        }
        self.select_device(Some(id));
        // The first PLC of a project is there to be programmed (and can be simulated without an
        // address); for the next ones the connection comes first.
        self.open(if first { Tab::Main } else { Tab::Connection });
        Ok(())
    }
    /// Opens the add-device dialog.
    fn begin_add_device(&mut self) {
        let models = self.runtimes.models();
        let names: Vec<_> = self.instances.iter().map(|d| d.name.clone()).collect();
        self.picker.begin(&models, &names);
    }
    /// Adds the Procerion runtime as it stands first in the add-device dialog. False when its
    /// package is not installed.
    fn add_procerion_runtime(&mut self) -> bool {
        let models = self.runtimes.models();
        let names: Vec<_> = self.instances.iter().map(|d| d.name.clone()).collect();
        let Some(entry) = add_device::procerion(&models).cloned() else {
            return false;
        };
        let name = add_device::suggested_name(&entry, &names);
        self.add_instance(add_device::DeviceSelection { name, entry }).is_ok()
    }
    /// What was written before the project had a PLC goes to its first one: Main with its undo
    /// history, the objects and the task. Left behind it would never be built.
    fn give_program_to(&mut self, id: u64) {
        for object in self.objects.iter_mut().filter(|o| o.owner.is_none()) {
            object.owner = Some(id);
        }
        if self.main_source(None).trim().is_empty() {
            return;
        }
        // Main without a device is put back first when another one is shown.
        self.select_device(None);
        let device = self.instances.last_mut().unwrap();
        device.main = std::mem::take(&mut self.source);
        device.main_editor = std::mem::take(&mut self.editor);
        device.runtime.task = self.runtime.task.clone();
    }
    fn open(&mut self, tab: Tab) {
        self.start.visible = false;
        if let Tab::Object(index) = tab {
            if let Some(object) = self.objects.get(index) {
                self.select_device(object.owner);
            }
        }
        if !self.tabs.contains(&tab) {
            self.tabs.push(tab);
        }
        self.active = tab;
    }
    fn close(&mut self, tab: Tab) {
        self.tabs.retain(|t| *t != tab);
        if self.active == tab {
            if let Some(last) = self.tabs.last().copied() {
                self.open(last);
            }
        }
    }
    /// The File menu's commands; the ribbon has the ones used most (`ribbon.rs`).
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        if ui.button(crate::i18n::tr("Start / New from template…")).clicked() {
            self.start.visible = true;
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Import PLCopen XML…")).on_hover_text(crate::i18n::tr("Preview supported ST, BOOL FBD/LD, SFC, datatypes and named global variable lists.")).clicked() {
            self.choose_plcopen_import();
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Import CODESYS project…")).on_hover_text(crate::i18n::tr("Opens a CODESYS V3.5 project (.project) with the CODESYS installed on this PC and previews its ST objects, tasks, libraries and Modbus channels.")).clicked() {
            self.choose_codesys_import();
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Import electrical design…")).on_hover_text(crate::i18n::tr("I/O cards, channels, tag names and function texts from an electrical design tool such as OpenECraft, onto the selected controller. Shows the changes before anything is changed.")).clicked() {
            self.choose_electrical_import();
            procerion_ui::menu::close(ui);
        }
        if ui
            .add_enabled(
                self.active_is_program(),
                egui::Button::new(crate::i18n::tr("Eksporter programkilde …")),
            )
            .clicked()
        {
            self.export_active_source();
            procerion_ui::menu::close(ui);
        }
        if ui.add_enabled(self.active_is_program(), egui::Button::new(crate::i18n::tr("Export PLCopen XML (ST)…")))
            .on_hover_text(crate::i18n::tr("Export active program and its device-scoped source dependencies. FBD/LD are translated to ST. Diagram layout, tasks and hardware configuration are not exported."))
            .clicked() {
            self.export_plcopen_source();
            procerion_ui::menu::close(ui);
        }
        let native_fbd = matches!(self.active, Tab::Object(index) if self.objects.get(index).is_some_and(|o| o.owner == self.active_device && o.language == objects::Language::Fbd && o.kind == objects::Kind::Program));
        if ui.add_enabled(native_fbd, egui::Button::new(crate::i18n::tr("Export PLCopen XML (native FBD)…")))
            .on_hover_text(crate::i18n::tr("Preserve BOOL blocks, connections, placement and execution order. Stateful blocks, feedback, numeric blocks and disabled networks currently require ST export."))
            .clicked() {
            self.export_plcopen_fbd();
            procerion_ui::menu::close(ui);
        }
        let native_ld = matches!(self.active, Tab::Object(index) if self.objects.get(index).is_some_and(|o| o.owner == self.active_device && o.language == objects::Language::Ld && o.kind == objects::Kind::Program));
        if ui.add_enabled(native_ld, egui::Button::new(crate::i18n::tr("Export PLCopen XML (native BOOL LD)…")))
            .on_hover_text(crate::i18n::tr("Preserve series/parallel BOOL contacts and normal, negated, set/reset coils. Timers, counters, comparisons and edges require ST export.")).clicked() {
            self.export_plcopen_ld();procerion_ui::menu::close(ui);
        }
        let native_sfc = matches!(self.active, Tab::Object(index) if self.objects.get(index).is_some_and(|o| o.owner == self.active_device && o.language == objects::Language::Sfc && matches!(o.kind, objects::Kind::Program | objects::Kind::FunctionBlock)));
        if ui.add_enabled(native_sfc, egui::Button::new(crate::i18n::tr("Export PLCopen XML (native SFC)…")))
            .on_hover_text(crate::i18n::tr("Steps, transitions, selection and simultaneous branches, jumps and actions with ST conditions and code. Other tools draw the layout their own way.")).clicked() {
            self.export_plcopen_sfc();
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Preferences…")).clicked() {
            self.preferences.open(preferences::Page::General);
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Avslutt")).clicked() {
            self.pending_exit = true;
            procerion_ui::menu::close(ui);
        }
        if ui
            .add_enabled(
                self.project_path
                    .as_ref()
                    .is_some_and(|p| project_backup::path(p).is_file()),
                egui::Button::new(crate::i18n::tr("Gjenopprett forrige lagring")),
            )
            .clicked()
        {
            self.pending_open =
                self.project_path.as_ref().map(|p| project_backup::path(p));
            procerion_ui::menu::close(ui);
        }
        self.recovery_menu(ui);
        procerion_ui::menu::button(ui, crate::i18n::tr("Åpne nylig prosjekt"), |ui| self.recent_menu(ui));
        if ui
            .add(
                egui::Button::new(crate::i18n::tr("Nytt tomt prosjekt …"))
                    .shortcut_text(ctx.format_shortcut(
                        &egui::KeyboardShortcut::new(
                            egui::Modifiers::COMMAND,
                            egui::Key::N,
                        ),
                    )),
            )
            .clicked()
        {
            self.pending_new = true;
            procerion_ui::menu::close(ui);
        }
        if ui
            .add(
                egui::Button::new(crate::i18n::tr("Åpne prosjekt …"))
                    .shortcut_text(ctx.format_shortcut(
                        &egui::KeyboardShortcut::new(
                            egui::Modifiers::COMMAND,
                            egui::Key::O,
                        ),
                    )),
            )
            .clicked()
        {
            self.choose_project();
            procerion_ui::menu::close(ui);
        }
        if ui
            .add(
                egui::Button::new(crate::i18n::tr("Lagre prosjekt")).shortcut_text(
                    ctx.format_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::S,
                    )),
                ),
            )
            .clicked()
        {
            self.save_project(false);
            procerion_ui::menu::close(ui);
        }
        if ui
            .add(
                egui::Button::new(crate::i18n::tr("Lagre som …")).shortcut_text(
                    ctx.format_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers {
                            shift: true,
                            ..egui::Modifiers::COMMAND
                        },
                        egui::Key::S,
                    )),
                ),
            )
            .clicked()
        {
            self.save_project(true);
            procerion_ui::menu::close(ui);
        }
        if ui
            .button(crate::i18n::tr("Lagre som mal …"))
            .on_hover_text(crate::i18n::tr("Make the project a template on the start page, to start new projects from or send to others"))
            .clicked()
        {
            self.begin_save_as_template();
            procerion_ui::menu::close(ui);
        }
        if ui
            .button(crate::i18n::tr("Import from template…"))
            .on_hover_text(crate::i18n::tr("Bring programs, libraries, data sources, alarms, recipes, traces and HMI pages of a template into this project, onto the selected controller"))
            .clicked()
        {
            self.begin_template_import();
            procerion_ui::menu::close(ui);
        }
        if ui
            .button(crate::i18n::tr("Versions…"))
            .on_hover_text(crate::i18n::tr("Saved versions of the project, compare, synchronize with a server"))
            .clicked()
        {
            self.project_git.open(self.project_path.as_deref());
            procerion_ui::menu::close(ui);
        }
        ui.separator();
        if ui
            .add_enabled(
                !self.project_package.busy(),
                egui::Button::new(crate::i18n::tr("Eksporter prosjektpakke …")),
            )
            .on_hover_text(crate::i18n::tr(
                "Én fil med prosjektet og hele Git-historikken, til å sende til en annen tekniker.",
            ))
            .clicked()
        {
            self.export_project_package();
            procerion_ui::menu::close(ui);
        }
        if ui
            .add_enabled(
                !self.project_package.busy(),
                egui::Button::new(crate::i18n::tr("Åpne prosjektpakke …")),
            )
            .clicked()
        {
            self.open_project_package();
            procerion_ui::menu::close(ui);
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Enhetsbeskrivelser …")).clicked() {
            self.open(Tab::Devices);
            procerion_ui::menu::close(ui);
        }
        ui.separator();
        procerion_ui::menu::button(ui, crate::i18n::tr("All menus"), |ui| self.classic_menus(ui));
    }
    /// The projects opened last, in the File menu and the ribbon.
    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let recent = recent::load();
        if recent.is_empty() {
            ui.label(crate::i18n::tr("Ingen nylige prosjekter"));
        }
        for path in recent {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if ui
                .add_enabled(path.is_file(), egui::Button::new(name.as_ref()))
                .on_hover_text(path.display().to_string())
                .clicked()
            {
                self.pending_open = Some(path);
                procerion_ui::menu::close(ui);
            }
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Tøm historikk")).clicked() {
            if let Err(error) = recent::clear() {
                self.project_message = error;
            }
            procerion_ui::menu::close(ui);
        }
    }
    /// The menus Studio had before the ribbon, under File → All menus.
    fn classic_menus(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        procerion_ui::menu::button(ui, crate::i18n::tr("Rediger"), |ui| {
            if ui.button(crate::i18n::tr("Search in Project…")).on_hover_text("Ctrl+Shift+F").clicked() {self.begin_project_search();procerion_ui::menu::close(ui);}
            if ui.button(crate::i18n::tr("Kryssreferanse …")).clicked() {self.cross_reference.open = true;procerion_ui::menu::close(ui);}
            let can_navigate = self.can_navigate_project_search();
            if ui.add_enabled(can_navigate, egui::Button::new(crate::i18n::tr("Next Project Match")).shortcut_text("Alt+F3")).clicked() {self.navigate_project_search(false);procerion_ui::menu::close(ui);}
            if ui.add_enabled(can_navigate, egui::Button::new(crate::i18n::tr("Previous Project Match")).shortcut_text("Alt+Shift+F3")).clicked() {self.navigate_project_search(true);procerion_ui::menu::close(ui);}
            ui.label(crate::i18n::tr("Angre / gjør om: Ctrl+Z / Ctrl+Shift+Z"));
            ui.label(crate::i18n::tr(
                "Klipp ut / kopier / lim inn: Ctrl+X / C / V",
            ));
            crate::theme::note(ui, crate::i18n::tr("Bruk ⌘ i stedet for Ctrl på macOS."));
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Vis"), |ui| {
            if ui
                .button(crate::i18n::tr("Gå til analysert symbol"))
                .on_hover_text("Ctrl+T")
                .clicked()
            {
                self.symbol_search.begin();
                procerion_ui::menu::close(ui);
            }
            ui.checkbox(&mut self.show_tree, crate::i18n::tr("Project tree"));
            ui.checkbox(&mut self.show_messages, crate::i18n::tr("Meldingspanel"));
            ui.checkbox(&mut self.show_watch, crate::i18n::tr("Watch"));
            ui.checkbox(&mut self.show_properties, crate::i18n::tr("Egenskaper"));
            ui.checkbox(&mut self.show_help, crate::i18n::tr("Editorhjelp"));
            ui.checkbox(&mut self.assistant.open, crate::i18n::tr("Assistent"));
            ui.separator();
            procerion_ui::menu::button(ui, crate::i18n::tr("Layout"), |ui| self.layout_menu(ui));
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Prosjekt"), |ui| {
            if ui.button(crate::i18n::tr("Legg til enhet …")).clicked() {
                self.begin_add_device();
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            let caps = self.editor_capabilities(self.active_device);
            if let Some(choice) = objects::menu(ui, &caps) {
                self.add_from_menu(self.active_device, choice);
            }
            for tab in [Tab::ProjectInfo, Tab::Main, Tab::Libraries, Tab::Tasks, Tab::Io] {
                if ui.button(tab.label()).clicked() {
                    self.open(tab);
                    procerion_ui::menu::close(ui);
                }
            }
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Bygg"), |ui| {
            if ui.button(crate::i18n::tr("Statisk analyse …")).on_hover_text(crate::i18n::tr("Regler over hele prosjektet: tasks, utganger, deling, løkker, CASE, ubrukte variabler og POU-er.")).clicked() {self.begin_static_analysis();procerion_ui::menu::close(ui);}
            ui.separator();
            let analysis = self.device_analysis_source();
            if ui.add_enabled(!self.device_semantic.busy && analysis.is_ok(),
                egui::Button::new(crate::i18n::tr("Analyser symboler på valgt enhet")))
                .on_hover_text(crate::i18n::tr("Frakoblet analyse av enhetens programmer og avhengigheter. Åpner symboler og diagnostikk."))
                .on_disabled_hover_text(analysis.as_ref().err().map(String::as_str).unwrap_or(crate::i18n::tr("Analyse pågår …")))
                .clicked() {
                self.request_device_analysis(ctx);
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            if ui
                .add_enabled(
                    self.current_runtime().can_build() && self.task_or_active_program(),
                    egui::Button::new(crate::i18n::tr("Bygg aktivt program · F7")),
                )
                .clicked()
            {
                self.build_active_program();
                self.message_tab = 1;
                self.show_messages = true;
                procerion_ui::menu::close(ui);
            }
            if ui
                .add_enabled(
                    self.current_runtime().can_build() && self.task_or_active_program(),
                    egui::Button::new(crate::i18n::tr("Bygg og last opp til PLS-en · Ctrl+F7")),
                )
                .on_hover_text(crate::i18n::tr("Bygger programmet og laster det opp til den tilkoblede PLS-en, som kjører det."))
                .clicked()
            {
                self.build_and_deploy_active_program();
                procerion_ui::menu::close(ui);
            }
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Online"), |ui| {
            if ui.button(crate::i18n::tr("Utvidelser …")).clicked() {
                self.open(Tab::Runtimes);
                procerion_ui::menu::close(ui);
            }
            if ui.button(crate::i18n::tr("Runtime-tilkobling …")).clicked() {
                self.open(Tab::Connection);
                procerion_ui::menu::close(ui);
            }
            let refusal = self.plc_compare_refusal();
            if ui
                .add_enabled(refusal.is_none(), egui::Button::new(crate::i18n::tr("Sammenlign med PLS-en")))
                .on_hover_text(crate::i18n::tr("Viser forskjellene mellom prosjektet programmet på PLS-en ble bygget fra og prosjektet i Studio nå."))
                .on_disabled_hover_text(refusal.unwrap_or_default())
                .clicked()
            {
                self.compare_with_plc();
                procerion_ui::menu::close(ui);
            }
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Debug"), |ui| {
            if ui.button(crate::i18n::tr("Testbehandler …")).on_hover_text(crate::i18n::tr("Tester av egne funksjonsblokker og funksjoner med en tidstabell, kjørt med nøyaktig syklustid.")).clicked() {self.test_manager.open = true;procerion_ui::menu::close(ui);}
            if ui.button(crate::i18n::tr("Profilering …")).on_hover_text(crate::i18n::tr("Hvor lang tid hver POU bruker per kjøring, målt i programmet på PLS-en.")).clicked() {self.profiler.open = true;procerion_ui::menu::close(ui);}
            if ui.button(crate::i18n::tr("Feilsøker …")).on_hover_text(crate::i18n::tr("Stoppunkter, steg og kallstakk i programmet på PLS-en.")).clicked() {self.current_runtime_mut().debug.open = true;procerion_ui::menu::close(ui);}
            if ui.button(crate::i18n::tr("Skop")).on_hover_text(crate::i18n::tr("Every cycle recorded by the runtime on its own clock, with cursors and zoom.")).clicked() {
                self.open(Tab::Scope);
                procerion_ui::menu::close(ui);
            }
            ui.add_enabled(
                false,
                egui::Button::new(crate::i18n::tr("Start debugging")),
            )
            .on_hover_text(crate::i18n::tr("Debug-adapter er ikke tilkoblet"));
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Verktøy"), |ui| {
            for tab in [Tab::Devices, Tab::Runtimes] {
                if ui.button(tab.label()).clicked() {
                    self.open(tab);
                    procerion_ui::menu::close(ui);
                }
            }
            // Tools the active device's extension offers.
            if let Some(device) = self.instances.iter().find(|d| Some(d.id) == self.active_device) {
                if device.entry.package.tools_for(&device.entry.model.id).next().is_some() {
                    ui.separator();
                    if let Some(outcome) = device_tools::buttons(ui, device, self.project_path.as_deref()) {
                        self.tool_message = Some(outcome);
                        procerion_ui::menu::close(ui);
                    }
                }
            }
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Vindu"), |ui| {
            let can_split = self.tabs.contains(&self.active)
                && !self.beside.iter().any(|(t, _)| *t == self.active)
                && self.tabs.len() > 1;
            if ui
                .add_enabled(can_split, egui::Button::new(crate::i18n::tr("Open beside")))
                .on_hover_text(crate::i18n::tr("The active document in a pane of its own to the right, so two documents can be seen at once."))
                .clicked()
            {
                self.beside_request = Some((self.active, false));
                procerion_ui::menu::close(ui);
            }
            if ui.add_enabled(can_split, egui::Button::new(crate::i18n::tr("Open below"))).clicked() {
                self.beside_request = Some((self.active, true));
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            for tab in self.tabs.clone() {
                if ui
                    .selectable_label(self.active == tab, tab.label())
                    .clicked()
                {
                    self.active = tab;
                    procerion_ui::menu::close(ui);
                }
            }
        });
        procerion_ui::menu::button(ui, crate::i18n::tr("Hjelp"), |ui| {
            if ui.button(crate::i18n::tr("Kom i gang")).clicked() {
                self.help.open_page("GETTING_STARTED");
                procerion_ui::menu::close(ui);
            }
            if ui.button(crate::i18n::tr("Hjelp for strukturert tekst (F1)")).clicked() {
                self.help.show_contents();
                procerion_ui::menu::close(ui);
            }
            ui.checkbox(&mut self.show_help, crate::i18n::tr("Vis editorhjelp"));
            ui.separator();
            if ui.button(crate::i18n::tr("Spør assistenten …")).clicked() {
                self.assistant.open = true;
                procerion_ui::menu::close(ui);
            }
        });
    }
    fn tree(&mut self, ui: &mut egui::Ui) {
        let mut add_device = false;
        let mut activate = None;
        let mut remove = None;
        theme::tab_strip(ui, |ui| {
            for (index, label) in ["Enheter", "POU-er"].into_iter().enumerate() {
                if theme::panel_tab(ui, self.tree_tab == index, crate::i18n::tr(label)).clicked() {
                    self.tree_tab = index;
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("project-scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let project_name = self.project_name();
                let root = tree_view::branch(ui, "project-root", true, true, Row::new(Icon::Project, &project_name), |ui| {
                    self.tree_item(ui, Tab::ProjectInfo, crate::i18n::tr("Project information"));
                    self.visualization_tree(ui);
                    self.project_tool_rows(ui);
                    if self.instances.is_empty() || self.tree_tab == 1 {
                        self.application_tree(ui, None);
                    }
                    if self.tree_tab == 0 {
                        for index in 0..self.instances.len() {
                            let id = self.instances[index].id;
                            let name = self.instances[index].name.clone();
                            let model = self.instances[index].entry.model.name_in(crate::i18n::code()).to_owned();
                            let busy = self.instances[index].runtime.busy();
                            let (state_color, state_text) = self.instances[index].runtime.connection_mark();
                            let row = Row::new(Icon::Device, &name)
                                .strong(self.active_device == Some(id))
                                .dot(Some(state_color));
                            let header = tree_view::branch(ui, ("device", id), true, false, row, |ui| {
                                    if !self.instances[index].entry.package.programmable() {
                                        // An integration device: its address and the extension's tools.
                                        if icon_tree_row(ui, Icon::Link, crate::i18n::tr("Connection and tools"), self.active == Tab::Connection && self.active_device == Some(id)).clicked() {
                                            activate=Some(id);
                                        }
                                        crate::theme::note(ui, crate::i18n::tr("Engineering integration · program deployment unavailable"));
                                        return;
                                    }
                                    let logic = Row::new(Icon::Class, crate::i18n::tr("PLC Logic"));
                                    tree_view::branch(ui, ("logic", id), true, true, logic, |ui| {
                                        self.application_tree(ui, Some(id));
                                    });
                                    let procerion = self.instances[index].entry.package.id == "org.procerion.runtime";
                                    {
                                        // Device view: the controller and its couplers as stations.
                                        if icon_tree_row(
                                            ui,
                                            Icon::Io,
                                            crate::i18n::tr("Enhetsvisning"),
                                            self.active == Tab::DeviceView
                                                && self.active_device == Some(id)
                                                && self.device_view.network.get(&id) == Some(&true),
                                        )
                                            .on_hover_text(crate::i18n::tr("Rack og adresseoversikt for PLS-en og koblerne"))
                                            .clicked()
                                        {
                                            self.select_device(Some(id));
                                            self.device_view.network.insert(id, true);
                                            self.open(Tab::DeviceView);
                                        }
                                        let mut stations = vec![(
                                            device_view::Station::Local,
                                            self.instances[index].local_io.as_ref().map_or_else(
                                                || crate::i18n::tr("PLS").to_owned(),
                                                |rack| format!("{} · {}", crate::i18n::tr("PLS"), rack.head),
                                            ),
                                        )];
                                        for coupler in &self.instances[index].remote_io {
                                            stations.push((
                                                device_view::Station::Coupler(coupler.id),
                                                format!("{} · {}", coupler.name, coupler.product()),
                                            ));
                                        }
                                        tree_view::indented(ui, |ui| {
                                            for (station, label) in stations {
                                                let current = self.active == Tab::DeviceView
                                                    && self.active_device == Some(id)
                                                    && self.device_view.network.get(&id) != Some(&true)
                                                    && self.device_view.station.get(&id) == Some(&station);
                                                let icon = if station == device_view::Station::Local { Icon::Device } else { Icon::Io };
                                                let response = icon_tree_row(ui, icon, &label, current);
                                                if response.clicked() {
                                                    self.select_device(Some(id));
                                                    self.device_view.station.insert(id, station);
                                                    self.device_view.network.insert(id, false);
                                                    self.open(Tab::DeviceView);
                                                }
                                                if let device_view::Station::Coupler(coupler) = station {
                                                    procerion_ui::menu::context(&response, |ui| {
                                                        if ui.button(crate::i18n::tr("Fjern enheten …")).clicked() {
                                                            self.request_coupler_removal(id, coupler);
                                                            procerion_ui::menu::close(ui);
                                                        }
                                                    });
                                                }
                                            }
                                        });
                                        self.design_tree_row(ui, index);
                                        if procerion && icon_tree_row(ui, Icon::Link, "KNX", self.active == Tab::Knx && self.active_device == Some(id)).clicked() {
                                            self.select_device(Some(id));
                                            self.open(Tab::Knx);
                                        }
                                        if procerion {
                                            self.symbol_tree_row(ui, index);
                                            self.trace_tree(ui, index);
                                            self.black_box_tree_row(ui, index);
                                            self.recipe_tree(ui, index);
                                            self.alarm_tree_row(ui, index);
                                            self.data_tree_row(ui, index);
                                            self.extension_tree_rows(ui, index);
                                        }
                                    }
                                    // The OpenPLC remote-I/O mapping (Modbus slave devices) stays
                                    // reachable: it is what an OpenPLC device actually runs.
                                    let legacy_row = |studio: &mut Self, ui: &mut egui::Ui| {
                                        let (label, hover) = if procerion {
                                            ("I/O-konfigurasjon (koblere)", "Kanalmapping for koblerne. Runtimen leser og skriver dem selv over Modbus TCP.")
                                        } else {
                                            ("I/O-konfigurasjon (OpenPLC)", "Mapping gjennom OpenPLCs Modbus-slaver, kanalbekreftelse og lesing")
                                        };
                                        if icon_tree_row(ui, Icon::Io, crate::i18n::tr(label), studio.active == Tab::Io && studio.active_device == Some(id))
                                        .on_hover_text(crate::i18n::tr(hover))
                                        .clicked()
                                        {
                                            studio.select_device(Some(id));
                                            studio.open(Tab::Io);
                                        }
                                    };
                                    if !procerion {
                                        legacy_row(self, ui);
                                    }
                                    let advanced = Row::new(Icon::Io, crate::i18n::tr(if procerion {
                                        "Avansert (koblerliste og kanaler)"
                                    } else {
                                        "Avansert (OpenPLC-I/O)"
                                    }));
                                    tree_view::branch(ui, ("legacy-io", id), false, true, advanced, |ui| {
                                            self.remote_io_tree(ui, id, index);
                                            if procerion {
                                                legacy_row(self, ui);
                                            }
                                        });
                                    if icon_tree_row(
                                        ui,
                                        Icon::Link,
                                        crate::i18n::tr("Tilkobling"),
                                        self.active == Tab::Connection && self.active_device == Some(id),
                                    )
                                    .clicked()
                                    {
                                        activate = Some(id);
                                    }
                                });
                            let header = header.on_hover_text(format!("{model}\n{}", crate::i18n::tr(state_text)));
                            if header.clicked() {
                                activate = Some(id);
                            }
                            procerion_ui::menu::context(&header, |ui| {
                                if ui
                                    .add_enabled(
                                        !busy && self.instances[index].entry.package.programmable(),
                                        egui::Button::new(crate::i18n::tr(
                                            if self.instances[index].runtime.snapshot.is_some() {
                                                "Koble fra"
                                            } else {
                                                "Koble til"
                                            },
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.select_device(Some(id));
                                    self.instances[index].runtime.quick_connect();
                                    activate = Some(id);
                                    procerion_ui::menu::close(ui);
                                }
                                if ui.button(crate::i18n::tr("Åpne tilkobling")).clicked() {
                                    activate = Some(id);
                                    procerion_ui::menu::close(ui);
                                }
                                add_device_menu(ui, &mut add_device);
                                ui.separator();
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Button::new(crate::i18n::tr("Fjern enhet")),
                                    )
                                    .on_hover_text(crate::i18n::tr(
                                        "Fjerner enheten og programobjektene dens. Stopper ikke runtime.",
                                    ))
                                    .clicked()
                                {
                                    remove = Some(id);
                                    procerion_ui::menu::close(ui);
                                }
                            });
                        }
                        ui.add_space(8.0);
                        if icon_tree_row(ui, Icon::Plus, crate::i18n::tr("Legg til enhet …"), false)
                            .clicked()
                        {
                            add_device = true;
                        }
                        self.tree_item(ui, Tab::Devices, crate::i18n::tr("Enhetsbeskrivelser"));
                        self.tree_item(ui, Tab::Runtimes, crate::i18n::tr("Utvidelser"));
                    }
                });
                procerion_ui::menu::context(&root, |ui| add_device_menu(ui, &mut add_device));
            });
        if add_device {
            self.begin_add_device();
        }
        if let Some(id) = activate {
            self.select_device(Some(id));
            self.open(Tab::Connection);
        }
        if let Some(id) = remove {
            self.remove_device(id);
        }
        let blank = ui.available_rect_before_wrap();
        if blank.is_positive() {
            let empty = ui.interact(
                blank,
                ui.scope_id().with("empty-tree-context"),
                egui::Sense::click(),
            );
            procerion_ui::menu::context(&empty, |ui| add_device_menu(ui, &mut add_device));
        }
        if add_device {
            self.begin_add_device();
        }
    }
    fn application_tree(&mut self, ui: &mut egui::Ui, owner: Option<u64>) {
        let caps = self.editor_capabilities(owner);
        let issues = self.tree_issues(ui.ctx());
        let errors = issues.errors(owner);
        let title = Row::new(Icon::Program, crate::i18n::tr("Applikasjon"))
            .badge((errors > 0).then(|| (errors.to_string(), theme::error())));
        let header = tree_view::branch(ui, ("application", owner), true, true, title, |ui| {
                for (tab, kind, label) in [
                    (Tab::Libraries, Icon::Library, "Biblioteker"),
                    (Tab::Main, Icon::St, "Main (PRG)"),
                    (Tab::Tasks, Icon::Task, "Task-konfigurasjon"),
                ] {
                    let label = crate::i18n::tr(label);
                    if (if tab == Tab::Main { issues.row(ui,owner,None,kind,label,self.active == tab && self.active_device == owner) }
                        else { icon_tree_row(ui,kind,label,self.active == tab && self.active_device == owner) })
                    .clicked()
                    {
                        self.select_device(owner);
                        self.open(tab);
                    }
                    if tab == Tab::Tasks {
                        self.task_tree_rows(ui, owner);
                    }
                }
                let library_count=self.objects.iter().filter(|o|o.owner==owner&&o.library.is_some()).count();
                let visibility_key=egui::Id::unique(("show-library-blocks",owner,self.main_epoch));
                let mut show_libraries=ui.ctx().data(|d|d.get_temp::<bool>(visibility_key).unwrap_or(false));
                if library_count>0 && ui.checkbox(&mut show_libraries,crate::i18n::format("Show library blocks ({})", &[&library_count.to_string()])).on_hover_text(crate::i18n::tr("Library sources are read-only. Hidden blocks remain included in builds and the FBD toolbox.")).changed(){ui.ctx().data_mut(|d|d.insert_temp(visibility_key,show_libraries));}
                let entries: Vec<_> = tree_order(&self.objects, owner)
                    .into_iter()
                    .filter(|(i, _)| show_libraries || self.objects[*i].library.is_none())
                    .map(|(i, depth)| {
                        let o = &self.objects[i];
                        (
                            i,
                            format!("{} ({})", o.name, o.kind.short()),
                            icons::object(o.kind, o.language),
                            format!("{} · {}", crate::i18n::tr(o.kind.label()), crate::i18n::tr(o.language.label())),
                            depth,
                        )
                    })
                    .collect();
                for (index, label, icon, kind_text, depth) in entries {
                    let managed = self.objects[index].library.is_some();
                    let row=ui.scope(|ui|{
                        if managed {ui.visuals_mut().override_text_color=Some(theme::muted());}
                        if depth > 0 {
                            let mut member = None;
                            tree_view::indented(ui, |ui| member = Some(issues.row(ui,owner,Some(index),icon,&label,self.active==Tab::Object(index))));
                            member.unwrap()
                        } else {
                            issues.row(ui,owner,Some(index),icon,&label,self.active==Tab::Object(index))
                        }
                    }).inner;
                    let row=if managed {row.on_hover_text(format!("{kind_text}\n{}", crate::i18n::tr("Read-only library source. Manage this block through Libraries.")))}else{row.on_hover_text(kind_text)};
                    if row.clicked() || row.secondary_clicked() {
                        self.select_device(owner);
                        self.open(Tab::Object(index));
                        row.request_focus();
                    }
                    let mut action = None;
                    let mut add_member = None;
                    let (kind, language) = (self.objects[index].kind, self.objects[index].language);
                    let can_have = kind.has_members() && !managed && matches!(language, objects::Language::St | objects::Language::Sfc);
                    procerion_ui::menu::context(&row, |ui| {
                        if can_have {
                            if ui.button(crate::i18n::tr("Add method…")).clicked() {
                                add_member = Some(objects::Kind::Method);
                                procerion_ui::menu::close(ui);
                            }
                            if matches!(kind, objects::Kind::FunctionBlock | objects::Kind::Class) && ui.button(crate::i18n::tr("Add property…")).clicked() {
                                add_member = Some(objects::Kind::Property);
                                procerion_ui::menu::close(ui);
                            }
                            ui.separator();
                        }
                        if ui
                            .add_enabled(!managed, egui::Button::new(crate::i18n::tr("Rename…    F2")))
                            .clicked()
                        {
                            action = Some(false);
                            procerion_ui::menu::close(ui);
                        }
                        if ui.button(crate::i18n::tr("Delete…    Delete")).clicked() {
                            action = Some(true);
                            procerion_ui::menu::close(ui);
                        }
                        if managed {
                            ui.weak(crate::i18n::tr("Library-managed names cannot be changed."));
                        }
                    });
                    if action.is_none() {
                        action = object_actions::row_shortcut(
                            ui,
                            &row,
                            managed,
                            self.object_dialog.is_some(),
                        );
                    }
                    if let Some(delete) = action {
                        self.begin_object_action(index, delete);
                    }
                    if let Some(member) = add_member {
                        let parent = self.objects[index].name.clone();
                        self.object_picker.begin_member(owner, member, &parent, kind);
                    }
                }
                if let Some(choice) = objects::tree_menu(ui, &caps) {
                    self.add_from_menu(owner, choice);
                }
            });
        procerion_ui::menu::context(&header, |ui| {
            if let Some(choice) = objects::menu(ui, &caps) {
                self.add_from_menu(owner, choice);
            }
        });
    }
    /// Opens the dialog for what the Add object menu chose.
    fn add_from_menu(&mut self, owner: Option<u64>, choice: objects::MenuChoice) {
        match choice {
            objects::MenuChoice::Object(kind) => self.object_picker.begin(owner, kind),
            objects::MenuChoice::PersistentVariables => self.object_picker.begin_persistent(owner),
            objects::MenuChoice::Visualization => self.begin_new_visualization(),
            objects::MenuChoice::Trace => self.begin_new_trace(owner),
            objects::MenuChoice::SymbolConfiguration => self.begin_symbol_configuration(owner),
            objects::MenuChoice::RecipeManager => self.begin_new_recipes(owner),
            objects::MenuChoice::AlarmConfiguration => self.begin_alarm_configuration(owner),
            objects::MenuChoice::DataSources => self.begin_data_sources(owner),
            objects::MenuChoice::PlcExtension => self.begin_plc_extension(owner),
        }
    }
    fn tree_item(&mut self, ui: &mut egui::Ui, tab: Tab, label: &str) {
        let selected = self.active == tab && self.tabs.contains(&tab);
        if icon_tree_row(ui, self.tab_icon(tab), label, selected).clicked() {
            self.open(tab);
        }
    }
    /// A document's icon, the same in the tree and on its tab.
    fn tab_icon(&self, tab: Tab) -> Icon {
        match tab {
            Tab::Main => Icon::St,
            Tab::Object(index) => self
                .objects
                .get(index)
                .map_or(Icon::Program, |o| icons::object(o.kind, o.language)),
            Tab::Libraries => Icon::Library,
            Tab::Tasks => Icon::Task,
            Tab::Io => Icon::Io,
            Tab::Devices => Icon::Catalog,
            Tab::Runtimes => Icon::Device,
            Tab::Connection | Tab::Knx => Icon::Link,
            Tab::DeviceView => Icon::Io,
            Tab::Scope => Icon::Trace,
            Tab::Symbols => Icon::Symbols,
            Tab::Recipes(_) => Icon::Recipe,
            Tab::Alarms => Icon::Alarm,
            Tab::DataSources => Icon::DataSource,
            Tab::Settings(_) => Icon::Settings,
            Tab::ProjectInfo => Icon::Project,
            Tab::Visu(_) => Icon::Catalog,
        }
    }
    /// Symbols, Properties, the Ladder toolbox and the editor help: the inspector pane.
    fn inspector(&mut self, ui: &mut egui::Ui, ladder_inspector: Option<usize>) {
                    // The tabs wrap in a narrow pane instead of widening it past its edge.
                    theme::tab_strip(ui, |ui| {
                        if ladder_inspector.is_some() && theme::panel_tab(ui, self.inspector_tab == 2, crate::i18n::tr("Toolbox")).clicked() { self.inspector_tab=2; }
                        for (index, label) in ["Symboler", "Egenskaper"].into_iter().enumerate() {
                            if theme::panel_tab(ui, self.inspector_tab == index, crate::i18n::tr(label)).clicked() {
                                self.inspector_tab = index;
                            }
                        }
                    });
                    if let (2, Some(index)) = (self.inspector_tab, ladder_inspector) {
                        let caps=self.editor_capabilities(self.objects[index].owner);
                        self.objects[index].show_ladder_palette(ui,&caps);
                    } else if self.inspector_tab == 0 && matches!(self.active, Tab::Object(index) if self.objects.get(index).is_some_and(|object| object.language != objects::Language::St)) {
                        // A diagram's own declarations (SFC too since 0.999.366), not Main's.
                        if let Tab::Object(index) = self.active {
                            self.symbols.diagram(ui, &self.objects[index].declarations);
                        }
                    } else if self.inspector_tab == 0 {
                        // Only a choice when there is an analysis of the whole device beside the text.
                        let analysed = [&self.device_semantic.result, &self.semantic.result].iter().any(|r| r.as_ref().is_some_and(|r| r.is_ok()));
                        if analysed {
                            ui.checkbox(&mut self.symbols.local_only, crate::i18n::tr("Only this program's own variables"));
                        }
                        // Live ST and Check ST analyse the whole device: when that analysis is of
                        // the device as it is now, its symbols are shown (Studio 0.999.287; before,
                        // the panel looked only at the single-program analysis and called the
                        // model outdated).
                        let device_current = !self.symbols.local_only
                            && self.device_semantic.result.as_ref().is_some_and(|r| r.is_ok())
                            && self.device_analysis_current();
                        if device_current {
                            let report = self.device_semantic.result.as_ref().unwrap().as_ref().unwrap();
                            if let Some(issue) = self.symbols.semantic(ui, report, false) {
                                self.reveal_device_diagnostic(issue);
                            }
                        } else if !self.symbols.local_only
                            && self.semantic.result.as_ref().is_some_and(|r| r.is_ok())
                        {
                            let stale = self.semantic.result_source != self.analysis_source();
                            let report = self.semantic.result.as_ref().unwrap().as_ref().unwrap();
                            if let Some(issue) = self.symbols.semantic(ui, report, stale) {
                                self.reveal_diagnostic(issue);
                            }
                        } else {
                            if !analysed {
                                crate::theme::note(ui, crate::i18n::tr("The variables of this program. Check ST also finds the blocks, types and global variables it uses."));
                            }
                            let (source, cursor) = match self.active {
                                Tab::Object(index)
                                    if self
                                        .objects
                                        .get(index)
                                        .is_some_and(|o| o.language == objects::Language::St) =>
                                {
                                    let object = &self.objects[index];
                                    (object.source.as_str(), object.editor.caret())
                                }
                                _ => (self.source.as_str(), self.editor.caret()),
                            };
                            if let Some(range) = self.symbols.show(ui, source, cursor, self.dialect)
                            {
                                match self.active {
                                    Tab::Object(index)
                                        if self.objects[index].language
                                            == objects::Language::St =>
                                    {
                                        self.objects[index].editor.reveal(range);
                                    }
                                    _ => {
                                        self.active = Tab::Main;
                                        self.editor.reveal(range);
                                    }
                                }
                            }
                        }
                    }
                    if self.show_properties && self.inspector_tab == 1 {
                        if let Some(index)=ladder_inspector {
                            let caps=self.editor_capabilities(self.objects[index].owner);
                            egui::ScrollArea::vertical().id_salt(("ladder-inspector",self.objects[index].ladder_editor_id())).show(ui,|ui| {
                                self.objects[index].show_ladder_properties(ui,&caps);
                            });
                        } else {
                        ui.strong(crate::i18n::tr("Egenskaper"));
                        ui.separator();
                        ui.label(crate::i18n::tr("Språkprofil"));
                        egui::ComboBox::from_id_salt("dialect")
                            .selected_text(crate::i18n::tr(self.dialect.label()))
                            .show_ui(ui, |ui| {
                                for dialect in [Dialect::Portable, Dialect::Codesys] {
                                    ui.selectable_value(
                                        &mut self.dialect,
                                        dialect,
                                        crate::i18n::tr(dialect.label()),
                                    );
                                }
                            });
                        crate::theme::note(ui, crate::i18n::tr(
                            "Profilen styrer editorhjelp, ikke enhetsstøtte.",
                        ));
                    }
                    }
                    if self.show_help {
                        ui.add_space(12.0);
                        ui.strong(crate::i18n::tr("Editorhjelp"));
                        ui.separator();
                        for line in [
                            "To bokstaver: vis forslag",
                            "Ctrl+Space: alle forslag",
                            "↑ / ↓: velg forslag",
                            "Tab / Enter: sett inn",
                            "Esc: lukk forslag", ] { ui.label(crate::i18n::tr(line));
                        }
                    }
    }

    /// The open documents with their tab strip: the documents pane.
    fn documents_area(&mut self, ui: &mut egui::Ui) {
                egui::Frame::new()
                    .fill(theme::header())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let pane = ui.max_rect();
                        let strip = ui.horizontal(|ui| {
                            ui.set_min_height(theme::TAB);
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            let main = self.main_active;
                            let mut dropped = None;
                            // One row: the tabs without room are in the menu at its end.
                            let tabs: Vec<Tab> = self.tabs.iter().copied().filter(|tab| !self.beside.iter().any(|(t, _)| t == tab)).collect();
                            let widths: Vec<f32> = tabs.iter().map(|tab| document_tab::width(ui, &self.tab_label(*tab))).collect();
                            let shown = document_tab::fitting(&widths, tabs.iter().position(|tab| main == Some(*tab)), ui.available_width());
                            for tab in shown.iter().map(|index| tabs[*index]) {
                                let active = main == Some(tab);
                                let action = document_tab::show(ui, self.tab_icon(tab), &self.tab_label(tab), active);
                                if action.close {
                                    self.close(tab);
                                } else if let Some(below) = action.split {
                                    self.open(tab);
                                    self.beside_request = Some((tab, below));
                                } else if action.select {
                                    self.open(tab);
                                }
                                if let Some(at) = action.dropped_at {
                                    dropped = Some((tab, at));
                                }
                            }
                            if shown.len() < tabs.len() {
                                let hidden: Vec<Tab> = (0..tabs.len()).filter(|index| !shown.contains(index)).map(|index| tabs[index]).collect();
                                let rows: Vec<_> = hidden.iter().map(|tab| (self.tab_icon(*tab), self.tab_label(*tab))).collect();
                                if let Some(index) = document_tab::more(ui, &rows) {
                                    self.open(hidden[index]);
                                }
                            }
                            dropped
                        });
                        // A tab dragged out of the strip opens beside the others, or below them
                        // when let go in the lower part of the window.
                        if let Some((tab, at)) = strip.inner {
                            if !strip.response.rect.expand(6.).contains(at) && self.tabs.len() > 1 {
                                let screen = ui.ctx().content_rect();
                                let below = at.y > pane.top() + (screen.bottom() - pane.top()) * 0.6;
                                self.open(tab);
                                self.beside_request = Some((tab, below));
                            }
                        }
                    });
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        match self.main_active {
                            None => {
                                ui.label(crate::i18n::tr(
                                    "Åpne et program eller en visning fra prosjekttreet.",
                                ));
                            }
                            Some(tab) => self.document_of(ui, tab),
                        }
                    });
    }

    /// Draws document `tab` as if it were the active one; a document that opens another (a link,
    /// the tree) leaves that one active.
    fn document_of(&mut self, ui: &mut egui::Ui, tab: Tab) {
        let before = self.active;
        self.active = tab;
        self.document(ui);
        if self.active == tab {
            self.active = before;
        }
    }

    /// Keeps the documents beside the others in step with the open tabs, and `active` with the
    /// focused pane.
    fn sync_documents_beside(&mut self) {
        use dock_layout::Pane;
        if let Some((tab, below)) = self.beside_request.take() {
            if self.tabs.contains(&tab) {
                dock_layout::open_beside(&mut self.layouts.current, tab, below);
                let label = self.tab_label(tab);
                self.beside.retain(|(t, _)| *t != tab);
                self.beside.push((tab, label));
                self.active = tab;
            }
        }
        // I/O and the device view kept by the layout stay open in their panes, also after the
        // project or the language changed.
        for tab in dock_layout::documents_beside(&self.layouts.real()) {
            if dock_layout::kept_in_layout(tab) {
                if !self.tabs.contains(&tab) {
                    self.tabs.push(tab);
                }
                let label = self.tab_label(tab);
                self.beside.retain(|(t, _)| *t != tab);
                self.beside.push((tab, label));
            }
        }
        // A document closed, removed or now naming something else goes back.
        let stale: Vec<Tab> = dock_layout::documents_beside(&self.layouts.real())
            .into_iter()
            .filter(|tab| {
                !self.tabs.contains(tab)
                    || self.beside.iter().find(|(t, _)| t == tab).is_none_or(|(_, label)| *label != self.tab_label(*tab))
            })
            .collect();
        for tab in stale {
            dock_layout::hide(&mut self.layouts.current, Pane::Document(tab));
        }
        let present = dock_layout::documents_beside(&self.layouts.current);
        self.beside.retain(|(t, _)| present.contains(t));
        let beside = |tab: Tab| present.contains(&tab);
        // Opened by code (the tree, a message, a link): front its pane, or the Documents pane.
        if self.active != self.dock_active_seen {
            if beside(self.active) {
                dock_layout::focus_leaf(&mut self.layouts.current, Pane::Document(self.active));
            } else if self.tabs.contains(&self.active) {
                dock_layout::focus_leaf(&mut self.layouts.current, Pane::Documents);
            }
            self.dock_active_seen = self.active;
        }
        if self.tabs.contains(&self.active) && !beside(self.active) {
            self.main_active = Some(self.active);
        }
        if self.main_active.is_none_or(|tab| !self.tabs.contains(&tab) || beside(tab)) {
            self.main_active = self.tabs.iter().rev().copied().find(|tab| !beside(*tab));
        }
    }

    /// Makes the layout follow the panel switches (View menu, Watch requests, the message
    /// panel's ×) and draws the dockable panes.
    fn dock(&mut self, ui: &mut egui::Ui, ladder_inspector: Option<usize>) {
        use dock_layout::Pane;
        self.layouts.set_width(ui.available_width());
        page::set_work_area(ui, ui.available_rect_before_wrap());
        // The Visu designer and CNC need the room, as before the dock: messages and the
        // inspector step aside there (the inspector also for libraries) and come back after.
        let mut hidden = match self.active {
            Tab::Visu(_) => vec![Pane::Messages, Pane::Watch, Pane::Inspector],
            Tab::Main | Tab::Object(_) => Vec::new(),
            // Symbols and properties belong to a program; a page of settings gets the room,
            // unless a program stands beside it (the panes would jump at every click).
            _ if !self.show_help
                && !self
                    .beside
                    .iter()
                    .map(|(tab, _)| *tab)
                    .chain(self.main_active)
                    .any(|tab| matches!(tab, Tab::Main | Tab::Object(_))) =>
            {
                vec![Pane::Inspector]
            }
            _ => Vec::new(),
        };
        // In a narrow window the open assistant takes the inspector's place, as before the dock,
        // so the editor keeps its width.
        if self.assistant.open && ui.content_rect().width() < 1280.0 && !hidden.contains(&Pane::Inspector) {
            hidden.push(Pane::Inspector);
        }
        self.layouts.set_hidden(hidden);
        // Watch has its own pane now: a request for the old Watch tab of the message panel
        // (message_tab 2) shows and fronts Watch instead, and leaves the message panel as it was.
        if self.message_tab == 2 {
            self.message_tab = if self.dock_seen.1 == 2 { 0 } else { self.dock_seen.1 };
            self.show_messages = self.dock_seen.0;
            self.show_watch = true;
            self.dock_focus_watch = true;
        }
        for (pane, wanted) in [
            (Pane::Project, self.show_tree),
            (Pane::Watch, self.show_watch),
            (Pane::Inspector, self.show_properties || self.show_help),
            (Pane::Messages, self.show_messages),
        ] {
            if self.layouts.hidden.contains(&pane) {
                continue;
            }
            if wanted {
                dock_layout::show(&mut self.layouts.current, pane, self.layouts.width);
            } else {
                dock_layout::hide(&mut self.layouts.current, pane);
            }
        }
        // A request for a message tab (Watch, Output …) or an inspector tab brings its pane to
        // the front of its tab group.
        let seen = (self.show_messages, self.message_tab, self.show_properties, self.inspector_tab);
        if seen != self.dock_seen {
            if (seen.0, seen.1) != (self.dock_seen.0, self.dock_seen.1) && seen.0 {
                dock_layout::focus(&mut self.layouts.current, Pane::Messages);
            }
            if (seen.2, seen.3) != (self.dock_seen.2, self.dock_seen.3) && seen.2 {
                dock_layout::focus(&mut self.layouts.current, Pane::Inspector);
            }
            self.dock_seen = seen;
        }
        if std::mem::take(&mut self.dock_focus_watch) {
            dock_layout::focus(&mut self.layouts.current, Pane::Watch);
        }
        self.sync_documents_beside();
        let active_before = self.active;
        let mut state = std::mem::replace(&mut self.layouts.current, egui_dock::DockState::new(Vec::new()));
        let documents_alone = dock_layout::alone(&state, Pane::Documents);
        let mut viewer = DockViewer { studio: self, ladder_inspector, documents_alone, closed: Vec::new(), returned: Vec::new() };
        egui_dock::DockArea::new(&mut state)
            .id(egui::Id::unique("studio-dock"))
            .style(theme::dock_style(ui))
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_inside(ui, &mut viewer);
        let closed = viewer.closed;
        let returned = viewer.returned;
        self.layouts.current = state;
        for tab in returned {
            dock_layout::hide(&mut self.layouts.current, Pane::Document(tab));
            self.beside.retain(|(t, _)| *t != tab);
            self.active = tab;
            self.main_active = Some(tab);
        }
        // Clicking into a pane makes its document the active one.
        let focus = self.layouts.current.focused_leaf();
        if focus != self.dock_focus_seen {
            self.dock_focus_seen = focus;
            match dock_layout::focused(&self.layouts.current) {
                Some(Pane::Document(tab)) if self.tabs.contains(&tab) => self.active = tab,
                // Unless the click that focused the pane chose another of its tabs.
                Some(Pane::Documents) if self.active == active_before => {
                    if let Some(tab) = self.main_active {
                        self.active = tab;
                    }
                }
                _ => {}
            }
            self.dock_active_seen = self.active;
        }
        for pane in closed {
            match pane {
                Pane::Project => self.show_tree = false,
                Pane::Inspector => {
                    self.show_properties = false;
                    self.show_help = false;
                }
                Pane::Messages => self.show_messages = false,
                Pane::Watch => self.show_watch = false,
                Pane::Document(tab) => {
                    self.beside.retain(|(t, _)| *t != tab);
                    self.close(tab);
                }
                Pane::Documents | Pane::Io | Pane::DeviceView => {}
            }
        }
        if !dock_layout::valid(&self.layouts.current) {
            self.layouts.use_workspace(dock_layout::Workspace::Programming);
            self.flags_from_layout();
        }
        self.layouts.persist(ui.input(|i| i.time));
        self.watch_window_ui(ui);
    }

    /// The line at the bottom: the PLC's state first, then the project; settings at the right.
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status")
            .exact_size(26.0)
            .frame(egui::Frame::new().fill(theme::header()).inner_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // The PLC's state on its own colour, so online and offline differ at a glance.
                    let (color, _) = self.current_runtime().connection_mark();
                    let background = ui.painter().add(egui::Shape::Noop);
                    let state = ui.horizontal_centered(|ui| {
                        ui.add_space(8.0);
                        self.current_runtime().status_badge(ui);
                        ui.add_space(4.0);
                    });
                    let mut area = state.response.rect;
                    area.set_top(ui.max_rect().top());
                    area.set_bottom(ui.max_rect().bottom());
                    ui.painter().set(background, egui::Shape::rect_filled(area, 0.0, color.gamma_multiply(0.16)));
                    let file = self
                        .project_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or_else(|| crate::i18n::tr("Ulagret prosjekt").to_owned(), |p| p.to_string_lossy().into_owned());
                    ui.add_space(4.0);
                    icons::icon(ui, Icon::Project);
                    ui.label(file);
                    if self.project_dirty {
                        theme::pill(ui, crate::i18n::tr("Ulagrede endringer"), theme::accent());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().interact_size.y = 18.0;
                        ui.spacing_mut().button_padding.y = 1.0;
                        ui.small(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(theme::muted()))
                            .on_hover_text("Procerion Logic Studio");
                        ui.separator();
                        crate::theme::note(ui, crate::i18n::tr(self.dialect.label()));
                        ui.separator();
                        self.zoom.show(ui);
                        self.zoom.persist(ui.ctx());
                        self.recovery.status(ui);
                        ui.separator();
                        self.messages.track(&self.project_message);
                        self.messages.show(ui);
                    });
                });
            });
    }

    /// Watch in a window of its own, which can go on another screen.
    fn watch_window_ui(&mut self, ctx: &egui::Context) {
        if !self.watch_window {
            return;
        }
        let mut open = true;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("studio-watch-window"),
            egui::ViewportBuilder::default()
                .with_icon(procerion_ui::icon())
                .with_title(format!("Procerion · Watch · {}", self.project_name()))
                .with_inner_size([900., 600.])
                .with_min_inner_size([480., 320.]),
            |ui, class| {
                if ui.input(|input| input.viewport().close_requested()) {
                    open = false;
                }
                let mut body = |ui: &mut egui::Ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("watch-window-scroll")
                        .show(ui, |ui| { self.current_runtime_mut().watch_ui(ui, false); });
                };
                if class == egui::ViewportClass::EmbeddedWindow {
                    body(ui);
                } else {
                    egui::CentralPanel::default().show(ui, body);
                    variable_drag::chip(ui);
                }
            },
        );
        self.watch_window = open;
    }

    /// The panel switches after a workspace or saved layout was chosen.
    fn flags_from_layout(&mut self) {
        use dock_layout::{contains, Pane};
        let layout = &self.layouts.real();
        self.show_tree = contains(layout, Pane::Project);
        self.show_messages = contains(layout, Pane::Messages);
        self.show_watch = contains(layout, Pane::Watch);
        let inspector = contains(layout, Pane::Inspector);
        self.show_properties = inspector;
        self.show_help &= inspector;
    }

    /// View → Layout: reset, the workspaces, saved layouts and "Save the current layout as".
    fn layout_menu(&mut self, ui: &mut egui::Ui) {
        use dock_layout::Workspace;
        if ui
            .button(crate::i18n::tr("Reset layout"))
            .on_hover_text(crate::i18n::tr("Back to the default layout: project tree, documents, Symbols and properties, and the message panel."))
            .clicked()
        {
            self.layouts.use_workspace(Workspace::Programming);
            self.flags_from_layout();
            procerion_ui::menu::close(ui);
        }
        ui.separator();
        ui.weak(crate::i18n::tr("Workspaces"));
        for workspace in Workspace::ALL {
            if ui.button(workspace.label()).on_hover_text(workspace.hint()).clicked() {
                self.layouts.use_workspace(workspace);
                self.flags_from_layout();
                procerion_ui::menu::close(ui);
            }
        }
        if !self.layouts.saved.is_empty() {
            ui.separator();
            ui.weak(crate::i18n::tr("Saved layouts"));
            let names: Vec<String> = self.layouts.saved.keys().cloned().collect();
            for name in names {
                ui.horizontal(|ui| {
                    if ui.button(&name).clicked() {
                        self.layouts.load(&name);
                        self.flags_from_layout();
                        procerion_ui::menu::close(ui);
                    }
                    if ui.small_button("×").on_hover_text(crate::i18n::tr("Delete this layout")).clicked() {
                        self.layouts.delete(&name);
                    }
                });
            }
        }
        ui.separator();
        ui.weak(crate::i18n::tr("Save the current layout as"));
        ui.horizontal(|ui| {
            ui.add(crate::theme::field(&mut self.layouts.draft).hint_text(crate::theme::hint(crate::i18n::tr("Name"))).desired_width(172.));
            let name = self.layouts.draft.clone();
            let error = dock_layout::name_error(&name);
            let replaces = self.layouts.saved.contains_key(name.trim());
            let label = if replaces { crate::i18n::tr("Replace") } else { crate::i18n::tr("Save") };
            let response = ui.add_enabled(error.is_none(), egui::Button::new(label));
            if let Some(error) = error.filter(|_| !name.is_empty()) {
                response.on_disabled_hover_text(error);
            } else if response.clicked() {
                match self.layouts.save_as(&name) {
                    Ok(()) => {
                        self.layouts.draft.clear();
                        procerion_ui::menu::close(ui);
                    }
                    Err(error) => self.project_message = error,
                }
            }
        });
    }

    fn messages(&mut self, ui: &mut egui::Ui) {
        let ladder_messages = self.ladder_messages(ui.ctx());
        let fbd_messages = self.fbd_messages(ui.ctx());
        let st_messages = self.st_messages(ui.ctx());
        let io_messages = self.io_messages(ui.ctx());
        let local_error_count = io_messages
            .iter()
            .filter(|message| message.is_error())
            .count()
            + ladder_messages.len()
            + fbd_messages.len()
            + st_messages
                .iter()
                .filter(|message| message.is_error())
                .count();
        let warning_count = st_messages
            .iter()
            .filter(|message| !message.is_error())
            .count()
            + io_messages
                .iter()
                .filter(|message| !message.is_error())
                .count();
        // The counts sit to the right of the tabs, or on a line of their own in a narrow
        // pane, so they never cover a tab.
        let narrow = ui.available_width() < 480.0;
        let counts = |ui: &mut egui::Ui, tab: usize| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tab == 0 {
                    theme::pill(ui, "Info (2)", crate::theme::info());
                    if warning_count > 0 { theme::pill(ui, &crate::i18n::format("Warnings ({})", &[&warning_count.to_string()]), theme::warning()); }
                    if local_error_count>0 {theme::pill(ui, &crate::i18n::format("Errors ({})", &[&local_error_count.to_string()]), crate::theme::error()).on_hover_text(crate::i18n::tr("Local ST/LD/FBD/runtime I/O checks and current entry, task and device analysis findings; click a row to open its source."));}
                }
            });
        };
        theme::tab_strip(ui, |ui| {
            // Watch (index 2) has its own pane.
            for (i, label) in [
                "Meldinger",
                "Utdata",
                "Watch",
                "Diagnostikk",
                "Task-analyse",
            ]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 2)
            {
                if theme::panel_tab(ui, self.message_tab == i, crate::i18n::tr(label)).clicked() {
                    self.message_tab = i;
                }
            }
            if !narrow {
                counts(ui, self.message_tab);
            }
        });
        if narrow {
            ui.horizontal(|ui| counts(ui, self.message_tab));
        }

        match self.message_tab {
            0 => {
                let (filter, filter_changed, filter_row) = message_filter::show(ui);
                let active = match self.active {
                    Tab::Object(index) => Some(index),
                    Tab::Main => Some(st_messages::MAIN_SCOPE),
                    _ => None,
                };
                let visible_ladder = ladder_messages
                    .iter()
                    .filter(|message| message.matches(&filter, active))
                    .cloned()
                    .collect::<Vec<_>>();
                let visible_fbd = fbd_messages
                    .iter()
                    .filter(|message| message.matches(&filter, active))
                    .cloned()
                    .collect::<Vec<_>>();
                let visible_st = st_messages
                    .iter()
                    .filter(|message| message.matches(&filter, active))
                    .cloned()
                    .collect::<Vec<_>>();
                let visible_io = io_messages
                    .iter()
                    .filter(|message| message.matches(&filter, active))
                    .cloned()
                    .collect::<Vec<_>>();
                let guidance = [
                    (
                        "Bruk Fil → Lagre eller Ctrl+S for å lagre prosjektet.",
                        "Prosjekt",
                    ),
                    (
                        "Bruk Kontroller ST for syntaks- og typekontroll uten bygging.",
                        "Språktjeneste",
                    ),
                ];
                let visible_guidance = guidance
                    .into_iter()
                    .filter(|(text, source)| {
                        filter.matches(
                            crate::i18n::tr(text),
                            crate::i18n::tr(source),
                            false,
                            None,
                            active,
                        )
                    })
                    .collect::<Vec<_>>();
                let visible_count = visible_ladder.len()
                    + visible_fbd.len()
                    + visible_st.len()
                    + visible_guidance.len()
                    + visible_io.len();
                let total = local_error_count + warning_count + 2;
                let issue_keys = visible_ladder
                    .iter()
                    .map(|message| message.key())
                    .chain(visible_fbd.iter().map(|message| message.key()))
                    .chain(visible_st.iter().map(|message| message.key()))
                    .chain(visible_io.iter().map(|message| message.key()))
                    .collect::<Vec<_>>();
                if let Some(index) =
                    message_navigation::toolbar(ui, filter_row, &issue_keys, visible_count, total)
                {
                    let revealed = if index < visible_ladder.len() {
                        self.reveal_ladder_message(ui.ctx(), &visible_ladder[index])
                    } else if index < visible_ladder.len() + visible_fbd.len() {
                        self.reveal_fbd_message(&visible_fbd[index - visible_ladder.len()])
                    } else if index < visible_ladder.len() + visible_fbd.len() + visible_st.len() {
                        self.reveal_st_message(
                            &visible_st[index - visible_ladder.len() - visible_fbd.len()],
                        )
                    } else {
                        self.reveal_io_message(
                            &visible_io[index
                                - visible_ladder.len()
                                - visible_fbd.len()
                                - visible_st.len()],
                        )
                    };
                    if revealed {
                        message_navigation::select(ui.ctx(), issue_keys[index].clone());
                    }
                }
                theme::table_row(
                    ui,
                    &[
                        crate::i18n::tr("Nivå"),
                        crate::i18n::tr("Beskrivelse"),
                        crate::i18n::tr("Kilde"),
                    ],
                    &[1., 7., 2.],
                    0,
                    false,
                    true,
                );
                let mut scroll = egui::ScrollArea::vertical().id_salt("message-rows");
                if filter_changed {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    self.ladder_message_rows(ui, &visible_ladder);
                    self.fbd_message_rows(ui, &visible_fbd, visible_ladder.len());
                    self.st_message_rows(ui, &visible_st, visible_ladder.len() + visible_fbd.len());
                    self.io_message_rows(
                        ui,
                        &visible_io,
                        visible_ladder.len() + visible_fbd.len() + visible_st.len(),
                    );
                    if visible_count == 0 {
                        ui.weak(crate::i18n::tr("No messages match the current filters."));
                    }
                    for (index, (text, source)) in visible_guidance.iter().enumerate() {
                        theme::table_row(
                            ui,
                            &["Info", crate::i18n::tr(text), crate::i18n::tr(source)],
                            &[1., 7., 2.],
                            index
                                + visible_ladder.len()
                                + visible_fbd.len()
                                + visible_st.len()
                                + visible_io.len(),
                            false,
                            false,
                        );
                    }
                });
            }
            1 => {
                if let Some(issue) = self.current_runtime_mut().build_output(ui) {
                    self.reveal_build_diagnostic(issue);
                }
            }
            2 => {
                egui::ScrollArea::vertical()
                    .id_salt("watch-panel-scroll")
                    .show(ui, |ui| { self.current_runtime_mut().watch_ui(ui, false); });
            }
            4 => self.task_diagnostics_panel(ui),
            _ => {
                self.live_analysis_controls(ui);
                if let Ok(source) = self.device_analysis_source() {
                    crate::theme::note(ui, crate::i18n::tr("Selected device · all programs and ST dependencies"));
                    if let Some(issue) = self.device_semantic.show(ui, &source) {
                        self.reveal_device_diagnostic(issue);
                    }
                } else {
                    let current = self.analysis_source();
                    crate::theme::note(ui, 
                        crate::i18n::tr("Active entry program · ST dependencies (device analysis unavailable)"),
                    );
                    if let Some(issue) = self.semantic.show(ui, &current) {
                        self.reveal_diagnostic(issue);
                    }
                }
            }
        }
    }
    fn document(&mut self, ui: &mut egui::Ui) {
        self.online_values_ui(ui);
        self.debug_marks_ui(ui);
        match self.active {
            Tab::Object(index) => {
                if let Some(object) = self.objects.get(index) {
                    let caps = self.editor_capabilities(object.owner);
                    // The build status changes with each edit (a valid build, or the reason it
                    // is not); in its own scope, so the editor below keeps the same widget ids
                    // and a text field there keeps the focus while typing.
                    let st = object.language == objects::Language::St;
                    let counts = if st { self.st_message_counts(ui.ctx(), Some(index)) } else { (0, 0) };
                    let mut requested = false;
                    // The task's line has the messages; without it the document's own line does.
                    let mut headed = false;
                    if self.active_is_program() {
                        let build = self.configured_build_source();
                        let reported = build.is_err()
                            && match object.language {
                                objects::Language::Ld => !object
                                    .ladder
                                    .local_issues(ui.ctx(), object.ladder_editor_id(), &object.declarations)
                                    .is_empty(),
                                objects::Language::Fbd => {
                                    !fbd_messages::for_object(ui.ctx(), index, object).is_empty()
                                        || self.validate_project_fbs(&object.fbd.document).is_err()
                                }
                                _ => false,
                            };
                        let program = object.name.clone();
                        ui.scope(|ui| match build {
                            Ok(source) => {
                                headed = true;
                                self.current_runtime_mut().editor_build_ui(ui, &source, Some(&program), |ui| {
                                    requested = st && st_messages::shortcut(ui, counts.0, counts.1);
                                });
                            }
                            Err(error) if !reported => {
                                ui.colored_label(crate::theme::error(), error);
                            }
                            Err(_) => {}
                        });
                    }
                    if self.objects[index].kind == objects::Kind::Gvl
                        && retained_view::keeps_values(&self.objects[index].source)
                    {
                        let owner = self.objects[index].owner;
                        let current = self.configured_build_source().ok();
                        let artifact = self
                            .instances
                            .iter()
                            .find(|d| Some(d.id) == owner)
                            .map(|d| &d.runtime)
                            .unwrap_or(&self.runtime)
                            .last_artifact();
                        let stale = artifact.is_some_and(|a| Some(&a.source) != current.as_ref());
                        ui.scope(|ui| retained_view::show(ui, artifact, stale));
                    }
                    if st {
                        self.objects[index].show_with_header(ui, &caps, (!headed).then_some(|ui: &mut egui::Ui| {
                            requested |= st_messages::shortcut(ui, counts.0, counts.1);
                        }));
                        if requested {
                            self.open_st_messages(ui.ctx(), Some(index));
                        }
                    } else {
                        self.objects[index].show(ui, &caps);
                    }
                }
            }
            Tab::Main => {
                let (count, errors) = self.st_message_counts(ui.ctx(), None);
                let mut requested = false;
                let build = self.configured_build_source();
                let written = task::program_name(&self.source).is_some();
                self.current_runtime_mut().main_written = written;
                // In its own scope, as for the other programs: the editor keeps its widget ids.
                ui.scope(|ui| match build {
                    Ok(source) => self.current_runtime_mut().editor_build_ui(ui, &source, None, |ui| {
                        requested = st_messages::shortcut(ui, count, errors);
                    }),
                    Err(error) => {
                        ui.horizontal_wrapped(|ui| {
                            requested = st_messages::shortcut(ui, count, errors);
                            ui.colored_label(crate::theme::error(), error);
                        });
                    }
                });
                if requested {
                    self.open_st_messages(ui.ctx(), None);
                }
                let editable = self.editor_capabilities(self.active_device).language("st");
                if !editable {
                    ui.label(crate::i18n::tr(
                        "ST er ikke erklært støttet av målprofilen. Skrivebeskyttet visning.",
                    ));
                }
                let area = ui
                    .add_enabled_ui(editable, |ui| {
                        self.main_editor_ui(ui);
                    })
                    .response
                    .rect;
                if editable && self.source.trim().is_empty() {
                    self.first_program_ui(ui, area);
                }
            }
            Tab::ProjectInfo => self.project_information_ui(ui),
            Tab::Visu(index) => self.visu_designer_ui(ui, index),
            Tab::Devices => self.devices.show(ui),
            Tab::Connection => {
                if let Some(index)=self.instances.iter().position(|d|Some(d.id)==self.active_device && !d.entry.package.programmable()) {
                    let project = self.project_path.clone();
                    if device_tools::integration_page(ui, &mut self.instances[index], project.as_deref(), &mut self.tool_message) {
                        self.message_tab = 2;
                        self.show_messages = true;
                    }
                    return;
                }
                let header = self
                    .instances
                    .iter()
                    .find(|d| Some(d.id) == self.active_device)
                    .map(|device| runtime::DeviceHeader {
                        title: format!("{} · {}", device.name, device.entry.model.name_in(crate::i18n::code())),
                        details: crate::add_device::editor_capability_text(&device.entry.model),
                        development: device.entry.model.editor.development_only,
                    });
                self.current_runtime_mut().show_page(ui, header);
            }
            Tab::Libraries => {
                egui::ScrollArea::vertical()
                    .id_salt("library-repository-page")
                    .show(ui, |ui| self.library_view(ui));
            }
            Tab::Tasks => {
                if let Some(device) = self.instances.iter().find(|d|Some(d.id)==self.active_device && !d.entry.package.programmable()) {
                    ui.label(crate::i18n::format("Task configuration is not supported by {}.", &[device.entry.package.name_in(crate::i18n::code())]));
                    return;
                }
                let device = self.instances.iter().find(|device| Some(device.id) == self.active_device).map_or("", |d| d.name.as_str());
                page::header(ui, Icon::Task, crate::i18n::tr("Task-konfigurasjon"), device, "", |_| ());
                ui.add_space(4.);
                egui::ScrollArea::vertical()
                    .id_salt("task-configuration-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let picker_open = self.task_picker_open;
                        let action = ui
                            .add_enabled_ui(!picker_open, |ui| {
                                self.current_runtime_mut().task_ui(ui)
                            })
                            .inner;
                        self.task_view_action(action);
                        self.task_problems_ui(ui);
                        self.task_check_ui(ui);
                    });
            }
            Tab::Io => {
                if let Some(device) = self.instances.iter().find(|d|Some(d.id)==self.active_device && !d.entry.package.programmable()) {
                    ui.label(crate::i18n::format("I/O configuration is not supported by {}.", &[device.entry.package.name_in(crate::i18n::code())]));
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("io-configuration-scroll")
                    .show(ui, |ui| {
                        self.remote_io_ui(ui);
                        ui.add_space(8.);
                        runtime::card(ui, "", |ui| {
                            egui::CollapsingHeader::new(crate::i18n::tr("Advanced · direct Modbus read"))
                                .default_open(false)
                                .show_unindented(ui, |ui| self.modbus_inspector.show(ui));
                        });
                    });
            }
            Tab::Knx => self.knx_ui(ui),
            Tab::Symbols => self.symbols_ui(ui),
            Tab::Recipes(at) => self.recipes_ui(ui, at),
            Tab::Alarms => self.alarms_ui(ui),
            Tab::DataSources => self.data_sources_ui(ui),
            Tab::Settings(id) => self.device_settings_ui(ui, id),
            Tab::DeviceView => self.device_view_ui(ui),
            Tab::Scope => self.current_runtime_mut().scope_ui(ui),
            Tab::Runtimes => {
                match self.extensions.show(ui, &mut self.runtimes) {
                    Some(extension_store::Wanted::Connect(package)) => {
                        self.select_device(None);
                        self.runtime.select(*package);
                        self.open(Tab::Connection);
                    }
                    Some(extension_store::Wanted::Preferences) => self.preferences.open(preferences::Page::Extensions),
                    None => {}
                }
            }
        }
    }
}

/// Draws each pane of the dock with Studio.
struct DockViewer<'a> {
    studio: &'a mut Studio,
    ladder_inspector: Option<usize>,
    /// The Documents pane has its tab group to itself.
    documents_alone: bool,
    closed: Vec<dock_layout::Pane>,
    /// Documents sent back into the Documents pane.
    returned: Vec<Tab>,
}

impl egui_dock::TabViewer for DockViewer<'_> {
    type Tab = dock_layout::Pane;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            dock_layout::Pane::Document(document) => self.studio.tab_label(*document).into(),
            _ => tab.title().into(),
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab, _: egui_dock::NodePath) {
        if let dock_layout::Pane::Document(document) = tab {
            if ui.button(crate::i18n::tr("Back into Documents")).clicked() {
                self.returned.push(*document);
                procerion_ui::menu::close(ui);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        use dock_layout::Pane;
        match tab {
            Pane::Project => {
                egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(6, 5)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.studio.tree(ui);
                });
            }
            Pane::Documents => {
                // Alone in its group, the pane needs no «Documents» tab of its own: the open
                // documents' tabs stand in the group's tab bar.
                let mut area = ui.max_rect();
                if self.documents_alone {
                    area.min.y -= theme::TAB;
                    ui.set_clip_rect(area);
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    egui::Frame::new().fill(theme::editor()).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.studio.documents_area(ui);
                    });
                });
            }
            Pane::Inspector => {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 5)).show(ui, |ui| {
                    // The content keeps to the pane's width, so the Ladder toolbox and the tables
                    // fit a narrow pane rather than being cut at its edge.
                    let width = ui.available_width();
                    ui.set_min_width(width);
                    ui.set_max_width(width);
                    self.studio.inspector(ui, self.ladder_inspector);
                });
            }
            Pane::Messages => {
                egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.studio.messages(ui);
                });
            }
            Pane::Document(document) => {
                let document = *document;
                egui::Frame::new().fill(theme::editor()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if self.studio.tabs.contains(&document) {
                        self.studio.document_of(ui, document);
                    }
                });
            }
            // Saved names only; the dock has them as documents (`dock_layout::resolve`).
            Pane::Io | Pane::DeviceView => {}
            Pane::Watch => {
                egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if self.studio.watch_window {
                        ui.label(crate::i18n::tr("Watch is open in its own window."));
                        if ui.button(crate::i18n::tr("Bring Watch back here")).clicked() {
                            self.studio.watch_window = false;
                        }
                        return;
                    }
                    let popped_out = egui::ScrollArea::vertical()
                        .id_salt("watch-panel-scroll")
                        .show(ui, |ui| self.studio.current_runtime_mut().watch_ui(ui, true))
                        .inner;
                    if popped_out {
                        self.studio.watch_window = true;
                    }
                });
            }
        }
    }

    fn closeable(&mut self, tab: &mut Self::Tab) -> bool {
        *tab != dock_layout::Pane::Documents
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> egui_dock::tab_viewer::OnCloseResponse {
        self.closed.push(*tab);
        egui_dock::tab_viewer::OnCloseResponse::Close
    }

    fn allowed_in_windows(&self, tab: &mut Self::Tab) -> bool {
        *tab != dock_layout::Pane::Documents
    }

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::unique(("dock-pane", *tab))
    }

    fn scroll_bars(&self, _tab: &Self::Tab) -> [bool; 2] {
        // Every pane scrolls by itself, as the fixed panels did.
        [false, false]
    }
}

#[cfg(test)]
#[test]
fn the_task_page_and_tree_show_each_task() {
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let frame = |studio: &mut Studio| {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None));
    };
    studio.runtime.task.set_calls(vec![task::Call { program: "@main".into(), instance: "Main_1".into() }]);
    let fast = studio.runtime.task.add_task().unwrap();
    studio.runtime.task.set_calls_of(fast, vec![task::Call { program: "@main".into(), instance: "Main_2".into() }]);
    studio.open(Tab::Tasks);
    for index in [0, fast, 0] {
        studio.current_runtime_mut().select_task(index);
        frame(&mut studio);
        frame(&mut studio);
        assert_eq!(studio.current_runtime().task_selected, index);
        assert_eq!(studio.current_runtime().task_call, studio.current_runtime().task.call_offset(index));
    }
    // Drawing the page leaves both tasks and their calls as they were.
    assert_eq!(studio.runtime.task.entries().len(), 2);
    assert_eq!(studio.runtime.task.calls_of(fast)[0].instance, "Main_2");
}

#[cfg(test)]
#[test]
fn the_symbols_panel_shows_the_live_analysis_of_the_device() {
    fn texts(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    let package = plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
    let entry = RuntimeCatalog { packages: vec![package], warnings: vec![] }.models().remove(0);
    studio.add_instance(add_device::DeviceSelection { name: "PLC_A".into(), entry }).unwrap();
    // Live ST has analysed the device as it is; the single-program analysis never ran.
    studio.source = "PROGRAM Main\nVAR\n    PumpRunning : BOOL;\nEND_VAR\nEND_PROGRAM".into();
    studio.device_semantic_owner = studio.active_device;
    studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
    studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
        "engine": "test", "total": 0, "diagnostics": [], "symbol_total": 1,
        "symbols": [{"name": "PumpRunning", "kind": "variable", "scope": "Main", "datatype": "BOOL",
            "location": {"source": "Main", "line": 2, "column": 5, "message": "Declaration", "code_line": "PumpRunning : BOOL;"}}]
    })).unwrap()));
    // The panel belongs to a program; a page of settings has the room for itself.
    studio.active = Tab::Main;
    studio.semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({"engine": "old", "total": 0, "diagnostics": []})).unwrap()));
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1100.0));
    let mut shown = String::new();
    for _ in 0..3 {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let output = procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None));
        shown.clear();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut shown);
        }
    }
    assert!(shown.contains("PumpRunning"), "{shown}");
    assert!(!shown.contains(crate::i18n::tr("Outdated model — run Check ST or enable live checks.")), "{shown}");
}

#[cfg(test)]
#[test]
fn an_fbd_pin_value_keeps_focus_in_the_whole_window() {
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    // A device, so the tab shows the build status above the diagram: it changes when the
    // undeclared "M" makes the build source invalid.
    let package = plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
    let entry = RuntimeCatalog { packages: vec![package], warnings: vec![] }.models().remove(0);
    studio.add_instance(add_device::DeviceSelection { name: "PLC_A".into(), entry }).unwrap();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1300.0));
    let index = studio.objects.len();
    let mut object = objects::Object::new(studio.active_device, "Mpbus".into(), objects::Kind::Program, objects::Language::Fbd, "BOOL");
    object.declarations = "VAR
    Learn : BOOL;
    Mode : BOOL;
END_VAR
".into();
    let mut document = networks::Document::default();
    {
        // Enable -> AND (second input written on the pin) -> output.
        let graph = &mut document.networks[0].graph;
        *graph = fbd::Graph::default();
        let block = &mut graph.blocks[1];
        block.kind = fbd::BlockKind::And;
        block.input_values.insert(block.input_name(1), "TRUE".into());
    }
    let network = document.networks[0].id;
    let block = document.networks[0].graph.blocks[1].id;
    object.fbd.document = document;
    studio.objects.push(object);
    studio.open(Tab::Object(index));
    let frame = |studio: &mut Studio, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None));
    };
    frame(&mut studio, vec![]);
    studio.objects[index].fbd.test_select(network, block);
    for _ in 0..3 { frame(&mut studio, vec![]); }
    assert!(studio.active_is_program());
    eprintln!("build source before: {:?}", studio.configured_build_source().map(|_| ()));
    let field = studio.objects[index].fbd.test_target("pin-value-in-1").expect("the pin field is shown").center();
    let button = |pressed| egui::Event::PointerButton { pos: field, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    frame(&mut studio, vec![egui::Event::PointerMoved(field), button(true)]);
    frame(&mut studio, vec![button(false)]);
    frame(&mut studio, vec![]);
    let all = |pressed| egui::Event::Key { key: egui::Key::A, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers { ctrl: true, command: true, ..Default::default() } };
    frame(&mut studio, vec![all(true)]);
    frame(&mut studio, vec![all(false)]);
    for (key, text) in [(egui::Key::M, "M"), (egui::Key::O, "o"), (egui::Key::D, "d"), (egui::Key::E, "e")] {
        let press = |pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut studio, vec![press(true), egui::Event::Text(text.into())]);
        frame(&mut studio, vec![press(false)]);
        frame(&mut studio, vec![]);
        frame(&mut studio, vec![]);
    }
    eprintln!("build source after: {:?}", studio.configured_build_source().map(|_| ()));
    let block = &studio.objects[index].fbd.document.networks[0].graph.blocks[1];
    assert_eq!(block.input_value(1), Some("Mode"));
}

#[cfg(test)]
#[test]
fn the_device_view_and_io_stay_in_their_panes_of_the_layout() {
    use dock_layout::{contains, Pane, Workspace};
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
    let frame = |studio: &mut Studio| {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None));
    };
    frame(&mut studio);
    studio.layouts.use_workspace(Workspace::Devices);
    studio.flags_from_layout();
    frame(&mut studio);
    for tab in [Tab::Io, Tab::DeviceView] {
        assert!(studio.tabs.contains(&tab), "{tab:?} is opened for its pane");
        assert!(contains(&studio.layouts.current, Pane::Document(tab)), "{tab:?}");
    }
    assert!(!studio.show_watch, "the Devices workspace has no Watch");
    // Another project: the tabs go, the panes stay and open them again.
    studio.tabs.clear();
    studio.beside.clear();
    frame(&mut studio);
    assert!(studio.tabs.contains(&Tab::DeviceView) && contains(&studio.layouts.current, Pane::Document(Tab::DeviceView)));
    // Closed with its ×, the pane is gone and stays gone.
    dock_layout::hide(&mut studio.layouts.current, Pane::Document(Tab::Io));
    studio.close(Tab::Io);
    frame(&mut studio);
    assert!(!studio.tabs.contains(&Tab::Io) && !contains(&studio.layouts.current, Pane::Document(Tab::Io)));
    // Diagnostics: Watch and the device view at once.
    studio.layouts.use_workspace(Workspace::Diagnostics);
    studio.flags_from_layout();
    frame(&mut studio);
    assert!(studio.show_watch && contains(&studio.layouts.current, Pane::Watch));
    assert!(contains(&studio.layouts.current, Pane::Document(Tab::DeviceView)));
}

#[cfg(test)]
#[test]
fn the_dock_follows_the_panel_switches_and_workspaces() {
    use dock_layout::{contains, Pane, Workspace};
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
    let frame = |studio: &mut Studio| {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None));
    };
    frame(&mut studio);
    for pane in [Pane::Project, Pane::Documents, Pane::Inspector, Pane::Messages] {
        assert!(contains(&studio.layouts.current, pane), "{pane:?}");
    }
    // The View menu and the message panel's × hide panes; a Watch request brings Messages back.
    studio.show_messages = false;
    studio.show_tree = false;
    frame(&mut studio);
    assert!(!contains(&studio.layouts.current, Pane::Messages));
    assert!(!contains(&studio.layouts.current, Pane::Project));
    studio.show_messages = true;
    frame(&mut studio);
    assert!(contains(&studio.layouts.current, Pane::Messages));
    // The old "show Watch" request (message tab 2) shows the Watch pane and leaves Messages.
    studio.show_watch = false;
    studio.message_tab = 1;
    frame(&mut studio);
    assert!(!contains(&studio.layouts.current, Pane::Watch));
    studio.message_tab = 2;
    frame(&mut studio);
    assert!(studio.show_watch && contains(&studio.layouts.current, Pane::Watch));
    assert_eq!(studio.message_tab, 1, "the message panel keeps its tab");
    studio.watch_window = true;
    frame(&mut studio);
    // A workspace sets the switches, so the next frame keeps it as it is.
    studio.layouts.use_workspace(Workspace::Commissioning);
    studio.flags_from_layout();
    assert!(studio.show_tree && studio.show_messages && !studio.show_properties);
    frame(&mut studio);
    assert!(!contains(&studio.layouts.current, Pane::Inspector));
    // Reset.
    studio.layouts.use_workspace(Workspace::Programming);
    studio.flags_from_layout();
    frame(&mut studio);
    assert!(studio.show_properties && contains(&studio.layouts.current, Pane::Inspector));
    // A document beside the others: its own pane, the Documents pane keeps another, and it goes
    // back when the document is closed.
    studio.open(Tab::Tasks);
    frame(&mut studio);
    studio.beside_request = Some((Tab::Tasks, false));
    frame(&mut studio);
    assert_eq!(dock_layout::documents_beside(&studio.layouts.current), vec![Tab::Tasks]);
    assert_eq!(studio.active, Tab::Tasks);
    assert!(studio.main_active.is_some_and(|tab| tab != Tab::Tasks));
    studio.open(Tab::Main);
    frame(&mut studio);
    assert_eq!(studio.main_active, Some(Tab::Main));
    assert_eq!(dock_layout::focused(&studio.layouts.current), Some(Pane::Documents));
    studio.open(Tab::Tasks);
    frame(&mut studio);
    assert_eq!(dock_layout::focused(&studio.layouts.current), Some(Pane::Document(Tab::Tasks)));
    assert_eq!(studio.main_active, Some(Tab::Main), "the Documents pane keeps its document");
    studio.close(Tab::Tasks);
    frame(&mut studio);
    assert!(dock_layout::documents_beside(&studio.layouts.current).is_empty());
    // The layout menu draws.
    let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| studio.layout_menu(ui));
    });
}

impl eframe::App for Studio {
    /// A simulation's runtime ends with Studio (Studio 0.999.124).
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.runtime.stop_simulation();
        for device in &mut self.instances {
            device.runtime.stop_simulation();
        }
        simulation::forget_unsaved();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.sync_device_settings();
        if self.git_update_tick(ui) {
            self.capture.update(ui);
            return;
        }
        self.start.poll_loading(ui);
        if self.splash.active {
            self.start.ensure_loading(ui);
            let shown = self.splash.show(ui, self.start.loading_status());
            if !self.splash.active {
                self.zoom.restore(ui);
            }
            if shown {
                self.capture.update(ui);
                return;
            }
        }
        #[cfg(debug_assertions)]
        if self.preview_watch_full {
            egui::CentralPanel::default().show(ui, |ui| self.runtime.watch_preview_full(ui));
            self.capture.update(ui);
            return;
        }
        self.recovery_tick(ui);
        if std::mem::take(&mut self.semantic_check_on_open) {
            self.choose_analysis_entry();
            self.semantic.request(self.analysis_source(), ui);
        }
        if ui.input_mut(|input| {
            input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::F,
            )
        }) {
            self.begin_project_search();
        }
        self.project_search_shortcuts(ui);
        self.semantic.poll();
        self.task_semantic.poll();
        self.device_semantic.poll();
        self.update_project_fbs(ui);
        self.update_semantic_marks();
        let semantic_ready = self.semantic.result_source == self.analysis_source()
            && self.semantic.result.as_ref().is_some_and(|r| {
                r.as_ref()
                    .is_ok_and(|report| !report.diagnostics.iter().any(|d| d.severity == "error"))
            });
        self.editor.semantic_definitions = semantic_ready;
        let current_context = self.analysis_source();
        let project_types = st_language::type_declarations(&current_context, self.dialect);
        match self.active {
            Tab::Main => self.editor.project_types = project_types,
            Tab::Object(index) => self.objects[index].editor.project_types = project_types,
            _ => {}
        }
        let call_context = signature_help::declarations(&current_context);
        if self
            .editor
            .semantic_calls
            .as_ref()
            .is_some_and(|calls| call_context.as_ref() != Some(&calls.context_declarations))
        {
            self.editor.semantic_calls = None;
        }
        if self
            .editor
            .semantic_globals
            .as_ref()
            .is_some_and(|globals| {
                !semantic_completion::compatible(&globals.context, &current_context)
            })
        {
            self.editor.semantic_globals = None;
        }
        for object in &mut self.objects {
            if object
                .editor
                .semantic_calls
                .as_ref()
                .is_some_and(|calls| call_context.as_ref() != Some(&calls.context_declarations))
            {
                object.editor.semantic_calls = None;
            }
            if object
                .editor
                .semantic_globals
                .as_ref()
                .is_some_and(|globals| {
                    !semantic_completion::compatible(&globals.context, &current_context)
                })
            {
                object.editor.semantic_globals = None;
            }
            object.editor.semantic_definitions =
                semantic_ready && object.language == objects::Language::St;
        }
        if semantic_ready {
            let report = self.semantic.result.as_ref().unwrap().as_ref().unwrap();
            let hints = semantic_completion::candidates(report);
            let functions = report
                .symbols
                .iter()
                .filter(|symbol| {
                    matches!(
                        symbol.kind.as_str(),
                        "function" | "functionBlock" | "variable" | "constant" | "type"
                    ) && symbol.scope == "GLOBAL"
                })
                .cloned()
                .collect();
            match self.active {
                Tab::Main if self.semantic_entry.is_none() => {
                    self.editor.semantic_calls =
                        signature_help::Calls::new(&self.source, &current_context, functions);
                    self.editor.semantic_globals = Some(semantic_completion::Globals {
                        source: self.source.clone(),
                        context: current_context.clone(),
                        hints,
                    })
                }
                Tab::Object(index)
                    if self.objects[index].language == objects::Language::St
                        && self.objects[index].owner == self.active_device =>
                {
                    self.objects[index].editor.semantic_calls = signature_help::Calls::new(
                        &self.objects[index].source,
                        &current_context,
                        functions,
                    );
                    self.objects[index].editor.semantic_globals =
                        Some(semantic_completion::Globals {
                            source: self.objects[index].source.clone(),
                            context: current_context.clone(),
                            hints,
                        });
                }
                _ => {}
            }
        }

        self.symbol_search_shortcut(ui);
        self.task_diagnostic_shortcuts(ui);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F7)) {
            self.build_and_deploy_active_program();
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F7)) {
            self.build_active_program();
        }
        if ui.input(|i| i.viewport().close_requested()) && !self.exit_approved {
            ui.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_exit = true;
        }
        self.exit_dialog(ui);
        self.project_shortcuts(ui);
        self.refresh_project_title(ui);
        self.project_dialog(ui);
        self.project_package_tick(ui);
        self.task_program_dialog(ui);
        self.runtime.poll(ui);
        for device in &mut self.instances {
            device.runtime.poll(ui);
        }
        self.simulation_tick();
        // Names as the program spells them, wherever a path of its build is shown.
        spelling::follow(self.current_runtime().last_artifact());
        self.runtime.trend_window(ui);
        for device in &mut self.instances {
            device.runtime.trend_window(ui);
        }
        let scope = std::mem::take(&mut self.runtime.scope_requested)
            | self.instances.iter_mut().fold(false, |any, d| std::mem::take(&mut d.runtime.scope_requested) | any);
        if scope {
            self.open(Tab::Scope);
        }
        // Connecting lacks the login, or the PLC shows a certificate to look at: on its page.
        if std::mem::take(&mut self.current_runtime_mut().connection_requested) {
            self.open(Tab::Connection);
        }
        self.ribbon_ui(ui);
        self.status_bar(ui);
        if ui
            .data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("show-ladder-messages")))
            .unwrap_or(false)
        {
            self.show_messages = true;
            self.message_tab = 0;
        }
        let ladder_inspector = match self.active {
            Tab::Object(index)
                if self
                    .objects
                    .get(index)
                    .is_some_and(|object| object.language == objects::Language::Ld) =>
            {
                Some(index)
            }
            _ => None,
        };
        if let Some(index) = ladder_inspector {
            let id = self.objects[index].ladder_editor_id();
            let previous = ui
                .data_mut(|data| data.get_temp::<egui::Id>(egui::Id::unique("active-ladder-toolbox")));
            if previous != Some(id)
                || ui
                    .data_mut(|data| data.remove_temp::<bool>(id.with("ladder-open-toolbox")))
                    .unwrap_or(false)
            {
                self.show_properties = true;
                self.inspector_tab = 2;
            }
            ui.data_mut(|data| data.insert_temp(egui::Id::unique("active-ladder-toolbox"), id));
        } else {
            ui.data_mut(|data| data.remove::<egui::Id>(egui::Id::unique("active-ladder-toolbox")));
        }
        if ladder_inspector
            .is_some_and(|index| self.objects[index].take_ladder_inspector_request(ui))
        {
            self.show_properties = true;
            self.inspector_tab = 1;
        }
        self.assistant_ui(ui);
        self.dock(ui, ladder_inspector);
        let names: Vec<_> = self.instances.iter().map(|d| d.name.clone()).collect();
        let project = self.project_name();
        if let Some(selection) = self.picker.show(ui, &self.runtimes.models(), &names, &project) {
            let _ = self.add_instance(selection);
        }
        let owner = self.object_picker.owner();
        let caps = self.editor_capabilities(owner);
        let names = self.object_names(owner);
        if self.object_picker.open {
            let source = source_bundle::assemble_entries(
                &[("Main".into(), None, self.main_source(owner).into())],
                owner,
                &self.objects,
            );
            self.object_picker.set_type_context(&source, self.dialect);
            let tasks = self.tasks_for_new_program(owner);
            self.object_picker.set_tasks(tasks);
        }
        let names = match self.object_picker.parent() {
            Some((parent, _)) => self.member_names(self.object_picker.owner(), parent),
            None => names,
        };
        let member_parent = self.object_picker.parent().map(|(parent, _)| parent.to_owned());
        if let Some(request) = self.object_picker.show(ui, &caps, &names) {
            if let Some(parent) = member_parent {
                if let Err(error) = self.add_member(request.owner, &parent, request.kind, &request.name, &request.return_type) {
                    self.project_message = error;
                }
                return;
            }
            let source = self.object_picker.template_source(&request);
            let (program, task) = (request.name.clone(), self.object_picker.task());
            if self.add_object(request).is_ok() {
                if let Some(task) = task {
                    let main = task::program_name(&self.source).is_some();
                    self.current_runtime_mut().task.add_call(task, &program, main);
                }
                if let (Some(source), Tab::Object(index)) = (source, self.active) {
                    self.objects[index].source = source;
                }
            }
        }
        if let Some(request) = ladder_file::take_request(ui) {
            let editor = request.editor;
            let result = self.import_ladder(request);
            ladder_file::finish(ui, editor, result);
        }
        self.generated_diagnostic_ui(ui);
        self.symbol_search_dialog(ui);
        self.project_search_requests();
        self.extension_offer_requests();
        self.commissioning_requests();
        self.watch_requests(ui);
        self.cross_reference_requests();
        self.runtime_build_requests();
        self.plc_compare_tick();
        self.project_search_dialog(ui);
        self.cross_reference_window(ui);
        self.static_analysis_window(ui);
        self.test_manager_window(ui);
        self.profiler_window(ui);
        self.debugger_frame(ui);
        self.rename_requests();
        self.rename_dialog(ui);
        self.help_requests(ui);
        self.visualization_dialogs(ui);
        self.trace_dialog_windows(ui);
        self.outside_change_window(ui);
        self.coupler_removal_window(ui);
        self.template_dialog_window(ui);
        self.template_import_window(ui);
        self.command_search_window(ui);
        self.preferences_tick(ui);
        self.preferences_window(ui);
        self.symbol_dialogs(ui);
        self.recipe_dialogs(ui);
        self.alarm_dialogs(ui);
        self.data_dialogs(ui);
        self.extension_dialogs(ui);
        self.extension_tick(ui);
        self.project_tool_tick(ui);
        self.engineering_tick(ui);
        self.engineering_window(ui);
        self.device_settings_dialogs(ui);
        self.visualization_instances(ui);
        self.object_action_dialog(ui);
        self.plcopen_import_dialog(ui);
        self.codesys_import_dialog(ui);
        self.electrical_tick(ui);
        self.electrical_import_window(ui);
        self.diagram_pages_window(ui);
        self.semantic_info_requests();
        self.semantic_definition_requests();
        if self.semantic_info.is_some() {
            let device = self.semantic_info.as_ref().is_some_and(|info| info.device);
            let analysis_source = if device {
                self.device_analysis_source().unwrap_or_default()
            } else {
                self.analysis_source()
            };
            if let Some(target) = semantic::info_window(
                &mut self.semantic_info,
                ui,
                &analysis_source,
                self.active_device,
            ) {
                if device {
                    self.reveal_device_diagnostic(target);
                } else {
                    self.reveal_diagnostic(target);
                }
            }
        }
        self.update_live_analysis(ui, std::time::Instant::now());
        self.update_task_auto_check(ui, std::time::Instant::now());
        self.versions_window(ui);
        // The templates are a window over the workspace (Studio 0.999.264).
        if self.start.visible {
            self.start_ui(ui);
        }
        // Last, so it knows what the place under the pointer does with the variable.
        variable_drag::chip(ui);
        self.capture.update(ui);
    }
}

fn main() -> eframe::Result {
    let started_in = std::env::current_dir().unwrap_or_default();
    startup::initialize();
    let startup_args: Vec<_> = std::env::args().collect();
    // The command line (`procerion-cli`): the same Studio, without a window.
    if startup_args.get(1).is_some_and(|a| a == cli::FLAG) {
        std::process::exit(cli::run(&started_in, &startup_args[2..]));
    }
    let splash_enabled = splash::enabled(&startup_args);
    let options = eframe::NativeOptions {
        viewport: if splash_enabled {
            egui::ViewportBuilder::default()
                .with_icon(procerion_ui::icon())
                .with_inner_size([760., 380.])
                .with_min_inner_size([600., 330.])
                .with_decorations(false)
                .with_resizable(false)
        } else {
            egui::ViewportBuilder::default()
                .with_icon(procerion_ui::icon())
                .with_inner_size(preview::viewport_size())
                .with_min_inner_size([960., 640.])
        },
        ..Default::default()
    };
    eframe::run_native(
        "Procerion · Blink",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            theme::restore(&cc.egui_ctx);
            let mut studio = Studio::new();
            // Screenshot QA must not create recovery copies or show another session's copies.
            if !std::env::args().any(|a| a == "--preview-capture") {
                studio.recovery.enable();
                // The user's panel layout; screenshot runs keep the default and change nothing.
                studio.layouts = dock_layout::Layouts::load_and_persist();
                studio.flags_from_layout();
                preferences::load();
                studio.auto_check.enabled = preferences::get().live_st;
                ribbon::set_folded(&cc.egui_ctx, preferences::get().ribbon_folded);
            }
            let args: Vec<_> = std::env::args().collect();
            studio.splash = splash::State::native(&args);
            if !studio.splash.active {
                studio.zoom.restore(&cc.egui_ctx);
            }
            if !args.iter().any(|a| {
                a == "--project"
                    || a == "--open-runtime"
                    || a == "--check-st"
                    || a == "--search-project"
                    || (a.starts_with("--show-") && a != "--show-start")
            }) {
                studio.source.clear();
                studio.local_main.clear();
                studio.start.visible = true;
                // The start window is there when there is no such project or it cannot be opened.
                if preferences::get().start == preferences::Start::LastProject && args.len() == 1 {
                    if let Some(path) = recent::load().into_iter().find(|p| p.is_file()) {
                        studio.start.visible = !studio.load_project(&path);
                    }
                }
            } else if args.iter().any(|a| a == "--show-start") {
                studio.start.visible = true;
            }
            if studio.start.visible {
                studio.start.preview_args(&args);
            }
            if std::env::args().any(|arg| arg == "--show-network-variables") {
                if let Tab::Object(index) = studio.active {
                    if studio.objects[index].language == objects::Language::Ld {
                        cc.egui_ctx.data_mut(|data| {
                            data.insert_temp(
                                studio.objects[index]
                                    .ladder_editor_id()
                                    .with("ladder-network-variables"),
                                0usize,
                            )
                        });
                    }
                }
            }
            Ok(Box::new(studio))
        }),
    )
}

impl Studio {
    /// The device's tasks under Task configuration, as in CODESYS, and "+ Task".
    fn task_tree_rows(&mut self, ui: &mut egui::Ui, owner: Option<u64>) {
        let runtime = self.instances.iter().find(|d| Some(d.id) == owner).map(|d| &d.runtime).unwrap_or(&self.runtime);
        let tasks = runtime.task.tasks();
        let shown = (self.active == Tab::Tasks && self.active_device == owner).then_some(runtime.task_selected);
        let programmable = self.instances.iter().find(|d| Some(d.id) == owner).is_none_or(|d| d.entry.package.programmable());
        let mut chosen = None;
        let mut add = false;
        tree_view::indented(ui, |ui| {
            for (index, task) in tasks.iter().enumerate() {
                let label = format!("{} · {}", task.name, crate::runtime::task_timing_text(task));
                if icon_tree_row(ui, Icon::Task, &label, shown == Some(index))
                    .on_hover_text(crate::i18n::format("Priority {} · {} program calls", &[&task.priority.to_string(), &task.calls.len().to_string()]))
                    .clicked()
                {
                    chosen = Some(index);
                }
            }
            if programmable && tasks.len() < task::MAX_TASKS {
                add = tree_view::action(ui, crate::i18n::tr("+ Task")).on_hover_text(crate::i18n::tr("Adds a cyclic task with its own interval and priority.")).clicked();
            }
        });
        if add {
            self.select_device(owner);
            let runtime = self.current_runtime_mut();
            if let Some(index) = runtime.task.add_task() {
                runtime.select_task(index);
            }
            self.open(Tab::Tasks);
        } else if let Some(index) = chosen {
            self.select_device(owner);
            self.current_runtime_mut().select_task(index);
            self.open(Tab::Tasks);
        }
    }
}
/// The device's objects in tree order with their depth: each function block or interface is
/// followed by its methods and properties (0.999.168); a member whose parent is gone comes last.
fn tree_order(objects: &[objects::Object], owner: Option<u64>) -> Vec<(usize, usize)> {
    let mut order = Vec::new();
    for (index, object) in objects.iter().enumerate().filter(|(_, o)| o.owner == owner && !o.kind.is_member()) {
        order.push((index, 0));
        if object.kind.has_members() {
            order.extend(source_bundle::members(object, owner, objects).map(|(member, _)| (member, 1)));
        }
    }
    for (index, _) in objects.iter().enumerate().filter(|(_, o)| o.owner == owner && o.kind.is_member()) {
        if !order.iter().any(|(placed, _)| *placed == index) {
            order.push((index, 0));
        }
    }
    order
}

fn icon_tree_row(ui: &mut egui::Ui, kind: Icon, label: &str, selected: bool) -> egui::Response {
    Row::new(kind, label).selected(selected).show(ui)
}
fn add_device_menu(ui: &mut egui::Ui, add: &mut bool) {
    ui.horizontal(|ui| {
        icons::icon(ui, Icon::Plus);
        if ui.button(crate::i18n::tr("Legg til enhet …")).clicked() {
            *add = true;
            procerion_ui::menu::close(ui);
        }
    });
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn a_click_on_a_document_tab_in_the_docks_tab_bar_opens_it() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.),
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        let size = egui::vec2(1400., 800.);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.open(Tab::Tasks);
        studio.open(Tab::Main);
        studio.layouts.set_width(size.x);
        let frame = |studio: &mut Studio, events| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
            procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None))
        };
        frame(&mut studio, vec![]);
        let output = frame(&mut studio, vec![]);
        let label = studio.tab_label(Tab::Tasks);
        let at = output.shapes.iter().filter_map(|s| position(&s.shape, &label)).find(|p| p.y < theme::TAB).expect("the tab stands in the dock's tab bar");
        assert!(!output.shapes.iter().any(|s| position(&s.shape, dock_layout::Pane::Documents.title()).is_some_and(|p| p.y > theme::TAB)));
        frame(&mut studio, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(&mut studio, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
        assert!(studio.active == Tab::Tasks, "the click opens it");
        // The pane shows it from the next frame, and it stays the active one.
        frame(&mut studio, vec![]);
        assert!(studio.active == Tab::Tasks && studio.main_active == Some(Tab::Tasks));
    }
    #[test]
    fn a_narrow_pane_has_a_menu_for_the_other_tabs_and_a_button_for_the_toolbox() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text().trim() == text => Some(t.pos + t.galley.size() / 2.),
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        let size = egui::vec2(960., 640.);
        let ctx = egui::Context::default();
        let mut studio = crate::template_ventilation::studio();
        studio.select_device(studio.instances.first().map(|d| d.id));
        for tab in [Tab::Main, Tab::Libraries, Tab::Tasks, Tab::Connection, Tab::Alarms] {
            studio.open(tab);
        }
        let diagram = Tab::Object(studio.objects.iter().position(|o| o.name == "Ahu").unwrap());
        studio.open(diagram);
        studio.layouts.set_width(size.x);
        let frame = |studio: &mut Studio, events| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
            procerion_ui::preview::run(&ctx, input, |ctx| studio.dock(ctx, None))
        };
        let click = |studio: &mut Studio, at| {
            frame(studio, vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                frame(studio, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            frame(studio, vec![]);
            frame(studio, vec![])
        };
        let find = |output: &egui::FullOutput, text: &str| output.shapes.iter().find_map(|s| position(&s.shape, text));
        frame(&mut studio, vec![]);
        let output = frame(&mut studio, vec![]);
        // The toolbox is a button until it is asked for.
        let palette = i18n::tr("Palett");
        assert!(find(&output, palette).is_none());
        let button = icons::tool_position(&ctx, "Show the toolbox").expect("the button for the toolbox");
        let output = click(&mut studio, button);
        assert!(find(&output, palette).is_some());
        // One row of tabs with the open one, and the rest in the menu.
        let alarms = studio.tab_label(Tab::Alarms);
        assert!(!output.shapes.iter().any(|s| position(&s.shape, &alarms).is_some_and(|p| p.y < theme::TAB)));
        let shown = studio.tabs.iter().filter(|tab| output.shapes.iter().any(|s| position(&s.shape, &studio.tab_label(**tab)).is_some_and(|p| p.y < theme::TAB))).count();
        assert!(output.shapes.iter().any(|s| position(&s.shape, "Ahu").is_some_and(|p| p.y < theme::TAB)));
        let count = (studio.tabs.len() - shown).to_string();
        let more = output.shapes.iter().filter_map(|s| position(&s.shape, &count)).find(|p| p.y < theme::TAB).expect("the menu says how many");
        let output = click(&mut studio, more);
        let entry = output.shapes.iter().filter_map(|s| position(&s.shape, &alarms)).filter(|p| p.x > more.x - 40.).min_by(|a, b| a.y.total_cmp(&b.y)).expect("the tab stands in the menu");
        click(&mut studio, entry);
        assert!(studio.active == Tab::Alarms && studio.main_active == Some(Tab::Alarms));
    }
    #[test]
    fn ladder_file_import_creates_new_object_and_refuses_conflicts_without_overwriting() {
        let mut studio = Studio::new();
        let program = ladder_file::ProgramFile {
            format_version: 1,
            name: "Transferred".into(),
            declarations: "VAR Signal,Lamp : BOOL; END_VAR".into(),
            diagram: ladder::Document::default(),
        };
        let request = ladder_file::ImportRequest {
            owner: None,
            program: program.clone(),
            editor: egui::Id::unique("import-test"),
        };
        let count = studio.objects.len();
        studio.import_ladder(request.clone()).unwrap();
        assert_eq!(studio.objects.len(), count + 1);
        let imported = &studio.objects[count];
        assert_eq!(imported.name, "Transferred");
        assert_eq!(imported.language, objects::Language::Ld);
        assert_eq!(imported.declarations, program.declarations);
        assert_eq!(imported.ladder, program.diagram);
        assert_eq!(imported.owner, None);
        assert!(studio.import_ladder(request.clone()).is_err());
        assert_eq!(studio.objects.len(), count + 1);
        assert_eq!(studio.objects[count].declarations, program.declarations);
        let mut invalid = request.clone();
        invalid.program.format_version = 99;
        assert!(studio.import_ladder(invalid).is_err());
        let mut invalid = request;
        invalid.owner = Some(999);
        invalid.program.name = "Other".into();
        assert!(studio.import_ladder(invalid).is_err());
        assert_eq!(studio.objects.len(), count + 1);
    }
    #[test]
    fn model_profiles_gate_creation_and_names_are_scoped_per_device() {
        let mut studio = Studio::new();
        for (i, entry) in sample_models().into_iter().enumerate() {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: format!("PLC_{i}"),
                    entry,
                })
                .unwrap();
        }
        let request = |owner, language| objects::Request {
            owner: Some(owner),
            name: "Logic".into(),
            kind: objects::Kind::Program,
            language,
            return_type: "BOOL".into(),
        };
        assert!(studio
            .add_object(request(1, objects::Language::Cfc))
            .is_err());
        studio
            .add_object(request(2, objects::Language::Fbd))
            .unwrap();
        assert!(studio
            .add_object(request(2, objects::Language::St))
            .is_err());
        studio
            .add_object(request(1, objects::Language::Fbd))
            .unwrap();
        assert!(studio
            .add_object(request(999, objects::Language::St))
            .is_err());
        assert_eq!(studio.objects[0].owner, Some(2));
        assert_eq!(studio.objects[1].owner, Some(1));
        assert_eq!(studio.objects.len(), 2);
    }
    #[test]
    fn fbd_and_object_picker_render_without_runtime() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio
            .add_object(objects::Request {
                owner: None,
                name: "Logic".into(),
                kind: objects::Kind::Program,
                language: objects::Language::Fbd,
                return_type: "BOOL".into(),
            })
            .unwrap();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
        });
        studio.object_picker.begin(None, objects::Kind::Program);
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            studio
                .object_picker
                .show(ctx, &objects::offline_capabilities(), &["Main".into()]);
        });
    }
    fn sample_models() -> Vec<plc_catalog::AvailableModel> {
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        plc_catalog::RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
    }
    #[test]
    fn adding_models_creates_independent_named_instances_and_the_first_gets_the_code() {
        let mut studio = Studio::new();
        let models = sample_models();
        let source = studio.source.clone();
        for (i, entry) in models.into_iter().enumerate() {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: format!("PLC_{}", i + 1),
                    entry,
                })
                .unwrap();
        }
        assert_eq!(studio.instances.len(), 2);
        assert_ne!(studio.instances[0].id, studio.instances[1].id);
        assert!(studio
            .instances
            .iter()
            .all(|d| d.runtime.snapshot.is_none()));
        assert!(studio.source.is_empty());
        assert_eq!(studio.main_source(Some(1)), source);
        assert!(studio.main_source(None).is_empty());
        assert_eq!(studio.active_device, Some(2));
        assert!(studio
            .add_instance(add_device::DeviceSelection {
                name: "plc_1".into(),
                entry: sample_models().remove(0)
            })
            .is_err());
    }
    #[test]
    fn right_click_on_empty_tree_space_opens_context_menu() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        let pos = egui::pos2(200.0, 500.0);
        let mut opened = false;
        let mut frame = |events| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = ui.scope_id().with("empty-tree-context");
                        studio.tree(ui);
                        opened = ui
                            .read_response(id)
                            .is_some_and(|r| r.context_menu_opened());
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(opened);
    }
    #[test]
    fn picker_renders_models_with_filters() {
        let ctx = egui::Context::default();
        let mut picker = add_device::DevicePicker::default();
        picker.begin(&[], &[]);
        let models = sample_models();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            picker.show(ctx, &models, &[], "Plant");
        });
    }
    #[test]
    fn switching_and_closing_tabs_keeps_document_text() {
        let mut studio = Studio::new();
        studio.source.push_str("\n// unsaved");
        let text = studio.source.clone();
        studio.open(Tab::Devices);
        studio.open(Tab::Devices);
        assert_eq!(
            studio.tabs.iter().filter(|t| **t == Tab::Devices).count(),
            1
        );
        studio.close(Tab::Main);
        studio.open(Tab::Main);
        assert_eq!(studio.source, text);
        assert_eq!(studio.active, Tab::Main);
    }
    #[test]
    fn layout_renders_all_document_views_without_runtime() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::default();
        for tab in [
            Tab::Main,
            Tab::Libraries,
            Tab::Tasks,
            Tab::Io,
            Tab::Devices,
            Tab::Runtimes,
            Tab::Connection,
        ] {
            studio.open(tab);
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
            });
        }
    }
}
