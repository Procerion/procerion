//! The scope's panels for comparing records (Studio 0.999.358): the records with their time
//! alignment, their waveforms and states on one axis, and one list of every event.
use crate::i18n::{format, tr};
use crate::records::{clock_text, Align, Clock, Quantity, Record, Records, Wave};
use crate::scope::{color, padded, ticks, trace, value_axis, Scope};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};
use std::path::{Path, PathBuf};

const LANE: f32 = 20.;

/// `A`, `B` … for the records in their order.
fn letter(index: usize) -> char {
    char::from(b'A' + index as u8)
}

/// A line in the record's own dash: the first whole, the others broken.
fn dashed(points: &[Pos2], stroke: Stroke, record: usize) -> Vec<Shape> {
    match record {
        0 => vec![Shape::line(points.to_vec(), stroke)],
        n => {
            let dash = [7., 3., 11., 5.][(n - 1) % 4];
            Shape::dashed_line(points, stroke, dash, 3.5)
        }
    }
}

/// The phase's colour; lighter (darker in a light theme) for the later records, whose dashes are
/// seen on top of the first one's line.
fn wave_color(wave: &Wave, index: usize, record: usize) -> Color32 {
    let tint = color(wave.phase.map_or(index + 3, |p| usize::from(p) - 1));
    if record == 0 { tint } else { tint.lerp_to_gamma(theme::text(), 0.55) }
}

/// A moment beside the zero, with the decimals the span asks.
pub(crate) fn moment(seconds: f64, span: f64) -> String {
    match span {
        _ if seconds == 0. => "0".into(),
        s if s >= 20. => format!("{seconds:+.1} s"),
        s if s > 0.05 => format!("{:+.0} ms", seconds * 1e3),
        s if s > 0.005 => format!("{:+.1} ms", seconds * 1e3),
        _ => format!("{:+.3} ms", seconds * 1e3),
    }
}

/// A value with the prefix that suits it.
fn amount(value: f64, unit: &str) -> String {
    match value.abs() {
        a if a >= 1e6 && !unit.is_empty() => format!("{:.2} M{unit}", value / 1e6),
        a if a >= 1e3 && !unit.is_empty() => format!("{:.2} k{unit}", value / 1e3),
        a if a >= 100. => format!("{value:.1} {unit}"),
        _ => format!("{value:.3} {unit}"),
    }
}

fn clock_quality(clock: Clock) -> (String, Color32) {
    match clock {
        Clock::None => (tr("No clock").into(), theme::muted()),
        Clock::Unknown => (tr("Not told").into(), theme::muted()),
        Clock::Locked => (tr("Locked to its time source").into(), theme::success()),
        Clock::Within(s) => {
            let text = match s {
                s if s >= 1. => format!("{s} s"),
                s if s >= 1e-3 => format!("{:.0} ms", s * 1e3),
                s if s >= 1e-6 => format!("{:.0} µs", s * 1e6),
                s => format!("{:.0} ns", s * 1e9),
            };
            (format("Not locked, within {}", &[&text]), if s > 1e-3 { theme::warning() } else { theme::text() })
        }
        Clock::Failed => (tr("Clock failure").into(), theme::error()),
    }
}

