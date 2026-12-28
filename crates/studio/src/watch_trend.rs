use eframe::egui;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Instant,
};
type Sample = (Instant, Option<f64>, Option<String>);
struct Line {
    path: String,
    kind: String,
    points: VecDeque<Sample>,
}
#[derive(Clone)]
pub struct Signal {
    pub path: String,
    pub kind: String,
    pub program: String,
    pub target: u64,
}
pub struct Trend {
    selected: Option<(String, String)>,
    points: VecDeque<Sample>,
    additional: Vec<Line>,
    program: String,
    message: String,
    popout: bool,
    normalize: bool,
    id: u64,
    allowed: BTreeMap<String, (String, bool)>,
    /// How many variables Watch reads at a time (the runtime's `max_symbols`).
    limit: usize,
}
impl Default for Trend {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            selected: None,
            points: VecDeque::new(),
            additional: Vec::new(),
            program: String::new(),
            message: String::new(),
            popout: false,
            normalize: false,
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            allowed: BTreeMap::new(),
            limit: 64,
        }
    }
}
fn number(kind: &str, text: &str) -> Option<f64> {
    let value = match (kind, text) {
        ("BOOL", "TRUE") => 1.,
        ("BOOL", "FALSE") => 0.,
        ("BOOL", _) => return None,
        ("TIME", _) => text.strip_suffix(" ms")?.parse().ok()?,
        _ => text.parse().ok()?,
    };
    f64::is_finite(value).then_some(value)
}
fn supported(kind: &str) -> bool {
    matches!(
        kind,
        "BOOL"
            | "SINT"
            | "USINT"
            | "INT"
            | "UINT"
            | "DINT"
            | "UDINT"
            | "LINT"
            | "ULINT"
            | "REAL"
            | "LREAL"
            | "TIME"
            | "BYTE"
            | "WORD"
            | "DWORD"
            | "LWORD"
    )
}
fn sample(points: &mut VecDeque<Sample>, at: Instant, kind: &str, raw: Option<&String>) {
    points.push_back((at, raw.and_then(|text| number(kind, text)), raw.cloned()));
    while points.len() > 300 {
        points.pop_front();
    }
}
fn color(index: usize) -> egui::Color32 {
    const COLORS: [[u8; 3]; 8] = [
        [0, 98, 164],
        [178, 59, 20],
        [84, 104, 0],
        [123, 48, 151],
        [0, 118, 105],
        [161, 38, 90],
        [126, 84, 0],
        [62, 83, 112],
    ];
    let [r, g, b] = COLORS[index % COLORS.len()];
    let color = egui::Color32::from_rgb(r, g, b);
    if crate::theme::light() {
        color
    } else {
        color.lerp_to_gamma(egui::Color32::WHITE, 0.4)
    }
}
impl Trend {
    #[cfg(test)]
    pub fn select(&mut self, path: String, kind: String) {
        self.selected = Some((path, kind));
        self.additional.clear();
        self.clear();
    }
    pub fn configure(
        &mut self,
        variables: &[crate::build::Variable],
        selected: &BTreeSet<String>,
        program: &str,
        limit: usize,
    ) {
        self.limit = limit.max(1);
        if self.program != program {
            self.clear();
            self.program = program.into();
        }
        self.allowed = variables
            .iter()
            .map(|v| {
                (
                    v.path.clone(),
                    (
                        v.kind.clone(),
                        selected.contains(&v.path) || selected.len() < self.limit,
                    ),
                )
            })
            .collect();
        let invalid: Vec<_> = self
            .lines()
            .iter()
            .filter(|(path, kind, _)| {
                !self
                    .allowed
                    .get(*path)
                    .is_some_and(|(allowed, _)| allowed == kind)
            })
            .map(|(path, _, _)| (*path).to_owned())
            .collect();
        for path in invalid {
            self.remove(&path);
        }
    }
    pub fn active(&self) -> bool {
        self.popout || self.selected.is_some()
    }
    #[cfg(debug_assertions)]
    pub fn preview_window(&mut self) {
        self.popout = true;
    }
    #[cfg(debug_assertions)]
    pub fn preview_full(&mut self, ui: &mut egui::Ui) {
        self.contents(ui, true);
    }
    pub fn target(&self) -> u64 {
        self.id
    }
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.selected
            .iter()
            .map(|(path, _)| path.as_str())
            .chain(self.additional.iter().map(|line| line.path.as_str()))
    }
    pub fn add(&mut self, path: String, kind: String) {
        if self.paths().any(|old| old == path) {
            return;
        }
        if !supported(&kind) {
            self.message = "Only BOOL, numeric and TIME signals can be plotted.".into();
            return;
        }
        if self.paths().count() >= 8 {
            self.message =
                "A graph supports up to eight signals. Remove a signal before adding another."
                    .into();
            return;
        }
        if !self
            .allowed
            .get(&path)
            .is_some_and(|(allowed, capacity)| *allowed == kind && *capacity)
        {
            self.message = format!(
                "Select this variable in Watch first; the Watch limit is {} variables.",
                self.limit
            );
            return;
        }
        if self.selected.is_none() {
            self.selected = Some((path, kind));
        } else {
            self.additional.push(Line {
                path,
                kind,
                points: VecDeque::new(),
            });
        }
        self.message.clear();
    }
    fn receive(&mut self, signal: &Signal) {
        if signal.program != self.program || signal.target != self.id {
            self.message = "This dragged variable belongs to a different build or target.".into();
            return;
        }
        self.add(signal.path.clone(), signal.kind.clone());
    }
    fn remove(&mut self, path: &str) {
        if self
            .selected
            .as_ref()
            .is_some_and(|(selected, _)| selected == path)
        {
            if self.additional.is_empty() {
                self.selected = None;
                self.points.clear();
            } else {
                let first = self.additional.remove(0);
                self.selected = Some((first.path, first.kind));
                self.points = first.points;
            }
        } else {
            self.additional.retain(|line| line.path != path);
        }
    }
    pub fn clear(&mut self) {
        self.points.clear();
        for line in &mut self.additional {
            line.points.clear();
        }
        self.program.clear();
        self.message.clear();
    }
    pub fn sample(&mut self, at: Instant, values: &BTreeMap<String, String>, program: &str) {
        if self.program != program {
            self.clear();
            self.program = program.into();
        }
        if let Some((path, kind)) = &self.selected {
            sample(&mut self.points, at, kind, values.get(path));
        }
        for line in &mut self.additional {
            sample(&mut line.points, at, &line.kind, values.get(&line.path));
        }
    }
    fn lines(&self) -> Vec<(&str, &str, &VecDeque<Sample>)> {
        self.selected
            .iter()
            .map(|(path, kind)| (path.as_str(), kind.as_str(), &self.points))
            .chain(
                self.additional
                    .iter()
                    .map(|line| (line.path.as_str(), line.kind.as_str(), &line.points)),
            )
            .collect()
    }
    fn csv(&self) -> String {
        let mut text =
            "program_id,variable,type,elapsed_seconds,value,read,plottable\r\n".to_owned();
        let start = self
            .lines()
            .iter()
            .filter_map(|(_, _, points)| points.front().map(|point| point.0))
            .min();
        if let Some(start) = start {
            for (path, kind, points) in self.lines() {
                for (at, value, raw) in points {
                    let row = [
                        self.program.clone(),
                        path.into(),
                        kind.into(),
                        format!("{:.6}", at.saturating_duration_since(start).as_secs_f64()),
                        raw.clone().unwrap_or_default(),
                        raw.is_some().to_string(),
                        value.is_some().to_string(),
                    ];
                    text.push_str(
                        &row.iter()
                            .map(|v| crate::watch_export::field(v))
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                    text.push_str("\r\n");
                }
            }
        }
        text
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.contents(ui, false);
    }
    fn contents(&mut self, ui: &mut egui::Ui, popped: bool) {
        ui.horizontal_wrapped(|ui| {
            if !popped && ui.button(crate::i18n::tr("↗ Pop out")).clicked() { self.popout=true; }
            if ui.button(crate::i18n::tr("Clear samples")).clicked() { let program=self.program.clone();self.clear();self.program=program; }
            if ui.add_enabled(self.selected.is_some(),egui::Button::new(crate::i18n::tr("Export CSV…"))).clicked() {
                if let Some(path)=rfd::FileDialog::new().add_filter("CSV",&["csv"]).set_file_name("watch-trend.csv").save_file() {
                    self.message=match crate::project_backup::write(&path,&self.csv()) {Ok(())=>"Trend saved.".into(),Err(error)=>error};
                }
            }
            ui.checkbox(&mut self.normalize,crate::i18n::tr("Normalize each signal")).on_hover_text(crate::i18n::tr("Scale each signal independently from its own minimum to maximum. Values in the tooltip and CSV remain unchanged."));
        });
        if popped && !self.program.is_empty() {
            crate::theme::note(ui, crate::i18n::format("Build {}", &[&(self.program.chars().take(12).collect::<String>()).to_string()]))
            .on_hover_text(&self.program);
        }
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("graph-legend")
            .max_height(if popped { 210. } else { 55. })
            .show(ui, |ui| {
                for (index, (path, kind, points)) in self.lines().iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(20., 12.), egui::Sense::hover());
                        ui.painter().hline(
                            rect.x_range(),
                            rect.center().y,
                            egui::Stroke::new(3_f32, color(index)),
                        );
                        ui.label(format!("{path} · {kind}"));
                        ui.monospace(
                            points
                                .back()
                                .and_then(|(_, _, raw)| raw.as_deref())
                                .unwrap_or("—"),
                        );
                        if ui
                            .small_button("×")
                            .on_hover_text(crate::i18n::tr("Remove signal from graph (keeps it in Watch)"))
                            .clicked()
                        {
                            remove = Some((*path).to_owned());
                        }
                    });
                }
            });
        if let Some(path) = remove {
            self.remove(&path);
        }
        crate::theme::note(ui, if popped{crate::i18n::tr("Drag variables from Watch or Variables / Signals · up to 8 signals · 300 readings each · time is IDE receipt time")}else{crate::i18n::tr("Drop variables here · up to 8 signals · 300 samples each")});
        if !self.message.is_empty() {
            ui.colored_label(crate::theme::warning(), &self.message);
        }
        let height = if popped {
            (ui.available_height() - 44.).max(140.)
        } else {
            (ui.clip_rect().bottom() - ui.cursor().top() - 30.).clamp(70., 140.)
        };
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(40.), height),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        let plot = rect.shrink(8.);
        for i in 0..=4 {
            let y = egui::lerp(plot.y_range(), i as f32 / 4.);
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                egui::Stroke::new(1_f32, crate::theme::border()),
            );
        }
        if response.contains_pointer() && egui::DragAndDrop::has_payload_of_type::<Signal>(ui.ctx())
        {
            painter.rect_stroke(
                rect,
                3.,
                egui::Stroke::new(2_f32, crate::theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(signal) = response.dnd_release_payload::<Signal>() {
            self.receive(&signal);
        }
        let lines = self.lines();
        let first = lines
            .iter()
            .filter_map(|(_, _, points)| points.front().map(|p| p.0))
            .min();
        let last = lines
            .iter()
            .filter_map(|(_, _, points)| points.back().map(|p| p.0))
            .max();
        let (Some(start), Some(end)) = (first, last) else {
            crate::theme::note(ui, crate::i18n::tr("Waiting for Watch readings. Enable reading or use Read once."));
            return;
        };
        let span = end
            .saturating_duration_since(start)
            .as_secs_f64()
            .max(0.001);
        let limits = |points: &VecDeque<Sample>| {
            points
                .iter()
                .filter_map(|(_, value, _)| *value)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), v| {
                    (min.min(v), max.max(v))
                })
        };
        let all = lines
            .iter()
            .map(|(_, _, points)| limits(points))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), (a, b)| {
                (min.min(a), max.max(b))
            });
        let mut tooltip = Vec::new();
        for (index, (path, kind, points)) in lines.iter().enumerate() {
            let (min, max) = if self.normalize { limits(points) } else { all };
            if !min.is_finite() || !max.is_finite() {
                continue;
            }
            let scale = min.abs().max(max.abs()).max(1.);
            let low = min / scale;
            let high = max / scale;
            let mut previous: Option<egui::Pos2> = None;
            for (at, value, _) in *points {
                let Some(value) = value else {
                    previous = None;
                    continue;
                };
                let x = at.saturating_duration_since(start).as_secs_f64() / span;
                let y = if high > low {
                    (value / scale - low) / (high - low)
                } else {
                    0.5
                };
                let point = egui::pos2(
                    plot.left() + plot.width() * x as f32,
                    plot.bottom() - plot.height() * y as f32,
                );
                let stroke = egui::Stroke::new(1.8_f32, color(index));
                if let Some(old) = previous {
                    if *kind == "BOOL" {
                        let corner = egui::pos2(point.x, old.y);
                        painter.line_segment([old, corner], stroke);
                        painter.line_segment([corner, point], stroke);
                    } else {
                        painter.line_segment([old, point], stroke);
                    }
                }
                painter.circle_filled(point, 1.8, color(index));
                previous = Some(point);
            }
            if let Some(mouse) = response.hover_pos() {
                let target = ((mouse.x - plot.left()) / plot.width()).clamp(0., 1.) as f64 * span;
                if let Some((at, _, raw)) = points.iter().min_by(|a, b| {
                    let distance = |at: Instant| {
                        (at.saturating_duration_since(start).as_secs_f64() - target).abs()
                    };
                    distance(a.0).total_cmp(&distance(b.0))
                }) {
                    tooltip.push(format!(
                        "{path}: {} ({:.3} s)",
                        raw.as_deref().unwrap_or("—"),
                        at.saturating_duration_since(start).as_secs_f64()
                    ));
                }
            }
        }
        if !tooltip.is_empty() {
            response.on_hover_text(tooltip.join("\n"));
        }
        crate::theme::note(ui, crate::i18n::format("{} s history · last sample {} s ago · {}", &[&format!("{:.2}", span), &format!("{:.1}", end.elapsed().as_secs_f64()), (if self.normalize {
                "independent scales"
            } else {
                "shared scale"
            })]));
        if popped && !self.normalize && all.0.is_finite() {
            ui.monospace(format!("min {:.4e} · max {:.4e}", all.0, all.1));
        }
    }
    pub fn window(&mut self, ctx: &egui::Context, label: &str) {
        if !self.popout {
            return;
        }
        let mut open = true;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(("watch-trend", self.id)),
            egui::ViewportBuilder::default()
                .with_icon(procerion_ui::icon())
                .with_title(format!("Procerion · Watch graph · {label}"))
                .with_inner_size([900., 600.])
                .with_min_inner_size([580., 480.]),
            |ctx, class| {
                if ctx.input(|input| input.viewport().close_requested()) {
                    open = false;
                }
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new(crate::i18n::tr("Watch graph"))
                        .open(&mut open)
                        .show(ctx, |ui| self.contents(ui, true));
                } else {
                    egui::CentralPanel::default().show(ctx, |ui| self.contents(ui, true));
                }
            },
        );
        self.popout = open;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_samples_keep_gaps_and_clear_on_new_selection() {
        let mut trend = Trend::default();
        trend.select("A".into(), "INT".into());
        let now = Instant::now();
        for i in 0..305 {
            trend.sample(
                now + std::time::Duration::from_millis(i),
                &BTreeMap::from([("A".into(), i.to_string())]),
                "test-build",
            );
        }
        assert_eq!(trend.points.len(), 300);
        assert_eq!(trend.points.front().unwrap().1, Some(5.));
        trend.sample(
            now + std::time::Duration::from_secs(1),
            &BTreeMap::new(),
            "test-build",
        );
        assert_eq!(trend.points.back().unwrap().1, None);
        trend.select("B".into(), "BOOL".into());
        assert!(trend.points.is_empty());
        assert_eq!(number("BOOL", "TRUE"), Some(1.));
        assert_eq!(number("TIME", "1500.000 ms"), Some(1500.));
        assert_eq!(number("LREAL", "NaN"), None);
        assert_eq!(number("REAL", "inf"), None);
    }
    #[test]
    fn export_keeps_exact_values_gaps_and_build_identity() {
        let mut trend = Trend::default();
        trend.select("MAIN.LARGE".into(), "ULINT".into());
        let now = Instant::now();
        trend.sample(
            now,
            &BTreeMap::from([("MAIN.LARGE".into(), "18446744073709551615".into())]),
            "build-a",
        );
        trend.sample(
            now + std::time::Duration::from_millis(123),
            &BTreeMap::new(),
            "build-a",
        );
        let csv = trend.csv();
        assert!(csv.contains("\"build-a\",\"MAIN.LARGE\",\"ULINT\",\"0.000000\",\"18446744073709551615\",\"true\",\"true\""));
        assert!(csv.contains("\"0.123000\",\"\",\"false\",\"false\""));
        trend.sample(
            now + std::time::Duration::from_secs(1),
            &BTreeMap::new(),
            "build-b",
        );
        assert_eq!(trend.points.len(), 1);
        assert!(!trend.csv().contains("build-a"));
    }
    fn variable(path: &str, kind: &str) -> crate::build::Variable {
        crate::build::Variable {
            address: None,
            path: path.into(),
            kind: kind.into(),
            array: 0,
            element: 0,
            size: 4,
        }
    }
    #[test]
    fn multiple_signals_preserve_history_gaps_csv_and_reject_foreign_drag_payloads() {
        let mut trend = Trend::default();
        let variables = vec![
            variable("A", "INT"),
            variable("B", "BOOL"),
            variable("Text", "STRING"),
        ];
        trend.configure(&variables, &BTreeSet::new(), "build-a", 64);
        trend.add("A".into(), "INT".into());
        let now = Instant::now();
        trend.sample(now, &BTreeMap::from([("A".into(), "7".into())]), "build-a");
        trend.add("B".into(), "BOOL".into());
        trend.add("A".into(), "INT".into());
        assert_eq!(trend.points.len(), 1);
        trend.sample(
            now + std::time::Duration::from_millis(100),
            &BTreeMap::from([("A".into(), "8".into()), ("B".into(), "TRUE".into())]),
            "build-a",
        );
        trend.sample(
            now + std::time::Duration::from_millis(200),
            &BTreeMap::new(),
            "build-a",
        );
        assert_eq!(trend.additional[0].points[0].1, Some(1.));
        assert_eq!(trend.additional[0].points[1].1, None);
        let csv = trend.csv();
        assert!(csv.contains("\"B\",\"BOOL\",\"0.100000\",\"TRUE\""));
        trend.receive(&Signal {
            path: "Text".into(),
            kind: "STRING".into(),
            program: "build-a".into(),
            target: trend.id + 1,
        });
        assert!(trend.message.contains("different build or target"));
        trend.add("Text".into(), "STRING".into());
        assert!(trend.message.contains("Only BOOL"));
        trend.configure(
            &[variable("A", "INT"), variable("B", "REAL")],
            &BTreeSet::new(),
            "build-b",
            64,
        );
        assert_eq!(trend.paths().collect::<Vec<_>>(), vec!["A"]);
        assert!(trend.points.is_empty());
    }
    #[test]
    fn signal_and_watch_limits_are_enforced_without_clearing_existing_samples() {
        let mut trend = Trend::default();
        let variables: Vec<_> = (0..10)
            .map(|index| variable(&format!("V{index}"), "REAL"))
            .collect();
        let selected: BTreeSet<_> = (0..64).map(|index| format!("Selected{index}")).collect();
        trend.configure(&variables, &selected, "build", 64);
        trend.add("V0".into(), "REAL".into());
        assert!(trend.selected.is_none());
        assert!(trend.message.contains("limit is 64"));
        // A runtime that reads more at a time (Procerion: 512) leaves room in the graph.
        trend.configure(&variables, &selected, "build", 512);
        trend.add("V0".into(), "REAL".into());
        assert_eq!(trend.paths().collect::<Vec<_>>(), vec!["V0"]);
        trend.remove("V0");
        trend.configure(&variables, &selected, "build", 64);
        trend.add("V1".into(), "REAL".into());
        assert!(trend.message.contains("limit is 64"));
        trend.configure(&variables, &BTreeSet::new(), "build", 64);
        for variable in &variables {
            trend.add(variable.path.clone(), variable.kind.clone());
        }
        assert_eq!(trend.paths().count(), 8);
        assert!(trend.message.contains("eight signals"));
        let now = Instant::now();
        for index in 0..305 {
            trend.sample(
                now + std::time::Duration::from_millis(index),
                &BTreeMap::from([("V0".into(), "1.0".into())]),
                "build",
            );
        }
        assert_eq!(trend.points.len(), 300);
        assert_eq!(trend.additional[0].points.len(), 300);
        trend.remove("V0");
        assert_eq!(trend.selected.as_ref().unwrap().0, "V1");
        assert_eq!(trend.points.len(), 300);
    }
}
