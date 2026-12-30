//! The example projects made through the MCP server (Studio 0.999.379): `src/make.mjs` in the
//! template's folder makes the project file and the recordings from the sources beside it. Here a
//! test keeps the two in step, and another draws the HMI, the diagrams and the scope's views.
use super::*;
use crate::headless::Session;
use crate::Studio;
use std::path::PathBuf;

struct Example {
    folder: &'static str,
    project: &'static str,
    /// When the demonstration shows the most, for the picture of the HMI.
    at_s: f64,
    /// The tasks a recording can follow.
    tasks: [&'static str; 2],
}

const EXAMPLES: [Example; 6] = [
    Example {
        folder: "16-power-quality",
        project: "PowerQuality.procerion",
        at_s: 58.,
        tasks: ["Fast", "Slow"],
    },
    Example {
        folder: "17-demand-ventilation",
        project: "DemandVentilation.procerion",
        at_s: 390.,
        tasks: ["Control", "Supervision"],
    },
    Example {
        folder: "18-hydronic-heating",
        project: "HydronicHeating.procerion",
        at_s: 800.,
        tasks: ["Control", "Supervision"],
    },
    Example {
        folder: "19-bottling-line",
        project: "BottlingLine.procerion",
        at_s: 126.,
        tasks: ["Control", "Supervision"],
    },
    Example {
        folder: "20-traffic-lights",
        project: "TrafficLights.procerion",
        at_s: 250.,
        tasks: ["Control", "Supervision"],
    },
    Example {
        folder: "21-model-railway",
        project: "ModelRailway.procerion",
        at_s: 74.,
        tasks: ["Control", "Supervision"],
    },
];

impl Example {
    fn path(&self, name: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../templates"))
            .join(self.folder)
            .join(name)
    }

    fn text(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .replace("\r\n", "\n")
    }

    fn recordings(&self) -> Vec<PathBuf> {
        let folder = std::fs::read_dir(self.path("recordings")).unwrap();
        let mut all: Vec<_> = folder.map(|f| f.unwrap().path()).collect();
        all.sort();
        all
    }

    fn open(&self) -> Session {
        let mut studio = Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let path = self.path(self.project);
        assert!(studio.load_project(&path), "{}", studio.project_message);
        Session::for_test(studio, &path)
    }
}

/// Every source is in the project as it stands in the folder, and nothing else is.
#[test]
fn the_example_projects_are_in_step_with_their_sources() {
    for example in &EXAMPLES {
        let session = example.open();
        let studio = &session.studio;
        let mut seen = 1;
        assert_eq!(studio.source.trim(), example.text("src/Main.st").trim());
        // What a library brought is not a source of the example.
        for object in studio.objects.iter().filter(|o| o.library.is_none()) {
            seen += 1;
            let file = format!("src/{}.st", object.name);
            if object.language == objects::Language::St {
                assert_eq!(
                    object.source.trim(),
                    example.text(&file).trim(),
                    "{file}: run src/make.mjs"
                );
            } else {
                let file = format!("src/{}.json", object.name.to_lowercase());
                let diagram: serde_json::Value =
                    serde_json::from_str(&example.text(&file)).unwrap();
                let declarations = diagram["declarations"].as_str().unwrap();
                assert_eq!(
                    object.declarations.trim(),
                    declarations.trim(),
                    "{file}: run src/make.mjs"
                );
            }
        }
        let files = std::fs::read_dir(example.path("src")).unwrap();
        let sources = files.filter(|f| {
            f.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|e| e != "mjs")
        });
        assert_eq!(sources.count(), seen);
    }
}

/// The recordings are read by the scope, and the project's traces and views name what they hold.
#[test]
fn the_example_recordings_open_in_the_scope() {
    for example in &EXAMPLES {
        for file in example.recordings() {
            let mut scope = crate::scope::Scope::default();
            scope
                .open_text(&std::fs::read_to_string(&file).unwrap())
                .unwrap();
            let (times, channels) = scope.columns();
            assert!(
                times.len() > 1000 && channels.len() >= 8,
                "{}",
                file.display()
            );
        }
    }
}