impl Scope {
    /// Reads files as records to compare: COMTRADE, or saved scope recordings.
    pub(crate) fn add_records(&mut self, paths: &[PathBuf]) {
        let mut wrong = Vec::new();
        for path in paths {
            let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // Both files of a pair chosen: one record.
            let is = |e: &str| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
            if is("dat") && paths.iter().any(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("cfg")) && p.file_stem() == path.file_stem()) {
                continue;
            }
            let record = if is("cfg") || is("dat") || is("cff") {
                crate::records::read_comtrade(path)
            } else if is("csv") || is("txt") {
                crate::logger_csv::read(path)
            } else {
                self.saved_as_record(path, &file)
            };
            if let Err(error) = record.and_then(|r| self.records.add(r)) {
                wrong.push(format!("{file}: {error}"));
            }
        }
        self.records.message = wrong.join("\n");
    }

    fn saved_as_record(&self, path: &Path, file: &str) -> Result<Record, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut other = Scope::default();
        other.open_text(&text)?;
        Ok(other.as_record(file))
    }

    fn choose_records(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter(tr("Records"), &["cfg", "CFG", "cff", "CFF", "pscope", "json", "csv", "CSV", "txt"])
            .add_filter("COMTRADE", &["cfg", "CFG", "cff", "CFF"])
            .add_filter(tr("Procerion scope"), &["pscope", "json"])
            .add_filter(tr("CSV from a logger or an instrument"), &["csv", "CSV", "txt"])
            .pick_files();
        if let Some(files) = files {
            self.add_records(&files);
        }
    }

    fn add_buttons(&mut self, ui: &mut egui::Ui) {
        if ui.button(tr("Add records…")).on_hover_text(tr("COMTRADE from relays and fault recorders (.cfg with its .dat, or .cff), and saved scope recordings")).clicked() {
            self.choose_records();
        }
        if ui.add_enabled(self.has_samples(), egui::Button::new(tr("+ This recording"))).on_hover_text(tr("What the scope holds now")).clicked() {
            let record = self.as_record(tr("PLC"));
            self.records.message = self.records.add(record).err().unwrap_or_default();
        }
    }

    /// The panel `scope.records`: which records, how they are lined up, and how good they are.
    pub(crate) fn records_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| self.add_buttons(ui));
        if !self.records.message.is_empty() {
            ui.colored_label(theme::error(), &self.records.message);
        }
        if self.records.list.is_empty() {
            theme::note(ui, tr("Records of the same event from relays, fault recorders and the PLC stand on one time axis here. They are not kept in the project; the files stay where they are."));
            return;
        }
        ui.add_space(4.);
        let records = &mut self.records;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Line up"));
            let now = records.align.unwrap_or(Align::Trigger);
            let mut align = now;
            egui::ComboBox::from_id_salt("records-align").selected_text(now.label()).show_ui(ui, |ui| {
                for choice in Align::ALL {
                    ui.selectable_value(&mut align, choice, choice.label());
                }
            });
            let again = align == Align::Waveform && ui.button(tr("Again")).on_hover_text(tr("Works out the best fit of the waveforms anew")).clicked();
            if align != now || again {
                records.align(align);
                records.fit();
            }
        });
        if !records.note.is_empty() {
            theme::note(ui, records.note.clone());
        }
        let several = records.list.iter().any(|r| r.waves.iter().any(|w| w.to_primary != 1.));
        if several {
            ui.checkbox(&mut records.primary, tr("Primary values")).on_hover_text(tr("Multiplies secondary values with the ratio of the instrument transformer in the record"));
        }
        let before = (records.dip, records.over);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Mark U under")).on_hover_text(tr("The RMS of one period against the record's first period, so the mark comes up to a period after the change. 0 marks nothing."));
            ui.add(egui::DragValue::new(&mut records.dip).range(0.0..=100.).suffix(" %"));
            ui.label(tr("and I over"));
            ui.add(egui::DragValue::new(&mut records.over).range(0.0..=10_000.).suffix(" %"));
        });
        if before != (records.dip, records.over) {
            records.find_events();
        }
        let (mut remove, mut open, mut moved) = (None, None, None);
        for (index, record) in records.list.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    let (sample, _) = ui.allocate_exact_size(vec2(28., 14.), Sense::hover());
                    ui.painter().extend(dashed(&[sample.left_center(), sample.right_center()], Stroke::new(2_f32, theme::text()), index));
                    ui.add(egui::Label::new(egui::RichText::new(format!("{}  {}", letter(index), record.name)).strong()).truncate()).on_hover_text(&record.file);
                    if ui.small_button("×").on_hover_text(tr("Take the record away")).clicked() {
                        remove = Some(index);
                    }
                });
                egui::Grid::new("record").num_columns(2).spacing([10., 3.]).show(ui, |ui| {
                    let mut row = |name: &str, value: egui::RichText| {
                        theme::note(ui, name);
                        ui.label(value.size(12.5));
                        ui.end_row();
                    };
                    if let Some(ns) = record.trigger_ns {
                        let zone = if record.zone.is_some() { "UTC" } else { tr("as written") };
                        row(tr("Trigger"), format!("{} {zone}", clock_text(ns, record.zone)).into());
                    }
                    let (text, tint) = clock_quality(record.clock);
                    row(tr("Clock"), egui::RichText::new(text).color(tint));
                    let rates: Vec<String> = record.rates.iter().map(|r| if *r >= 1000. { format!("{:.3} kHz", r / 1e3) } else { format!("{r:.1} Hz") }).collect();
                    if !rates.is_empty() {
                        row(tr("Samples"), rates.join(", ").into());
                    }
                    let (start, end) = record.span();
                    row(tr("Length"), format!("{:.1} ms ({} … {})", (end - start) * 1e3, moment(start, 1.), moment(end, 1.)).into());
                    row(tr("Format"), record.format.clone().into());
                    if record.missing > 0 {
                        row(tr("Missing values"), egui::RichText::new(record.missing.to_string()).color(theme::warning()));
                    }
                });
                if index > 0 {
                    ui.horizontal(|ui| {
                        theme::note(ui, tr("Moved"));
                        let mut ms = record.offset * 1e3;
                        if ui.add(egui::DragValue::new(&mut ms).speed(0.01).max_decimals(3).suffix(" ms")).on_hover_text(tr("Moves the record along the axis; changing it lines up by hand")).changed() {
                            moved = Some((index, ms / 1e3));
                        }
                    });
                }
                ui.collapsing(tr("Channels"), |ui| {
                    for (n, wave) in record.waves.iter_mut().enumerate() {
                        let tint = wave_color(wave, n, index);
                        let name = if wave.unit.is_empty() { wave.name.clone() } else { format!("{} [{}]", wave.name, wave.unit) };
                        ui.checkbox(&mut wave.visible, egui::RichText::new(name).color(tint));
                    }
                    if !record.states.is_empty() {
                        ui.separator();
                    }
                    egui::ScrollArea::vertical().max_height(260.).show_rows(ui, 20., record.states.len(), |ui, rows| {
                        for state in &mut record.states[rows] {
                            ui.checkbox(&mut state.visible, &state.name);
                        }
                    });
                });
                if ui.button(tr("Open in the scope")).on_hover_text(tr("Shows this record's channels as the scope's recording, for its cursors, FFT and analyses such as the phasors")).clicked() {
                    open = Some(index);
                }
            });
        }
        if let Some((index, offset)) = moved {
            self.records.align = Some(Align::ByHand);
            self.records.note.clear();
            self.records.list[index].offset = offset;
            self.records.find_events();
        }
        if let Some(index) = open {
            let record = self.records.list[index].clone();
            self.records.message = self.open_record(&record).err().unwrap_or_default();
        }
        if let Some(index) = remove {
            self.records.remove(index);
        }
    }

    /// The panel `scope.compare`: the waveforms by quantity, and the states under them.
    pub(crate) fn compare_ui(&mut self, ui: &mut egui::Ui) {
        if self.records.list.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.3).min(80.));
                theme::note(ui, tr("Records of the same event stand on one time axis here."));
                self.add_buttons(ui);
                if !self.records.message.is_empty() {
                    ui.colored_label(theme::error(), &self.records.message);
                }
            });
            return;
        }
        let records = &mut self.records;
        ui.horizontal(|ui| {
            if ui.button(tr("Tilpass")).on_hover_text(tr("Everything in all records")).clicked() {
                records.fit();
            }
            if ui.add_enabled(records.marker.is_some(), egui::Button::new(tr("Marker is 0"))).on_hover_text(tr("Counts the times from the marker; a click in the plot or the list of events places it")).clicked() {
                records.zero = records.marker.unwrap_or(0.);
            }
            if records.zero != 0. && ui.button(tr("0 at the trigger")).clicked() {
                records.zero = 0.;
            }
            if let Some(t) = records.marker {
                theme::note(ui, format("Marker at {}", &[&format!("{:+.3} ms", (t - records.zero) * 1e3)]));
            }
        });
        let rect = Rect::from_min_size(ui.cursor().min, ui.available_size().max(vec2(120., 80.)));
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        draw(ui, rect, &response, records);
    }

    /// The panel `scope.sequence`: every event of every record.
    pub(crate) fn sequence_ui(&mut self, ui: &mut egui::Ui) {
        let records = &mut self.records;
        if records.list.is_empty() {
            theme::note(ui, tr("The events of all records come here in one list, in the order they happened."));
            return;
        }
        let shown = records.shown_events();
        ui.horizontal(|ui| {
            ui.add(theme::field(&mut records.filter).hint_text(theme::hint(tr("Search the events"))).desired_width(200.));
            theme::note(ui, format("{} of {} events", &[&shown.len().to_string(), &records.events.len().to_string()]));
            if ui.button(tr("Export CSV…")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("events.csv").save_file() {
                    records.message = crate::project_backup::write(&path, &records.csv()).err().unwrap_or_default();
                }
            }
        });
        const WIDTHS: [f32; 6] = [36., 190., 100., 150., 190., 170.];
        let total = WIDTHS.iter().sum::<f32>() + 40.;
        let mut go = None;
        egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(total);
            let left = ui.max_rect().left();
            let cells = |ui: &egui::Ui, y: f32, texts: [(&str, Color32); 6], font: FontId| {
                let mut x = left + 6.;
                for ((text, tint), width) in texts.into_iter().zip(WIDTHS) {
                    let clip = Rect::from_min_size(pos2(x, y - 10.), vec2(width - 8., 20.)).intersect(ui.clip_rect());
                    ui.painter().with_clip_rect(clip).text(pos2(x, y), Align2::LEFT_CENTER, text, font.clone(), tint);
                    x += width;
                }
            };
            let (head, _) = ui.allocate_exact_size(vec2(total, 22.), Sense::hover());
            let muted = theme::muted();
            cells(ui, head.center().y, ["#", tr("Clock"), tr("Relative"), tr("Source"), tr("What"), tr("Details")].map(|t| (t, muted)), FontId::proportional(12.5));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 21., shown.len(), |ui, rows| {
                for place in rows {
                    let index = shown[place];
                    let event = &records.events[index];
                    let record = &records.list[event.record];
                    let (row, response) = ui.allocate_exact_size(vec2(total, 21.), Sense::click());
                    let chosen = records.selected == Some(index);
                    if chosen {
                        ui.painter().rect_filled(row, 2., theme::accent().gamma_multiply(0.3));
                    } else if response.hovered() || place % 2 == 1 {
                        ui.painter().rect_filled(row, 2., theme::border().gamma_multiply(if response.hovered() { 0.5 } else { 0.2 }));
                    }
                    let clock = record.clock_at(event.t).map_or("–".to_owned(), |ns| clock_text(ns, record.zone));
                    let relative = format!("{:+.3} ms", (event.t - records.zero) * 1e3);
                    let source = format!("{}  {}", letter(event.record), record.name);
                    let text = theme::text();
                    let name = if event.active { theme::warning() } else { text };
                    let number = (place + 1).to_string();
                    cells(ui, row.center().y, [(&number, muted), (&clock, text), (&relative, text), (&source, text), (&event.name, name), (&event.detail, text)], FontId::proportional(13.));
                    if response.clicked() {
                        go = Some(index);
                    }
                }
            });
        });
        if let Some(index) = go {
            let t = records.events[index].t;
            records.selected = Some(index);
            records.marker = Some(t);
            let (start, end) = records.view;
            if t < start || t > end {
                let half = (end - start) / 2.;
                records.view = (t - half, t + half);
            }
        }
    }
}

