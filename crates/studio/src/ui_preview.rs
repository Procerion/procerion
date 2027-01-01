//! Headless previews of Studio's surfaces (tests only), drawn as SVG by `procerion_ui::preview`.
use eframe::egui;
pub use procerion_ui::preview::{folder, render};

/// The languages a review renders: PROCERION_UI_LANGUAGES (comma separated), else all four.
pub fn languages() -> Vec<String> {
    std::env::var("PROCERION_UI_LANGUAGES").map(|t| t.split(",").map(|s| s.trim().to_owned()).collect()).unwrap_or_else(|_| ["en", "nb", "de", "fr"].map(String::from).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    /// A Studio with the Procerion Runtime template, as a new project.
    fn studio() -> crate::Studio {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/10-procerion/template.toml");
        let template = crate::project_templates::Template::load(&root).unwrap();
        let choices = crate::project_templates::Choices::defaults(&template.manifest);
        let models = plc_catalog::RuntimeCatalog::discover(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages")).models();
        let prepared = template.prepare(&choices, &models).unwrap();
        let mut studio = crate::Studio::new();
        studio.apply_project_template(prepared);
        studio
    }

    /// Watch and adding variables to it and the scope (0.999.370).
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_watch() {
        use crate::runtime::tests::watch_panel;
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let list = ["MAIN_1.SPEED", "MAIN_1.RUN", "MAIN_1.LEVEL", "MAIN_1.PUMP.TOTAL", "MAIN_1.GONE"];
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light")] {
            let write = |surface: &str, svg: String| std::fs::write(folder.join(format!("{surface}-{name}.svg")), svg).unwrap();
            for (surface, list, width) in [("watch", &list[..], 1100.), ("watch-empty", &[][..], 1100.), ("watch-narrow", &list[..], 360.)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut panel = watch_panel(list);
                write(surface, render(&ctx, egui::vec2(width, 330.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| panel.watch_ui(ui, true));
                }));
            }
            // The search with its hits, and the scope with a variable on its way in.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let names: Vec<(String, &str)> = (0..40).map(|i| (format!("MAIN_1.PRICES.PERIODEND[{i}]"), "LINT")).chain([("MAIN_1.PRICELIMIT".to_owned(), "REAL"), ("GVL_IO.PRICEOK".to_owned(), "BOOL")]).collect();
            let items: Vec<_> = names.iter().map(|(path, kind)| crate::variable_picker::Item { path, kind, chosen: path.ends_with("LIMIT") }).collect();
            let id = egui::Id::unique("preview-picker");
            crate::variable_picker::open_for_test(&ctx, id, "price");
            write("watch-search", render(&ctx, egui::vec2(700., 420.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::variable_picker::field(ui, id, 380., "", &items, "build", 1));
            }));
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut browser = crate::variable_picker::Browser { open: true, ..Default::default() };
            write("watch-browser", render(&ctx, egui::vec2(900., 640.), |ctx| {
                browser.show(ctx, "Choose variables for Watch", &items, 500, "build", 1);
            }));
            for (surface, kind) in [("scope-drop", "REAL"), ("scope-no-drop", "STRING")] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                let artifact = crate::scope::tests_artifact();
                scope.configure(Some(&artifact));
                scope.add("MAIN.SPEED", "REAL");
                let moved = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 700.))), events: vec![egui::Event::PointerMoved(egui::pos2(420., 330.))], ..Default::default() };
                let _ = procerion_ui::preview::run(&ctx, moved, |_| {});
                write(surface, render(&ctx, egui::vec2(1200., 700.), |ctx| {
                    egui::DragAndDrop::set_payload(ctx, crate::watch_trend::Signal { path: "MAIN.PUMP.PRESSURE".into(), kind: kind.into(), program: artifact.md5.clone(), target: 1 });
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                    crate::variable_drag::chip(ctx);
                }));
            }
        }
    }

    /// The surfaces new since the last screenshot round, in the dark and a light theme:
    /// `PROCERION_UI_PREVIEW=folder cargo test ui_preview -- --ignored`.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_new_surfaces() {
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let size = egui::vec2(1400., 860.);
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light-green")] {
            let write = |surface: &str, svg: String| std::fs::write(folder.join(format!("{surface}-{name}.svg")), svg).unwrap();
            // The SFC editor, with a step selected and one inside the macro step.
            for (surface, path) in [("sfc", vec![]), ("sfc-macro", vec![4_u32])] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let id = egui::Id::unique("preview-sfc");
                let selection = if path.is_empty() { 2 } else { 1 };
                ctx.data_mut(|d| {
                    d.insert_temp(id.with(("sfc-selection", path.clone())), Some(crate::sfc_ui::Selection::Step(selection)));
                    d.insert_temp(id.with("sfc-path"), path.clone());
                });
                let mut chart = crate::sfc_ui::sample_chart();
                write(surface, render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| crate::sfc_ui::show(ui, &mut chart, crate::sfc_ui::SAMPLE_DECLARATIONS, true, id));
                }));
            }
            // The scope with two and a half seconds of a ramp, a sine and a BOOL, and both cursors.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(500));
            scope.set_cursors_for_test(0.5, 2.25);
            write("scope", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // A measuring instrument beside the PLC's channels, and its settings (0.999.371).
            for (name, settings) in [("scope-instrument", false), ("scope-instrument-settings", true)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.configure(Some(&crate::scope::tests_artifact()));
                scope.add("MAIN.SPEED", "REAL");
                scope.joined_preview_for_test();
                if settings {
                    scope.instrument_settings_for_test();
                }
                write(name, render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
                }));
            }
            // A triggered window: T at the trigger and on the level.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.trigger_for_test();
            write("scope-trigger", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The black box panel beside the scope.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.black_box_for_test();
            write("scope-blackbox", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.205: a channel in ppm with a median, the raw curve faint behind it.
            {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.smoothed_for_test();
                write("scope-smoothed", render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["POU_MPBUS".into()], true, false));
                }));
            }
            // 0.999.362: repeated writes and a TIME beside the curves of a loop.
            {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.busy_for_test();
                write("scope-writes", render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                }));
            }
            // Phase 4: a math channel, events and a reference over time, then XY and FFT.
            for (name, mode) in [("scope-math", crate::scope::ViewMode::Time), ("scope-xy", crate::scope::ViewMode::Xy), ("scope-fft", crate::scope::ViewMode::Fft)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.configure(Some(&crate::scope::tests_artifact()));
                for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                    scope.add(path, kind);
                }
                scope.feed_for_test(crate::scope::tests_block(400));
                scope.phase_four_for_test(mode);
                write(name, render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
                }));
            }
            // Power per harmonic in the FFT view (0.999.155).
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "REAL"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.harmonics_for_test();
            write("scope-harmonics", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.158: the same as bars.
            scope.fft_bars_for_test();
            write("scope-harmonic-bars", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // Three-phase power (0.999.157).
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "REAL"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.three_phase_for_test();
            write("scope-three-phase", render(&ctx, egui::vec2(1400., 1000.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // Expression channels (0.999.148): a BOOL lane from a comparison and the editor.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.expressions_for_test();
            write("scope-expr", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The spectrogram (0.999.150): a sweep with a steady tone under it.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(2000));
            scope.spectrogram_for_test();
            write("scope-spectrogram", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.153: a logarithmic axis zoomed to 20–100 Hz.
            scope.spectrogram_log_for_test();
            write("scope-spectrogram-log", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The PLC services card, set up here.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut settings = Some(crate::plc_services::Settings::default());
            write("plc-services", render(&ctx, egui::vec2(900., 760.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::plc_services::show(ui, &mut settings, "192.168.10.90", "https"));
            }));
            // Object-oriented ST (0.999.168): a function block with a method and a property, and
            // an interface with a method, and a class with a method (0.999.181), in the tree; the last
            // method open.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut oop = studio();
            let owner = oop.active_device;
            for (object, kind) in [("Motor", crate::objects::Kind::FunctionBlock), ("I_Run", crate::objects::Kind::Interface), ("Square", crate::objects::Kind::Class)] {
                oop.add_object(crate::objects::Request { owner, name: object.into(), kind, language: crate::objects::Language::St, return_type: "BOOL".into() }).unwrap();
            }
            oop.add_member(owner, "I_Run", crate::objects::Kind::Method, "Run", "INT").unwrap();
            oop.add_member(owner, "Motor", crate::objects::Kind::Property, "Speed", "REAL").unwrap();
            oop.add_member(owner, "Motor", crate::objects::Kind::Method, "Run", "INT").unwrap();
            oop.add_member(owner, "Square", crate::objects::Kind::Method, "Area", "REAL").unwrap();
            write("oop-tree", render(&ctx, size, |ctx| oop.dock(ctx, None)));
            // The Diagnostics and Devices workspaces with a project.
            for (surface, workspace) in [("diagnostics", crate::dock_layout::Workspace::Diagnostics), ("devices", crate::dock_layout::Workspace::Devices)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut studio = studio();
                studio.layouts.use_workspace(workspace);
                studio.flags_from_layout();
                write(surface, render(&ctx, size, |ctx| studio.dock(ctx, None)));
            }
        }
    }

    /// The visual review (12.12.2026): every tab of the home brewery template in a dark and a
    /// light theme and all four languages, at 1200 × 800 and 960 × 640:
    /// `PROCERION_UI_PREVIEW=folder cargo test review_every_tab -- --ignored`. Only the tabs
    /// named in `PROCERION_UI_TABS` (comma-separated labels below) when it is set.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn review_every_tab() {
        use crate::Tab;
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let only: Option<Vec<String>> = std::env::var("PROCERION_UI_TABS").ok().map(|t| t.split(',').map(|s| s.trim().to_owned()).collect());
        let languages: Vec<String> = std::env::var("PROCERION_UI_LANGUAGES").map(|t| t.split(',').map(|s| s.trim().to_owned()).collect()).unwrap_or_else(|_| ["en", "nb", "de", "fr"].map(String::from).to_vec());
        let tabs: Vec<(&str, Tab)> = vec![
            ("main", Tab::Main),
            ("object", Tab::Object(1)),
            ("project-info", Tab::ProjectInfo),
            ("visu", Tab::Visu(0)),
            ("libraries", Tab::Libraries),
            ("tasks", Tab::Tasks),
            ("io", Tab::Io),
            ("io-empty", Tab::Io),
            ("io-setup", Tab::Io),
            ("connection", Tab::Connection),
            ("knx", Tab::Knx),
            ("device-view", Tab::DeviceView),
            ("scope", Tab::Scope),
            ("symbols", Tab::Symbols),
            ("recipes", Tab::Recipes(0)),
            ("alarms", Tab::Alarms),
            ("data-sources", Tab::DataSources),
        ];
        for language in &languages {
            assert!(procerion_i18n::set_code(language));
            for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Red, "light")] {
                for (size, size_name) in [(egui::vec2(1200., 800.), "1200"), (egui::vec2(960., 640.), "960")] {
                    for (name, tab) in &tabs {
                        if only.as_ref().is_some_and(|o| !o.iter().any(|t| t == name)) {
                            continue;
                        }
                        let ctx = egui::Context::default();
                        crate::theme::set_for_test(&ctx, theme);
                        let mut studio = crate::template_brewing::studio();
                        let device = studio.instances.first().map(|d| d.id);
                        studio.select_device(device);
                        if matches!(tab, Tab::Symbols) {
                            studio.begin_symbol_configuration(device);
                        }
                        if matches!(*name, "io" | "io-setup") {
                            io_configuration(&mut studio, *name == "io-setup");
                        }
                        studio.open(*tab);
                        // As the window does on its first frame.
                        studio.layouts.set_width(size.x);
                        // The coupler's channels lie far down the page.
                        let size = if matches!(*name, "io" | "io-setup") { egui::vec2(size.x, 1900.) } else { size };
                        let svg = render(&ctx, size, |ctx| studio.dock(ctx, None));
                        std::fs::write(folder.join(format!("{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                    }
                }
            }
        }
        procerion_i18n::set_code("en");
    }

    /// A coupler with three modules, its runtime connection and a data source beside it.
    fn io_configuration(studio: &mut crate::Studio, setup: bool) {
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.name = "Pump room".into();
        coupler.endpoint = "192.168.10.225:502".into();
        for (slot, model, output) in [(1, "750-430", false), (2, "750-530", true), (3, "750-455", false)] {
            let channels = (1..=2)
                .map(|n| {
                    let mut channel = crate::io_mapping::Channel::new(n);
                    channel.name = format!("{}{n}", if output { "DO" } else { "DI" });
                    channel.address = if output { 511 + n } else { n - 1 };
                    if output {
                        channel.direction = crate::io_mapping::Direction::Output;
                        channel.function = 1;
                    }
                    channel
                })
                .collect();
            coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(), slot, model: model.into(), version: "1".into(), source_hash: "a".repeat(64), channels });
        }
        let device = &mut studio.instances[0];
        let owner = device.id;
        device.remote_io.push(coupler);
        device.runtime.runtime_io = Some(crate::runtime_io::tests::config());
        studio.io_module_selection.insert((owner, 1), 2);
        if setup {
            studio.wago_scanners.entry((owner, 1)).or_default().view = 2;
        }
    }

    /// The parameter windows of a WAGO 750-375 from the real catalog (a checkout of
    /// procerion-devices in `PROCERION_DEVICE_CATALOG`): a 750-455's channel settings and the
    /// coupler's own. `PROCERION_UI_PREVIEW=folder`.
    #[test]
    #[ignore = "needs PROCERION_DEVICE_CATALOG, PROCERION_GSDML (WAGO 750/753) and PROCERION_UI_PREVIEW"]
    fn write_previews_of_profinet_parameters() {
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let directory = std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let catalog = crate::own_devices::with_makers_gsdml(std::path::Path::new(&directory));
        crate::device_catalog::set_active(Some(catalog));
        let mut studio = studio();
        let device = studio.instances[0].id;
        let mut pn = crate::io_topology::Coupler::wago(5);
        pn.definition = crate::io_topology::definition_for("wago", "750-375");
        pn.protocol = "profinet".into();
        pn.bus = "wago-kbus".into();
        pn.name = "Lab 375".into();
        pn.input_offset = 1000;
        pn.output_offset = 1000;
        for (slot, model) in [(1, "750-430"), (2, "750-455"), (3, "750-530")] {
            let mut module = crate::io_topology::Module {
                slot,
                model: model.into(),
                version: String::new(),
                source_hash: String::new(),
                submodule: String::new(),
                channels: Vec::new(),
                parameters: Vec::new(),
            };
            if slot == 2 {
                let tables = crate::device_view::packing(Some(&pn)).unwrap();
                let records = crate::profinet_parameters::module_records(&tables, model, "");
                assert!(!records.is_empty(), "the 750-455 has its channel settings");
                let field = &records[0].fields[0];
                crate::profinet_parameters::set(&mut module.parameters, &records[0], field, 1 - field.default);
            }
            pn.modules.push(module);
        }
        studio.instances[0].remote_io.push(pn);
        let station = crate::device_view::Station::Coupler(5);
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light-green")] {
            for (slot, surface) in [(2_u16, "profinet-parameters"), (0, "profinet-coupler-parameters")] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                studio.device_view.parameters = Some((device, station, slot));
                let svg = render(&ctx, egui::vec2(900., 760.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |_| {});
                    studio.device_view_parameters(ctx, 0, station);
                });
                std::fs::write(folder.join(format!("{surface}-{name}.svg")), svg).unwrap();
            }
        }
    }

    /// Visual review, round 2: the FBD, Ladder and SFC editors in their panes, the Add object and
    /// Add device dialogs, and the users and certificates cards of a connected runtime, in each
    /// language (`PROCERION_UI_LANGUAGES`), dark and light, at 1200 and 960 px. Only the
    /// surfaces in `PROCERION_UI_TABS` when set (fbd, ladder, sfc, add-object, add-device,
    /// cards). The start window and the Versions window have their own previews.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn review_round_two() {
        use crate::Tab;
        use plc_runtime_client::certificate::{CertificateList, ControlCertificate, PresentedCertificate, StoredCertificate};
        use plc_runtime_client::users::{Level, Login, Source, UserInfo, UserList};
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let only: Option<Vec<String>> = std::env::var("PROCERION_UI_TABS").ok().map(|t| t.split(',').map(|s| s.trim().to_owned()).collect());
        let wanted = |name: &str| only.as_ref().is_none_or(|o| o.iter().any(|t| t == name));
        let open = |mut studio: crate::Studio, name: &str| {
            let index = studio.objects.iter().position(|o| o.name == name).unwrap();
            studio.open(Tab::Object(index));
            studio
        };
        let ladder = || {
            let mut studio = crate::template_brewing::studio();
            let owner = studio.instances.first().map(|d| d.id);
            let mut add = crate::objects::Object::new(owner, "FB_Add".into(), crate::objects::Kind::FunctionBlock, crate::objects::Language::St, "");
            add.source = crate::ladder::tests::ADD_BLOCK.into();
            let mut plant = crate::objects::Object::new(owner, "PlantFb".into(), crate::objects::Kind::FunctionBlock, crate::objects::Language::St, "");
            plant.source = "FUNCTION_BLOCK PlantFb\nVAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR\nLamp := Start;\nEND_FUNCTION_BLOCK\n".into();
            let mut program = crate::objects::Object::new(owner, "Blocks".into(), crate::objects::Kind::Program, crate::objects::Language::Ld, "");
            let mut doc = crate::ladder::tests::block_document();
            doc.rungs.push(crate::ladder::tests::chain_rung());
            doc.raise_schema();
            program.ladder = doc;
            program.declarations = crate::ladder::tests::CHAIN_DECLARATIONS.into();
            studio.objects.extend([add, plant, program]);
            open(studio, "Blocks")
        };
        let user = |name: &str, level: Level, has_pin: bool| UserInfo { name: name.into(), level, disabled: false, has_pin };
        let users = serde_json::to_value(UserList {
            you: Login { name: "admin".into(), level: Level::Admin, source: Source::Device },
            device: vec![user("admin", Level::Admin, false)],
            users: vec![user("engineer", Level::Engineer, false), user("operator-1", Level::Operator, true), user("viewer", Level::Viewer, false)],
        })
        .unwrap();
        let presented = |subject: &str, issuer: &str, ca: bool, not_after: &str| PresentedCertificate {
            pem: "-----BEGIN CERTIFICATE-----\n".into(),
            subject: subject.into(),
            issuer: issuer.into(),
            not_before: "2026-12-01".into(),
            not_after: not_after.into(),
            ca,
            sha256: "3F:A9:12:7C:44:0B:9E:21:5D:C8:73:AA:10:6E:F2:4B:91:0D:3C:57:E8:22:B6:4F:19:A0:7D:C3:5E:88:12:6B".into(),
        };
        let certificates = serde_json::to_value(CertificateList {
            control: Some(ControlCertificate {
                chain: vec![presented("plc-1", "Procerion PLC CA plc-1", false, "2036-12-01"), presented("Procerion PLC CA plc-1", "Procerion PLC CA plc-1", true, "2036-12-01")],
                hosts: vec!["plc-1".into(), "192.168.10.90".into()],
                days_left: 3640,
                own_authority: true,
            }),
            request: None,
            trusted: vec![StoredCertificate { certificate: presented("SCADA client", "SCADA client", false, "2028-06-30"), days_left: 566 }],
            rejected: vec![StoredCertificate { certificate: presented("UaExpert@laptop", "UaExpert@laptop", false, "2031-03-14"), days_left: 1554 }],
            issuers: vec![],
        })
        .unwrap();
        let mut capabilities = plc_runtime_client::Capabilities { status: true, start_stop: true, deploy: true, debug: true, users: true, certificates: true, pins: true, ..Default::default() };
        capabilities.variables.read = true;
        let mut snapshot = plc_runtime_client::Snapshot::new("procerion-runtime 0.76.0", plc_runtime_client::RunState::Running, capabilities);
        snapshot.login = Some(Login { name: "admin".into(), level: Level::Admin, source: Source::Device });
        for language in languages() {
            assert!(procerion_i18n::set_code(&language));
            for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Red, "light")] {
                for (size, size_name) in [(egui::vec2(1200., 800.), "1200"), (egui::vec2(960., 640.), "960")] {
                    let write = |name: &str, mut studio: crate::Studio, dialog: &mut dyn FnMut(&mut crate::Studio, &egui::Context)| {
                        if !wanted(name) {
                            return;
                        }
                        let ctx = egui::Context::default();
                        crate::theme::set_for_test(&ctx, theme);
                        studio.layouts.set_width(size.x);
                        // The cards lie far down the connection page.
                        let size = if name == "cards" { egui::vec2(size.x, 1800.) } else { size };
                        let svg = render(&ctx, size, |ctx| {
                            studio.dock(ctx, None);
                            dialog(&mut studio, ctx);
                        });
                        std::fs::write(folder.join(format!("{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                    };
                    let mut nothing = |_: &mut crate::Studio, _: &egui::Context| {};
                    if wanted("fbd") {
                        write("fbd", open(crate::template_ventilation::studio(), "Ahu"), &mut nothing);
                    }
                    if wanted("sfc") {
                        write("sfc", open(crate::template_brewing_sfc::studio(), "FB_Brewday"), &mut nothing);
                    }
                    if wanted("ladder") {
                        write("ladder", ladder(), &mut nothing);
                    }
                    if wanted("add-object") {
                        let mut studio = crate::template_brewing::studio();
                        let owner = studio.instances.first().map(|d| d.id);
                        studio.object_picker.begin(owner, crate::objects::Kind::FunctionBlock);
                        write("add-object", studio, &mut |studio, ctx| {
                            let caps = studio.editor_capabilities(owner);
                            let names = studio.object_names(owner);
                            let _ = studio.object_picker.show(ctx, &caps, &names);
                        });
                    }
                    // A dialog of each kind: something to delete, three answers, and one that asks to save.
                    if wanted("dialog-delete") {
                        let mut studio = crate::template_brewing::studio();
                        let device = studio.instances[0].id;
                        studio.trace_dialogs.ask_to_remove(device, 0);
                        write("dialog-delete", studio, &mut |studio, ctx| studio.trace_dialog_windows(ctx));
                    }
                    if wanted("dialog-exit") {
                        let mut studio = crate::template_brewing::studio();
                        studio.pending_exit = true;
                        write("dialog-exit", studio, &mut |studio, ctx| studio.exit_dialog(ctx));
                    }
                    if wanted("dialog-online") {
                        let pending = crate::online_change::Pending { artifact: crate::scope::tests_artifact(), preview: None };
                        write("dialog-online", crate::template_brewing::studio(), &mut |_, ctx| {
                            let _ = crate::online_change::window(ctx, &pending);
                        });
                    }
                    if wanted("extensions") {
                        let shipped = plc_catalog::RuntimeCatalog::discover(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
                        // Some installed, some only in the catalog, one with a newer version there.
                        let offers = shipped.packages.iter().map(|p| {
                            let mut offer = plc_catalog::store::Offer::new(p, &plc_catalog::store::Info::of(p), "https://example.org/x.zip", &[0; 4_200_000]);
                            if p.id == "org.procerion.power" {
                                offer.version = "0.9.0".into();
                            }
                            offer
                        });
                        let offers: Vec<_> = offers.collect();
                        for (name, shown) in [("extensions", None), ("extension", Some("org.procerion.power"))] {
                            let mut studio = crate::template_brewing::studio();
                            studio.runtimes = plc_catalog::RuntimeCatalog { packages: shipped.packages.clone(), warnings: Vec::new() };
                            studio.runtimes.packages.retain(|p| !["homekit", "hvac", "openecraft", "eagle"].iter().any(|n| p.id.ends_with(n)));
                            studio.extensions = crate::extension_store::Store::with_offers(offers.clone());
                            if let Some(id) = shown {
                                studio.extensions.show_for_test(id);
                            }
                            studio.open(Tab::Runtimes);
                            let ctx = egui::Context::default();
                            crate::theme::set_for_test(&ctx, theme);
                            studio.layouts.set_width(size.x);
                            let svg = render(&ctx, size, |ctx| studio.dock(ctx, None));
                            std::fs::write(folder.join(format!("{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                        }
                    }
                    if wanted("preferences") {
                        for page in crate::preferences::Page::ALL {
                            let mut studio = crate::template_brewing::studio();
                            studio.preferences.open(page);
                            let ctx = egui::Context::default();
                            crate::theme::set_for_test(&ctx, theme);
                            studio.layouts.set_width(size.x);
                            let svg = render(&ctx, size, |ctx| {
                                studio.dock(ctx, None);
                                studio.preferences_window(ctx);
                            });
                            std::fs::write(folder.join(format!("preferences-{page:?}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                        }
                    }
                    if wanted("add-device") {
                        let mut studio = crate::template_brewing::studio();
                        studio.runtimes = plc_catalog::RuntimeCatalog::discover(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
                        studio.begin_add_device();
                        write("add-device", studio, &mut |studio, ctx| {
                            let models = studio.runtimes.models();
                            let _ = studio.picker.show(ctx, &models, &[], "Brewery");
                        });
                    }
                    if wanted("cards") {
                        let mut studio = crate::template_brewing::studio();
                        let device = studio.instances.first().map(|d| d.id);
                        studio.select_device(device);
                        studio.instances[0].runtime.show_cards_for_test(snapshot.clone(), users.clone(), certificates.clone());
                        studio.open(Tab::Connection);
                        write("cards", studio, &mut nothing);
                    }
                }
            }
        }
        procerion_i18n::set_code("en");
    }
}