/// Pictures of the HMI's pages with the values of a simulation, of the diagrams, and of each scope
/// view with each recording that has its channels: PROCERION_UI_PREVIEW, and the tools of a build as
/// for the agent tests. PROCERION_EXAMPLE is the folder of one of them.
#[test]
#[ignore = "needs the build tools and the built packages of the analyses"]
fn write_previews_of_the_example_projects() {
    let Some(folder) = crate::ui_preview::folder() else {
        return;
    };
    crate::i18n::tr("Lagre");
    // The language service, which reads the blocks the diagrams call, is found from the repository.
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let only = std::env::var("PROCERION_EXAMPLE").ok();
    let tasks = |example: &Example| example.tasks.map(String::from);
    for example in &EXAMPLES {
        if only.as_ref().is_some_and(|o| o != example.folder) {
            continue;
        }
        let mut session = example.open();
        let all = session.simulate(None, &serde_json::json!({ "duration_s": 0.1 }), None);
        let designs: Vec<_> = session.studio.visualization_list().to_vec();
        assert!(session.built.is_some(), "{all:?}");
        let built: Vec<(String, String)> = session.built.clone().unwrap();
        let mut values = serde_json::Map::new();
        for visualization in &designs {
            let design = &visualization.design;
            let mut paths: Vec<String> = design
                .widgets
                .iter()
                .map(|w| w.preset.binding.clone())
                .collect();
            paths.extend(
                design
                    .widgets
                    .iter()
                    .flat_map(|w| w.preset.rows.iter().map(|r| r.binding.clone())),
            );
            paths.extend(design.widgets.iter().map(|w| w.visible_when.clone()));
            paths.retain(|p| built.iter().any(|(b, _)| b.eq_ignore_ascii_case(p)));
            paths.sort();
            paths.dedup();
            let (numbers, states): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| {
                built
                    .iter()
                    .any(|(b, k)| b.eq_ignore_ascii_case(p) && !k.starts_with("STRING"))
            });
            for some in numbers.chunks(60) {
                let answer = session
                    .simulate(None, &serde_json::json!({ "duration_s": example.at_s, "record": some, "sample_ms": 100 }), None)
                    .unwrap();
                for (path, one) in some.iter().zip(answer["variables"].as_array().unwrap()) {
                    let time = built
                        .iter()
                        .any(|(b, k)| b.eq_ignore_ascii_case(path) && k == "TIME");
                    let bit = built
                        .iter()
                        .any(|(b, k)| b.eq_ignore_ascii_case(path) && k == "BOOL");
                    let last = one["last"].to_string();
                    let shown = match (time, bit) {
                        (true, _) => format!("T#{last}ms"),
                        (_, true) => if one["last"].as_f64() == Some(0.) || one["last"] == false {
                            "FALSE"
                        } else {
                            "TRUE"
                        }
                        .to_owned(),
                        _ => last,
                    };
                    values.insert(path.clone(), shown.into());
                }
            }
            let answer = session
                .simulate(
                    None,
                    &serde_json::json!({ "duration_s": example.at_s, "watch": states }),
                    None,
                )
                .unwrap();
            for (path, one) in answer["changes"].as_object().unwrap() {
                let last = &one["at"].as_array().unwrap().last().unwrap()[1];
                let shown = last
                    .as_str()
                    .map_or_else(|| last.to_string().to_uppercase(), str::to_owned);
                let named = states
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case(path))
                    .unwrap();
                values.insert(named.clone(), shown.into());
            }
            let signals =
                plc_studio::visu_signals::parse_signals(values.clone().into_iter().collect())
                    .unwrap();
            let live = plc_studio::visu_signals::LiveSignals(&signals);
            let mut panels: Vec<&str> = design
                .widgets
                .iter()
                .map(|w| w.panel.as_str())
                .filter(|p| !p.is_empty())
                .collect();
            panels.dedup();
            for panel in panels {
                let ctx = egui::Context::default();
                let size = egui::vec2(1280., 720.);
                let picture = crate::ui_preview::render(&ctx, size, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            let colors = plc_studio::visu_native::Colors::HMI;
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(egui::Pos2::ZERO, size),
                                0.,
                                colors.editor,
                            );
                            for widget in design
                                .widgets
                                .iter()
                                .filter(|w| w.visible_in(panel) && w.shown_with(&live))
                            {
                                let rect = egui::Rect::from_min_size(
                                    egui::pos2(widget.x as f32, widget.y as f32),
                                    egui::vec2(widget.width as f32, widget.height as f32),
                                );
                                plc_studio::visu_native::paint_widget(
                                    ui.painter(),
                                    rect,
                                    widget,
                                    false,
                                    1.,
                                    colors,
                                    &live,
                                    panel,
                                );
                            }
                        });
                });
                std::fs::write(
                    folder.join(format!("{}-hmi-{panel}.svg", example.folder)),
                    picture,
                )
                .unwrap();
            }
        }
        for index in 0..session.studio.objects.len() {
            let object = &mut session.studio.objects[index];
            if object.language == objects::Language::St {
                continue;
            }
            let ctx = egui::Context::default();
            let picture = crate::ui_preview::render(&ctx, egui::vec2(1500., 1500.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    object.show(ui, &objects::offline_capabilities());
                });
            });
            std::fs::write(
                folder.join(format!("{}-{}.svg", example.folder, object.name)),
                picture,
            )
            .unwrap();
        }
        let views = session.studio.current_runtime().scope.boards.views.clone();
        for file in example.recordings() {
            let text = std::fs::read_to_string(&file).unwrap();
            for index in 0..views.len() {
                let ctx = egui::Context::default();
                let mut scope = crate::scope::Scope::default();
                scope.boards.views = views.clone();
                scope.open_text(&text).unwrap();
                scope.boards.active = Some(index);
                let (_, channels) = scope.columns();
                let has = |path: &String| channels.iter().any(|c| c.0.eq_ignore_ascii_case(path));
                let analyses = &views[index].analyses;
                if !analyses.iter().all(|a| a.inputs.values().all(has)) {
                    continue;
                }
                let mut picture = String::new();
                // The analyses run in their own process and answer a little later.
                for _ in 0..12 {
                    picture = crate::ui_preview::render(&ctx, egui::vec2(1500., 900.), |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| scope.show(ui, &tasks(example), true, false));
                    });
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                let name = file.file_stem().unwrap().to_string_lossy().into_owned();
                std::fs::write(
                    folder.join(format!("{}-scope-{name}-{index}.svg", example.folder)),
                    picture,
                )
                .unwrap();
            }
        }
    }
}
