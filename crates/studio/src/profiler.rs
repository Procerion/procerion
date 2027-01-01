//! The profiler (Studio 0.999.335, runtime v0.90.0): what each POU of the program costs on
//! the PLC. With the profiler on, the build source ends with [`LINE`]; the rewrite before
//! STruC++ then puts a guard first in every PROGRAM, FUNCTION_BLOCK, FUNCTION and METHOD, and the
//! runtime offers the figures as read-only variables `PROCERION_PROFILE.<POU>.<FIELD>`
//! (crates/procerion-runtime/src/profile.rs). Studio reads them about once a second while the
//! window is open; Watch and the scope read them as any other variable.

use crate::i18n::{format, tr};
use eframe::egui;
use std::collections::BTreeMap;

/// The line in the build source that switches the profiler on.
pub const LINE: &str = "// procerion:profile";
/// The first part of every profiler path.
pub const PREFIX: &str = "PROCERION_PROFILE.";
/// Writing TRUE sets the counts back to 0.
pub const RESET: &str = "PROCERION_PROFILE.RESET";
/// The field the scope records: the latest run's time.
pub const SCOPE_FIELD: &str = "LAST_US";

/// Whether `path` is one of the profiler's figures (not the reset).
pub fn is_figure(path: &str) -> bool {
    path.len() > PREFIX.len()
        && path[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)
        && !path.eq_ignore_ascii_case(RESET)
}

/// One POU's figures. Times in µs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// As written in the paths: `FB_PI`, `MOTOR.START` for a method.
    pub name: String,
    pub calls: u64,
    /// In the latest run of a task that called it.
    pub last_calls: u64,
    pub last_us: f64,
    pub last_self_us: f64,
    pub avg_us: f64,
    pub avg_self_us: f64,
    pub max_us: f64,
}

impl Row {
    /// The path of one of its figures.
    pub fn path(&self, field: &str) -> String {
        format!("{PREFIX}{}.{field}", self.name)
    }
}

/// The POUs measured, from the paths of the build: each has a `.CALLS`.
pub fn names<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut list: Vec<String> = paths
        .into_iter()
        .filter(|path| is_figure(path))
        .filter_map(|path| {
            path[PREFIX.len()..]
                .strip_suffix(".CALLS")
                .map(str::to_owned)
        })
        .collect();
    list.sort();
    list.dedup();
    list
}

/// The rows of `names` from the values read (path → text).
pub fn rows(names: &[String], values: &BTreeMap<String, String>) -> Vec<Row> {
    names
        .iter()
        .map(|name| {
            let value = |field: &str| {
                values
                    .get(&format!("{PREFIX}{name}.{field}"))
                    .and_then(|text| text.trim().parse::<f64>().ok())
                    .unwrap_or(0.0)
            };
            Row {
                name: name.clone(),
                calls: value("CALLS") as u64,
                last_calls: value("LAST_CALLS") as u64,
                last_us: value("LAST_US"),
                last_self_us: value("LAST_SELF_US"),
                avg_us: value("AVG_US"),
                avg_self_us: value("AVG_SELF_US"),
                max_us: value("MAX_US"),
            }
        })
        .collect()
}

/// How the table is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// Own time of the latest run, most first.
    #[default]
    OwnTime,
    Time,
    Longest,
    Calls,
    Name,
}

impl Order {
    const ALL: [Order; 5] = [
        Order::OwnTime,
        Order::Time,
        Order::Longest,
        Order::Calls,
        Order::Name,
    ];
    fn label(self) -> &'static str {
        match self {
            Order::OwnTime => "Own time",
            Order::Time => "Time with calls",
            Order::Longest => "Longest call",
            Order::Calls => "Calls",
            Order::Name => "Name",
        }
    }
}