/// What an axis shows, its unit, and its waves as record and place.
type Group = (Quantity, String, Vec<(usize, usize)>);

/// The waves that are shown in groups with one axis each: voltages, currents, other units.
fn groups(records: &Records) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (r, record) in records.list.iter().enumerate() {
        for (w, wave) in record.waves.iter().enumerate().filter(|(_, w)| w.visible) {
            match groups.iter_mut().find(|g| g.0 == wave.quantity && g.1 == wave.unit) {
                Some(group) => group.2.push((r, w)),
                None => groups.push((wave.quantity, wave.unit.clone(), vec![(r, w)])),
            }
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    groups
}

fn draw(ui: &egui::Ui, rect: Rect, response: &egui::Response, records: &mut Records) {
    let painter = ui.painter_at(rect);
    let lanes: Vec<(usize, usize)> = records.list.iter().enumerate().flat_map(|(r, record)| record.states.iter().enumerate().filter(|(_, s)| s.visible).map(move |(s, _)| (r, s))).collect();
    let groups = groups(records);
    let left = if lanes.is_empty() { 58. } else { 132_f32.min(rect.width() * 0.3) };
    let axis = 20.;
    let plot = Rect::from_min_max(rect.min + vec2(left, 2.), rect.max - vec2(6., axis));
    if plot.width() < 40. || plot.height() < 40. {
        return;
    }
    // The wheel zooms around the pointer, a drag moves, a double click shows everything.
    let (start, end) = records.view;
    let t_at = |x: f32, (start, end): (f64, f64)| start + f64::from((x - plot.left()) / plot.width()) * (end - start);
    if let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p)) {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0. {
            let factor = (f64::from(-wheel) * 0.004).exp();
            let t = t_at(pointer.x, (start, end));
            let (a, b) = (t - (t - start) * factor, t + (end - t) * factor);
            if b - a > 2e-5 && b - a < 86_400. {
                records.view = (a, b);
            }
        }
    }
    if response.dragged() {
        let by = f64::from(-response.drag_delta().x / plot.width()) * (end - start);
        records.view = (start + by, end + by);
    }
    if response.double_clicked() {
        records.fit();
    } else if response.clicked() {
        records.marker = response.interact_pointer_pos().filter(|p| plot.contains(*p)).map(|p| t_at(p.x, records.view));
        records.selected = None;
    }
    let (start, end) = records.view;
    let span = end - start;
    let x_of = |t: f64| plot.left() + ((t - start) / span) as f32 * plot.width();
    let small = FontId::proportional(11.);
    let border = Stroke::new(1_f32, theme::border());
    let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.6));

    let below = (lanes.len() as f32 * LANE).min(plot.height() * if groups.is_empty() { 1. } else { 0.55 });
    let lane = if lanes.is_empty() { LANE } else { below / lanes.len() as f32 };
    let above = plot.height() - below;
    let each = above / groups.len().max(1) as f32;
    for t in ticks(start - records.zero, end - records.zero, ((plot.width() / 110.) as usize).max(2)) {
        let x = x_of(t + records.zero);
        painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], grid);
        painter.text(pos2(x, plot.bottom() + 3.), Align2::CENTER_TOP, moment(t, span), small.clone(), theme::muted());
    }
    for (n, (quantity, unit, waves)) in groups.iter().enumerate() {
        let area = Rect::from_min_size(pos2(plot.left(), plot.top() + n as f32 * each), vec2(plot.width(), each - 6.));
        let factor = |wave: &Wave| if records.primary { wave.to_primary } else { 1. };
        let rows = |r: usize| {
            let record = &records.list[r];
            let from = record.times.partition_point(|t| t + record.offset < start).saturating_sub(1);
            from..(record.times.partition_point(|t| t + record.offset <= end) + 1).min(record.times.len())
        };
        let mut range = (f64::INFINITY, f64::NEG_INFINITY);
        for (r, w) in waves {
            let wave = &records.list[*r].waves[*w];
            for v in wave.values[rows(*r)].iter().filter(|v| v.is_finite()) {
                range = (range.0.min(v * factor(wave)), range.1.max(v * factor(wave)));
            }
        }
        // One prefix for the whole axis.
        let largest = range.0.abs().max(range.1.abs());
        let (prefix, scale) = match largest {
            l if l >= 1e6 && l.is_finite() && !unit.is_empty() => ("M", 1e-6),
            l if l >= 1e3 && l.is_finite() && !unit.is_empty() => ("k", 1e-3),
            _ => ("", 1.),
        };
        let (low, high) = padded((range.0 * scale, range.1 * scale));
        // Room for the names along the top.
        let high = high + (high - low) * f64::from(20. / (area.height() - 20.).max(20.));
        value_axis(&painter, area, (low, high), theme::muted());
        painter.rect_stroke(area, 0., border, egui::StrokeKind::Inside);
        let y_of = |v: f64| area.bottom() - ((v - low) / (high - low)) as f32 * area.height();
        let inside = painter.with_clip_rect(area);
        for (r, w) in waves {
            let record = &records.list[*r];
            let wave = &record.waves[*w];
            let by = factor(wave) * scale;
            let range = rows(*r);
            let samples = range.clone().map(|i| (record.times[i] + record.offset, wave.values[i] * by));
            let points = trace(samples, range.len(), area, start, span, y_of, false);
            inside.extend(dashed(&points, Stroke::new(1.6_f32, wave_color(wave, *w, *r)), *r));
        }
        let name = match quantity {
            Quantity::Voltage => tr("Voltage"),
            Quantity::Current => tr("Current"),
            Quantity::Other => "",
        };
        let title = if unit.is_empty() { name.to_owned() } else { format!("{name} [{prefix}{unit}]").trim().to_owned() };
        // The names along the top of the axis, each in its colour and dash.
        let mut x = area.left() + 6.;
        let title = painter.layout_no_wrap(title, FontId::proportional(12.), theme::text());
        let band = Rect::from_min_size(area.min + vec2(1., 1.), vec2(area.width() - 2., 17.));
        inside.rect_filled(band, 0., theme::editor().gamma_multiply(0.8));
        let width = title.size().x;
        inside.galley(pos2(x, area.top() + 2.), title, theme::text());
        x += width + 14.;
        for (r, w) in waves {
            let wave = &records.list[*r].waves[*w];
            let tint = wave_color(wave, *w, *r);
            let galley = painter.layout_no_wrap(format!("{} {}", letter(*r), wave.name), small.clone(), theme::text());
            if x + galley.size().x + 24. > area.right() {
                break;
            }
            let y = area.top() + 10.;
            inside.extend(dashed(&[pos2(x, y), pos2(x + 18., y)], Stroke::new(2_f32, tint), *r));
            let width = galley.size().x;
            inside.galley(pos2(x + 22., y - galley.size().y / 2.), galley, theme::text());
            x += width + 34.;
        }
    }
    for (n, (r, s)) in lanes.iter().enumerate() {
        let area = Rect::from_min_size(pos2(plot.left(), plot.bottom() - below + n as f32 * lane), vec2(plot.width(), lane));
        let record = &records.list[*r];
        let state = &record.states[*s];
        let tint = color(n + 3);
        let label = Rect::from_min_max(pos2(rect.left(), area.top()), pos2(plot.left() - 6., area.bottom()));
        painter.with_clip_rect(label).text(label.left_center(), Align2::LEFT_CENTER, format!("{}  {}", letter(*r), state.name), FontId::proportional(12_f32.min(lane)), theme::text());
        painter.line_segment([area.left_bottom(), area.right_bottom()], grid);
        // Only the changes, so a long record costs no more than a short one.
        let (low, high) = (area.bottom() - 3., area.top() + lane * 0.22);
        let y = |on: bool| if on { high } else { low };
        let mut points = Vec::new();
        let mut last = None;
        for (value, t) in state.values.iter().zip(&record.times) {
            if last != Some(*value) {
                let x = x_of(t + record.offset);
                if let Some(before) = last {
                    points.push(pos2(x, y(before)));
                }
                points.push(pos2(x, y(*value)));
                last = Some(*value);
            }
        }
        if let (Some(value), Some(t)) = (last, record.times.last()) {
            points.push(pos2(x_of(t + record.offset), y(value)));
        }
        let inside = painter.with_clip_rect(area);
        for pair in points.windows(2).filter(|p| p[0].y == high && p[1].y == high) {
            inside.rect_filled(Rect::from_min_max(pair[0], pos2(pair[1].x, low)), 0., tint.gamma_multiply(0.25));
        }
        inside.add(Shape::line(points, Stroke::new(1.6_f32, tint)));
    }
    painter.rect_stroke(plot, 0., border, egui::StrokeKind::Inside);

    let upright = |t: f64, stroke: Stroke, dashes: bool| {
        if (start..=end).contains(&t) {
            let line = [pos2(x_of(t), plot.top()), pos2(x_of(t), plot.bottom())];
            if dashes {
                painter.extend(Shape::dashed_line(&line, stroke, 4., 3.));
            } else {
                painter.line_segment(line, stroke);
            }
        }
    };
    upright(records.zero, Stroke::new(1.2_f32, theme::accent()), true);
    if let Some(marker) = records.marker {
        upright(marker, Stroke::new(1.6_f32, theme::accent()), false);
    }
    let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p) && !response.dragged()) else { return };
    let t = t_at(pointer.x, records.view);
    upright(t, Stroke::new(1_f32, theme::muted().gamma_multiply(0.6)), false);
    let mut lines = vec![format!("{:+.3} ms", (t - records.zero) * 1e3)];
    for (r, w) in groups.iter().flat_map(|g| &g.2) {
        let record = &records.list[*r];
        let wave = &record.waves[*w];
        if let Some(row) = record.row_at(t) {
            let by = if records.primary { wave.to_primary } else { 1. };
            lines.push(format!("{}  {} = {}", letter(*r), wave.name, amount(wave.values[row] * by, &wave.unit)));
        }
    }
    lines.truncate(25);
    response.clone().on_hover_text_at_pointer(lines.join("\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_and_amounts_read_well() {
        assert_eq!((moment(0.0125, 0.3), moment(0.0125, 0.01), moment(-0.000269, 0.001), moment(3., 60.)), ("+12 ms".into(), "+12.5 ms".into(), "-0.269 ms".into(), "+3.0 s".into()));
        assert_eq!((amount(7210., "V"), amount(0.42, "A"), amount(-15.68e3, "V")), ("7.21 kV".into(), "0.420 A".into(), "-15.68 kV".into()));
    }

    #[test]
    fn a_record_opens_in_the_scope_and_the_scopes_recording_becomes_a_record() {
        let [record, _] = crate::records::two_relays();
        let mut scope = Scope::default();
        scope.open_record(&record).unwrap();
        let paths: Vec<&str> = scope.channels.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["VA", "VB", "VC", "IA", "IB", "IC", "51P pickup", "Trip", "Breaker open"]);
        let back = scope.as_record("again");
        assert_eq!((back.waves.len(), back.states.len(), back.times.len()), (6, 3, 3000));
        assert!((back.times[0] + 0.102).abs() < 1e-6, "0 is the trigger: {}", back.times[0]);
        assert_eq!(back.waves[1].phase, Some(2));
    }

    #[test]
    fn files_become_records_and_a_broken_one_is_told() {
        let folder = std::env::temp_dir().join(format!("procerion-records-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("fault.CFG"), crate::comtrade::tests::cfg("BINARY", "1999")).unwrap();
        std::fs::write(folder.join("fault.DAT"), crate::comtrade::tests::binary(false, false)).unwrap();
        std::fs::write(folder.join("alone.cfg"), "x").unwrap();
        let mut scope = Scope::default();
        scope.add_records(&["fault.CFG", "fault.DAT", "alone.cfg"].map(|n| folder.join(n)));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(scope.records.list.len(), 1, "{}", scope.records.message);
        assert_eq!(scope.records.list[0].name, "Relay 1");
        assert!(scope.records.message.starts_with("alone.cfg"));
    }
}