/// `rows` in the order chosen.
pub fn sorted(mut rows: Vec<Row>, order: Order) -> Vec<Row> {
    let by = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal);
    rows.sort_by(|a, b| {
        match order {
            Order::OwnTime => by(a.last_self_us, b.last_self_us),
            Order::Time => by(a.last_us, b.last_us),
            Order::Longest => by(a.max_us, b.max_us),
            Order::Calls => b.calls.cmp(&a.calls),
            Order::Name => a.name.cmp(&b.name),
        }
        .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

/// The share of each row's own time in the sum of them (0–1): all POUs' own times together
/// are the time the tasks spent in the program.
pub fn shares(rows: &[Row]) -> Vec<f64> {
    let total: f64 = rows.iter().map(|r| r.last_self_us.max(0.0)).sum();
    rows.iter()
        .map(|r| {
            if total > 0.0 {
                r.last_self_us.max(0.0) / total
            } else {
                0.0
            }
        })
        .collect()
}

/// The table as tab-separated text, for a spreadsheet.
pub fn tsv(rows: &[Row]) -> String {
    let mut text = String::from(
        "POU\tOwn time (µs)\tTime (µs)\tCalls in the run\tMean (µs)\tMean own (µs)\tLongest (µs)\tCalls\n",
    );
    for row in rows {
        text.push_str(&format!(
            "{}\t{:.2}\t{:.2}\t{}\t{:.2}\t{:.2}\t{:.2}\t{}\n",
            row.name,
            row.last_self_us,
            row.last_us,
            row.last_calls,
            row.avg_us,
            row.avg_self_us,
            row.max_us,
            row.calls
        ));
    }
    text
}

/// A time in µs with a sensible number of decimals.
fn micros(us: f64) -> String {
    if us >= 1000.0 {
        format!("{us:.0}")
    } else if us >= 10.0 {
        format!("{us:.1}")
    } else {
        format!("{us:.2}")
    }
}

/// How often the figures are read while the window is open.
const EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// The window's state.
#[derive(Default)]
pub struct View {
    pub open: bool,
    order: Order,
    paused: bool,
    asked: Option<std::time::Instant>,
    values: BTreeMap<String, String>,
    error: Option<String>,
    read_at: Option<std::time::Instant>,
    message: Option<String>,
}

impl crate::Studio {
    pub(crate) fn profiler_window(&mut self, ctx: &egui::Context) {
        if !self.profiler.open {
            return;
        }
        // The figures read in the background.
        if let Some(result) = self.current_runtime_mut().take_profile_result() {
            match result {
                Ok(values) => {
                    self.profiler.values = values;
                    self.profiler.error = None;
                    self.profiler.read_at = Some(std::time::Instant::now());
                }
                Err(error) => self.profiler.error = Some(error),
            }
        }
        let due = self.profiler.asked.is_none_or(|at| at.elapsed() >= EVERY);
        if !self.profiler.paused && due && self.current_runtime_mut().profile_read() {
            self.profiler.asked = Some(std::time::Instant::now());
        }
        if !self.profiler.paused {
            ctx.request_repaint_after(EVERY);
        }
        let mut open = true;
        egui::Window::new(tr("Profiler"))
            .id(egui::Id::unique("profiler-window"))
            .open(&mut open)
            .default_size([820.0, 480.0])
            .resizable(true)
            .show(ctx, |ui| self.profiler_ui(ui));
        self.profiler.open = open;
    }

    fn profiler_ui(&mut self, ui: &mut egui::Ui) {
        let runtime = self.current_runtime_mut();
        let mut on = runtime.profile;
        if ui
            .checkbox(&mut on, tr("Measure the time of each POU in the program"))
            .on_hover_text(tr("The next build measures every PROGRAM, FUNCTION_BLOCK, FUNCTION and METHOD. Each call costs two readings of the clock; turn it off when you are done."))
            .changed()
        {
            runtime.profile = on;
        }
        let runtime = self.current_runtime_mut();
        let variables = runtime.profile_variables();
        let connected = runtime.connected();
        let names = names(variables.iter().map(|v| v.path.as_str()));
        let state = if !on && names.is_empty() {
            Some(tr(
                "Turn the measuring on, then build and upload the program.",
            ))
        } else if names.is_empty() {
            Some(tr(
                "The latest build does not measure. Build and upload the program again.",
            ))
        } else if !connected {
            Some(tr("Connect to the runtime to see the figures."))
        } else {
            None
        };
        if let Some(state) = state {
            ui.label(state);
        }
        if !on && !names.is_empty() {
            ui.colored_label(crate::theme::warning(), tr("The measuring is off for the next build; the program on the PLC still measures."));
        }
        let rows = sorted(rows(&names, &self.profiler.values), self.profiler.order);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Read now")).clicked() && self.current_runtime_mut().profile_read() {
                self.profiler.asked = Some(std::time::Instant::now());
            }
            let mut every = !self.profiler.paused;
            if ui.checkbox(&mut every, tr("Every second")).changed() {
                self.profiler.paused = !every;
            }
            if ui
                .add_enabled(
                    connected && !names.is_empty(),
                    egui::Button::new(tr("Reset the counts")),
                )
                .on_hover_text(tr(
                    "Sets the calls, the means and the longest call back to 0 on the PLC.",
                ))
                .clicked()
            {
                self.profiler.message = Some(match self.current_runtime_mut().profile_reset() {
                    Ok(()) => tr("The counts start again from 0.").into(),
                    Err(error) => error,
                });
            }
            if ui
                .add_enabled(!rows.is_empty(), egui::Button::new(tr("Kopier tabellen")))
                .clicked()
            {
                ui.ctx().copy_text(tsv(&rows));
            }
            ui.separator();
            ui.label(tr("Order"));
            egui::ComboBox::from_id_salt("profiler-order")
                .selected_text(tr(self.profiler.order.label()))
                .show_ui(ui, |ui| {
                    for order in Order::ALL {
                        ui.selectable_value(&mut self.profiler.order, order, tr(order.label()));
                    }
                });
        });
        if let Some(error) = &self.profiler.error {
            ui.colored_label(crate::theme::error(), error);
        }
        if let Some(message) = &self.profiler.message {
            ui.label(message);
        }
        if let Some(at) = self.profiler.read_at {
            ui.weak(format(
                "Read {} s ago.",
                &[&at.elapsed().as_secs().to_string()],
            ));
        }
        if rows.is_empty() {
            return;
        }
        let shares = shares(&rows);
        let mut scope: Option<String> = None;
        let height = ui.available_height();
        crate::wide_table::scroll(ui, "profiler-scroll", height, |ui| {
            let body = egui::TextStyle::Body.resolve(ui.style());
            let width = rows
                .iter()
                .map(|r| {
                    ui.painter()
                        .layout_no_wrap(r.name.clone(), body.clone(), egui::Color32::PLACEHOLDER)
                        .size()
                        .x
                })
                .fold(60_f32, f32::max)
                .min(260.)
                .ceil();
            let mut names = crate::wide_table::Pinned::new(width);
            egui::Grid::new("profiler-table")
                .striped(true)
                .num_columns(10)
                .show(ui, |ui| {
                    names.cell(ui);
                    for head in [
                        "Share",
                        "Own time (µs)",
                        "Time (µs)",
                        "Calls in the run",
                        "Mean (µs)",
                        "Mean own (µs)",
                        "Longest (µs)",
                        "Calls",
                    ] {
                        crate::theme::column(ui, tr(head));
                    }
                    ui.label("");
                    ui.end_row();
                    for (row, share) in rows.iter().zip(&shares) {
                        names.cell(ui);
                        let bar = egui::ProgressBar::new(*share as f32)
                            .desired_width(90.0)
                            .text(format!("{:.0} %", share * 100.0));
                        ui.add(bar);
                        ui.label(micros(row.last_self_us));
                        ui.label(micros(row.last_us));
                        ui.label(row.last_calls.to_string());
                        ui.label(micros(row.avg_us));
                        ui.label(micros(row.avg_self_us));
                        ui.label(micros(row.max_us));
                        ui.label(row.calls.to_string());
                        if ui
                            .small_button(tr("Skop"))
                            .on_hover_text(tr(
                                "Records the time of each run of this POU in the scope.",
                            ))
                            .clicked()
                        {
                            scope = Some(row.path(SCOPE_FIELD));
                        }
                        ui.end_row();
                    }
                });
            names.show(ui, |ui, row| match row.checked_sub(1) {
                Some(at) => {
                    ui.add(egui::Label::new(&rows[at].name).truncate());
                }
                None => {
                    crate::theme::column(ui, "POU");
                }
            });
            ui.add_space(6.0);
            ui.weak(tr("The times are those of the latest run of a task that called the POU. Own time leaves out the calls it makes; the share is of all own times together."));
        });
        if let Some(path) = scope {
            self.current_runtime_mut().scope_add(&path, "LREAL");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures() -> BTreeMap<String, String> {
        [
            ("PROCERION_PROFILE.MAIN.CALLS", "10"),
            ("PROCERION_PROFILE.MAIN.LAST_CALLS", "1"),
            ("PROCERION_PROFILE.MAIN.LAST_US", "120.5"),
            ("PROCERION_PROFILE.MAIN.LAST_SELF_US", "20.5"),
            ("PROCERION_PROFILE.MAIN.AVG_US", "118"),
            ("PROCERION_PROFILE.MAIN.AVG_SELF_US", "19"),
            ("PROCERION_PROFILE.MAIN.MAX_US", "300"),
            ("PROCERION_PROFILE.FB_PI.CALLS", "20"),
            ("PROCERION_PROFILE.FB_PI.LAST_CALLS", "2"),
            ("PROCERION_PROFILE.FB_PI.LAST_US", "100"),
            ("PROCERION_PROFILE.FB_PI.LAST_SELF_US", "60"),
            ("PROCERION_PROFILE.FB_PI.MAX_US", "80"),
            ("PROCERION_PROFILE.FB_PI.CALC.CALLS", "2000"),
            ("PROCERION_PROFILE.FB_PI.CALC.LAST_SELF_US", "40"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    #[test]
    fn the_figures_of_the_build_become_one_row_per_pou_in_the_order_chosen() {
        let values = figures();
        let paths: Vec<&str> = values
            .keys()
            .map(String::as_str)
            .chain([RESET, "MAININSTANCE.X"])
            .collect();
        let names = names(paths);
        assert_eq!(names, ["FB_PI", "FB_PI.CALC", "MAIN"]);
        let list = rows(&names, &values);
        let main = list.iter().find(|r| r.name == "MAIN").unwrap();
        assert_eq!(
            (main.calls, main.last_calls, main.last_us, main.max_us),
            (10, 1, 120.5, 300.0)
        );
        assert_eq!(main.path(SCOPE_FIELD), "PROCERION_PROFILE.MAIN.LAST_US");

        let order = |order: Order| {
            sorted(list.clone(), order)
                .into_iter()
                .map(|r| r.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(Order::OwnTime), ["FB_PI", "FB_PI.CALC", "MAIN"]);
        assert_eq!(order(Order::Time), ["MAIN", "FB_PI", "FB_PI.CALC"]);
        assert_eq!(order(Order::Calls), ["FB_PI.CALC", "FB_PI", "MAIN"]);
        assert_eq!(order(Order::Longest), ["MAIN", "FB_PI", "FB_PI.CALC"]);

        let own = sorted(list, Order::OwnTime);
        let parts = shares(&own);
        assert!((parts.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!((parts[0] - 60.0 / 120.5).abs() < 1e-9);
        let table = tsv(&own);
        assert!(table.starts_with("POU\t"));
        assert!(table.contains("\nFB_PI\t60.00\t100.00\t2\t"), "{table}");
        assert_eq!(shares(&[Row::default()]), [0.0]);
    }

    #[test]
    fn the_choice_puts_the_line_in_the_build_and_stays_with_the_project() {
        use crate::Studio;
        let mut studio = Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry,
            })
            .unwrap();
        studio.open(crate::Tab::Main);
        studio.source =
            "PROGRAM Main\nVAR\n    X : INT;\nEND_VAR\nX := X + 1;\nEND_PROGRAM\n".into();
        assert!(!studio.configured_build_source().unwrap().contains(LINE));
        studio.instances[0].runtime.profile = true;
        assert!(studio
            .configured_build_source()
            .unwrap()
            .ends_with(&format!("{LINE}\n")));
        // The window draws without a connection and says what to do.
        studio.profiler.open = true;
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            studio.profiler_window(ctx)
        });
        assert!(studio.profiler.open);
        let text = studio.project_text().unwrap();
        assert!(text.contains("profile = true"), "{text}");
        let path = std::env::temp_dir().join(format!(
            "procerion-profile-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let mut opened = Studio::new();
        opened.runtimes = std::mem::take(&mut studio.runtimes);
        assert!(opened.load_project(&path), "{}", opened.project_message);
        let _ = std::fs::remove_file(&path);
        assert!(opened.instances[0].runtime.profile);
    }

    #[test]
    fn only_the_profilers_paths_are_figures() {
        assert!(is_figure("PROCERION_PROFILE.MAIN.CALLS"));
        assert!(is_figure("procerion_profile.main.calls"));
        assert!(!is_figure(RESET));
        assert!(!is_figure("MAININSTANCE.PROCERION_PROFILE"));
        assert_eq!(micros(1234.6), "1235");
        assert_eq!(micros(12.34), "12.3");
        assert_eq!(micros(1.234), "1.23");
    }
}
