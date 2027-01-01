//! The scope's panels for commissioning (Studio 0.999.373, `commissioning.rs` has the arithmetic):
//! `scope.sensors`, `scope.airflow` and `scope.commissioning`, the report. A reading is the mean of
//! some seconds of the scope's channels, whether they come from an instrument, the PLC or a
//! logger's file, or it is read off the instrument and typed.
use crate::commissioning::{
    self as model, decimals, verdict, Equipment, FlowUnit, Method, Next, Outlet, Plan, Point,
    Reading, Sensor, System, Verdict,
};
use crate::i18n::{format, tr};
use crate::scope::{Scope, Stretch};
use crate::theme;
use eframe::egui::{self, Color32, RichText};
use plc_runtime_client::analysis::{Area, Bars, Chart, ChartAxis, Curve, Mark, Panel, Series};

/// What the report button asks Studio for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    Pdf,
    Html,
    Csv,
}

#[derive(Default)]
pub struct Commissioning {
    /// Kept in the project.
    pub plan: Plan,
    sensor: usize,
    system: usize,
    outlet: usize,
    /// What is typed when there is no channel.
    typed: String,
    /// The list being pasted, and why it cannot be read.
    paste: Option<(String, String)>,
    /// A sensor or system asked to be removed, by name.
    removing: Option<(bool, String)>,
    pub wanted: Option<Export>,
    pub exporter: crate::report_pdf::Exporter,
    pub message: String,
}

/// The mean of a channel over a stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mean {
    pub mean: f64,
    pub least: f64,
    pub most: f64,
    /// How much the second half lies over the first.
    pub drift: f64,
}

pub(crate) fn mean_of(values: &[f64]) -> Option<Mean> {
    let mean = |values: &[f64]| {
        let known: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
        // A stretch with holes is no reading.
        (!known.is_empty() && known.len() * 10 >= values.len() * 8)
            .then(|| known.iter().sum::<f64>() / known.len() as f64)
    };
    let half = values.len() / 2;
    let known = values.iter().copied().filter(|v| v.is_finite());
    Some(Mean {
        mean: mean(values)?,
        least: known.clone().fold(f64::INFINITY, f64::min),
        most: known.fold(f64::NEG_INFINITY, f64::max),
        drift: mean(&values[half..])
            .zip(mean(&values[..half]))
            .map_or(0., |(b, a)| b - a),
    })
}

pub(crate) fn verdict_color(verdict: Verdict) -> Color32 {
    match verdict {
        Verdict::Within => theme::success(),
        Verdict::Unsure => theme::warning(),
        Verdict::Outside => theme::error(),
    }
}

pub(crate) fn verdict_text(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Within => tr("Within the tolerance"),
        Verdict::Unsure => tr("Not certain"),
        Verdict::Outside => tr("Outside the tolerance"),
    }
}

/// A flow with the decimals its size asks for.
pub(crate) fn flow_text(flow: f64) -> String {
    format!("{flow:.0$}", if flow.abs() < 100. { 1 } else { 0 })
}

/// How a sentence writes its numbers: as they are in Studio, with a decimal comma in the report.
pub(crate) type Numbers = fn(String) -> String;

/// What to do next, in a sentence.
pub(crate) fn next_text(system: &System, next: Next, number: Numbers) -> String {
    let name = |outlet: usize| {
        system
            .outlets
            .get(outlet)
            .map(|o| o.name.clone())
            .unwrap_or_default()
    };
    let unit = system.unit.text();
    match next {
        Next::Measure(n) => format("{} valves still have no reading or no designed airflow.", &[&n.to_string()]),
        Next::Close { outlet, aim } => format("Close {} until it gives about {} {}. The others then get more, so measure them again.", &[&name(outlet), &number(flow_text(aim)), unit]),
        Next::Open(outlet) => format("{} alone gets too little. Open it fully, and look for a closed damper or a leak in its duct.", &[&name(outlet)]),
        Next::Fan(times) => format("The valves share the air as designed. Now change the fan's speed: × {}.", &[&number(format!("{times:.2}"))]),
        Next::Done => tr("The airflow is right at every valve and in total.").into(),
    }
}

/// Where the value read off the instrument is typed; whether Enter was pressed there.
fn typed_field(ui: &mut egui::Ui, typed: &mut String, unit: &str) -> bool {
    ui.vertical(|ui| {
        theme::note(ui, tr("The instrument shows"));
        ui.horizontal(|ui| {
            let field = ui.add(
                theme::field(typed)
                    .desired_width(142.)
                    .char_limit(20)
                    .hint_text(theme::hint(tr("Type it here"))),
            );
            ui.label(unit);
            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
        })
        .inner
    })
    .inner
}

fn drag(value: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .max_decimals(3)
        .custom_parser(model::number)
}

fn now_text() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    // Without the seconds.
    let text = plc_studio::visu_alarms::local_text_of(ms);
    text.get(..16).unwrap_or(&text).to_owned()
}

/// The channel a value comes from; `typed` stands for none.
fn channel_choice(
    ui: &mut egui::Ui,
    id: &str,
    channel: &mut String,
    channels: &[(String, String)],
    typed: Option<&str>,
) {
    let gone = !channel.is_empty() && !channels.iter().any(|(path, _)| path == channel);
    let shown = match typed {
        Some(typed) if channel.is_empty() => RichText::new(typed),
        None if channel.is_empty() => theme::hint(tr("Choose a channel")),
        _ => RichText::new(channel.as_str()).color(if gone {
            theme::warning()
        } else {
            theme::text()
        }),
    };
    let width = ui.available_width().clamp(120., 300.);
    let box_ = egui::ComboBox::from_id_salt(id).width(width).truncate().selected_text(shown).show_ui(ui, |ui| {
        if let Some(typed) = typed {
            ui.selectable_value(channel, String::new(), typed);
        }
        for (path, unit) in channels {
            let text = if unit.is_empty() { path.clone() } else { format!("{path} [{unit}]") };
            ui.selectable_value(channel, path.clone(), text);
        }
        if channels.is_empty() {
            theme::note(ui, tr("The scope has no channels yet. Add them beside the plot, from the PLC or with «+ Instrument»."));
        }
    });
    if gone {
        box_.response
            .on_hover_text(tr("The scope does not have this channel now."));
    }
}

/// A number shown large, with its name over it.
fn figure(ui: &mut egui::Ui, name: &str, value: Option<String>, color: Color32) {
    ui.vertical(|ui| {
        theme::note(ui, name);
        ui.label(
            RichText::new(value.unwrap_or_else(|| "—".into()))
                .size(24.)
                .color(color),
        );
    });
    ui.add_space(18.);
}

/// A space of its own for a picture of the panels.
fn picture(ui: &mut egui::Ui, id: &str, height: f32, panel: &Panel) {
    let size = egui::vec2(ui.available_width(), height);
    let id = ui.scope_id().with(id);
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_size(size);
        crate::scope_panels::show(ui, id, panel, None);
    });
}

/// The deviation at each point, the tolerance around zero, and the line of the correction.
fn deviation_chart(sensor: &Sensor) -> Panel {
    let x: Vec<f64> = sensor.points.iter().map(|p| p.reference).collect();
    let (low, high) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(*v), b.max(*v))
        });
    let room = ((high - low) * 0.15).max(sensor.tolerance * 4.).max(1e-6);
    let (low, high) = (low - room, high + room);
    let most = sensor
        .points
        .iter()
        .map(|p| p.deviation().abs())
        .fold(sensor.tolerance, f64::max)
        * 1.35
        + 1e-9;
    let unit = if sensor.unit.is_empty() {
        String::new()
    } else {
        format!(" [{}]", sensor.unit)
    };
    let t = sensor.tolerance;
    let mut curves = vec![Curve {
        x: vec![low, high],
        y: vec![0., 0.],
        ..Default::default()
    }];
    if let Some(c) = sensor.correction() {
        // sensor = (reference - offset) / gain is what the correction takes away.
        let away = |r: f64| (r - c.offset) / c.gain - r;
        curves.push(Curve {
            name: tr("Corrected away").into(),
            color: Some(0),
            dashed: true,
            x: vec![low, high],
            y: vec![away(low), away(high)],
            ..Default::default()
        });
    }
    Panel::Chart(Chart {
        x: ChartAxis {
            name: format!("{}{unit}", tr("Reference")),
            range: Some([low, high]),
            log: false,
        },
        y: ChartAxis {
            name: format!("{}{unit}", tr("Deviation")),
            range: Some([-most, most]),
            log: false,
        },
        areas: vec![Area {
            name: tr("Tolerance").into(),
            color: 2,
            x: vec![low, high, high, low],
            y: vec![-t, -t, t, t],
            ..Default::default()
        }],
        curves,
        marks: sensor
            .points
            .iter()
            .map(|p| Mark {
                color: 1,
                x: p.reference,
                y: p.deviation(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    })
}

fn ratio_bars(system: &System) -> Panel {
    let percent = |of: fn(&Outlet) -> Option<f64>| {
        system
            .outlets
            .iter()
            .map(|o| of(o).map_or(f64::NAN, |r| r * 100.))
            .collect::<Vec<_>>()
    };
    let found = percent(|o| {
        o.found()
            .filter(|_| o.readings.len() > 1)
            .and_then(|r| o.ratio_of(r))
    });
    let mut series = Vec::new();
    if found.iter().any(|v| v.is_finite()) {
        series.push(Series {
            name: tr("As found").into(),
            color: 9,
            values: found,
        });
    }
    series.push(Series {
        name: tr("Now").into(),
        color: 0,
        values: percent(Outlet::ratio),
    });
    Panel::Bars(Bars {
        unit: "%".into(),
        categories: system.outlets.iter().map(|o| o.name.clone()).collect(),
        series,
        limits: vec![100. + system.tolerance; system.outlets.len()],
    })
}

fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| format!("{base} {n}"))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// The tabs over a list, with a dot for how each stands; the chosen one, and whether to add.
fn choose(
    ui: &mut egui::Ui,
    names: &[(String, Option<Verdict>)],
    chosen: &mut usize,
    add: &str,
) -> bool {
    ui.horizontal_wrapped(|ui| {
        for (n, (name, verdict)) in names.iter().enumerate() {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                procerion_ui::dot(ui, verdict.map_or(theme::border(), verdict_color))
                    .on_hover_text(verdict.map_or(tr("Not measured"), verdict_text));
                if ui.selectable_label(n == *chosen, name).clicked() {
                    *chosen = n;
                }
            });
        }
        ui.button(add).clicked()
    })
    .inner
}

impl Scope {
    fn mean(&self, channel: &str, stretch: &Stretch) -> Option<Mean> {
        let index = self.channels.iter().position(|c| c.path == channel)?;
        mean_of(&self.values_in(index, stretch.rows.clone()))
    }

    /// Where the readings come from and how many seconds they are the mean of.
    fn stretch_row(
        &self,
        ui: &mut egui::Ui,
        average: &mut f64,
        stretch: &Result<Stretch, &'static str>,
        steady: Option<bool>,
    ) {
        ui.horizontal_wrapped(|ui| {
            theme::note(ui, tr("Mean of"));
            ui.add(drag(average).range(1.0..=600.).speed(0.5).suffix(" s"))
                .on_hover_text(tr(
                    "While recording: the newest seconds. Longer evens out more.",
                ));
            match stretch {
                Err(why) => {
                    theme::note(ui, tr(why));
                }
                Ok(s) if !s.live => {
                    theme::note(
                        ui,
                        format(
                            "{} s between cursors A and B",
                            &[&format!("{:.1}", s.seconds)],
                        ),
                    );
                }
                Ok(s) if !s.full => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(200));
                    ui.add(
                        egui::ProgressBar::new((s.seconds / *average) as f32)
                            .desired_width(120.)
                            .text(format!("{:.0} / {average:.0} s", s.seconds)),
                    );
                }
                Ok(_) => {}
            }
            match steady.filter(|_| stretch.as_ref().is_ok_and(|s| s.full)) {
                Some(true) => theme::pill(ui, tr("Steady"), theme::success()),
                Some(false) => theme::pill(ui, tr("Still changing"), theme::warning())
                    .on_hover_text(tr(
                    "The second half of the time differs from the first. Wait until it settles.",
                )),
                None => return,
            };
        });
    }

    pub(crate) fn sensors_ui(&mut self, ui: &mut egui::Ui) {
        let mut own = std::mem::take(&mut self.commissioning);
        self.sensors(&mut own, ui);
        own.removing_dialog(ui.ctx());
        self.commissioning = own;
    }

    fn sensors(&mut self, own: &mut Commissioning, ui: &mut egui::Ui) {
        let new = |plan: &Plan| Sensor {
            name: free_name(tr("Føler"), |n| plan.sensors.iter().any(|s| s.name == n)),
            ..Default::default()
        };
        if own.plan.sensors.is_empty() {
            let text = tr("Record the plant's sensor and a reference instrument side by side, or type what the instrument shows. Studio works out the deviation and the correction for the PLC program.");
            if crate::page::empty(
                ui,
                crate::icons::Icon::Trace,
                tr("No sensors to check yet"),
                text,
                Some(tr("+ Sensor")),
            ) {
                own.plan.sensors.push(new(&own.plan));
                own.sensor = 0;
            }
            return;
        }
        let names: Vec<_> = own
            .plan
            .sensors
            .iter()
            .map(|s| (s.name.clone(), s.verdict()))
            .collect();
        let before = own.sensor;
        if choose(ui, &names, &mut own.sensor, tr("+ Sensor"))
            && own.plan.sensors.len() < model::MAX_SENSORS
        {
            // The next sensor is mostly held against the same instrument.
            let last = own.plan.sensors.last().cloned().unwrap_or_default();
            own.plan.sensors.push(Sensor {
                reference: last.reference,
                unit: last.unit,
                tolerance: last.tolerance,
                uncertainty: last.uncertainty,
                ..new(&own.plan)
            });
            own.sensor = own.plan.sensors.len() - 1;
        }
        own.sensor = own.sensor.min(own.plan.sensors.len() - 1);
        if own.sensor != before {
            own.typed.clear();
        }
        let channels = self.measured_channels();
        let unit_of = |path: &str| {
            channels
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, unit)| unit.clone())
                .unwrap_or_default()
        };
        let Commissioning {
            plan,
            sensor: index,
            typed,
            removing,
            ..
        } = own;
        let Plan {
            average_s, sensors, ..
        } = plan;
        let number = *index;
        let sensor = &mut sensors[number];
        let title = sensor.name.clone();
        ui.push_id(("sensor", number), |ui| {
            ui.add_space(6.);
            procerion_ui::card_with(
                ui,
                tr("What is compared"),
                |ui| {
                    if ui.button(tr("Remove…")).clicked() {
                        *removing = Some((true, title.clone()));
                    }
                },
                |ui| {
                    egui::Grid::new("sensor-setup").num_columns(2).spacing([12., 6.]).show(ui, |ui| {
                        ui.label(tr("Name"));
                        ui.add(theme::field(&mut sensor.name).desired_width(312.).char_limit(80));
                        ui.end_row();
                        ui.label(tr("The plant's sensor"));
                        let chosen = sensor.channel.clone();
                        channel_choice(ui, "sensor-channel", &mut sensor.channel, &channels, None);
                        ui.end_row();
                        ui.label(tr("Reference"));
                        channel_choice(ui, "sensor-reference", &mut sensor.reference, &channels, Some(tr("Read off the instrument and typed")));
                        ui.end_row();
                        if chosen != sensor.channel || sensor.unit.is_empty() {
                            let unit = [unit_of(&sensor.reference), unit_of(&sensor.channel)].into_iter().find(|u| !u.is_empty());
                            sensor.unit = unit.unwrap_or(std::mem::take(&mut sensor.unit));
                        }
                        ui.label(tr("Unit"));
                        ui.add(theme::field(&mut sensor.unit).desired_width(82.).char_limit(12));
                        ui.end_row();
                        ui.label(tr("Tolerance"));
                        ui.horizontal(|ui| {
                            ui.add(drag(&mut sensor.tolerance).range(0.0..=1e6).speed(0.01).prefix("± "));
                            ui.label(tr("The instrument itself"));
                            ui.add(drag(&mut sensor.uncertainty).range(0.0..=1e6).speed(0.01).prefix("± ")).on_hover_text(tr("From the instrument's data sheet or calibration. A deviation this near the tolerance is shown as not certain."));
                        });
                        ui.end_row();
                    });
                    let [a, b] = [unit_of(&sensor.reference), unit_of(&sensor.channel)];
                    if !a.is_empty() && !b.is_empty() && a != b {
                        ui.colored_label(theme::warning(), format("The sensor is in {} and the reference in {}. Give one of them a scale so they are the same.", &[&b, &a]));
                    }
                },
            );
            let stretch = self.stretch(*average_s);
            let shown = stretch.as_ref().ok().and_then(|s| self.mean(&sensor.channel, s));
            let by_hand = sensor.reference.is_empty();
            let reference = stretch.as_ref().ok().filter(|_| !by_hand).and_then(|s| self.mean(&sensor.reference, s));
            let compared = if by_hand { model::number(typed) } else { reference.map(|m| m.mean) };
            let steady = shown.map(|m| [Some(m), reference].into_iter().flatten().all(|m| m.drift.abs() <= sensor.tolerance / 4.));
            let places = decimals(sensor.tolerance);
            let write = |v: f64| format!("{v:.places$} {}", sensor.unit);
            ui.add_space(8.);
            let mut enter = false;
            procerion_ui::card(ui, tr("Reading"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    figure(ui, tr("The plant's sensor"), shown.map(|m| write(m.mean)), theme::text());
                    if by_hand {
                        enter = typed_field(ui, typed, &sensor.unit);
                        ui.add_space(18.);
                    } else {
                        figure(ui, tr("Reference"), reference.map(|m| write(m.mean)), theme::text());
                    }
                    let deviation = shown.zip(compared).map(|(s, r)| s.mean - r);
                    let tint = deviation.map_or(theme::text(), |d| verdict_color(verdict(d, sensor.tolerance, sensor.uncertainty)));
                    figure(ui, tr("Deviation"), deviation.map(|d| format!("{d:+.places$} {}", sensor.unit)), tint);
                });
                if let Some(m) = shown {
                    let mut text = format("The sensor has been between {} and {}", &[&write(m.least), &write(m.most)]);
                    if let Some(r) = reference {
                        text += &format(", the reference between {} and {}", &[&write(r.least), &write(r.most)]);
                    }
                    theme::note(ui, text);
                }
                self.stretch_row(ui, average_s, &stretch, steady);
                ui.add_space(4.);
                let ready = stretch.as_ref().is_ok_and(|s| s.full) && shown.is_some() && compared.is_some() && sensor.points.len() < model::MAX_POINTS;
                ui.horizontal_wrapped(|ui| {
                    if procerion_ui::primary(ui, ready, tr("Take the point")).clicked() || (ready && enter) {
                        if let (Some(s), Some(m), Some(r)) = (stretch.as_ref().ok(), shown, compared) {
                            sensor.points.push(Point { at: now_text(), sensor: m.mean, reference: r, seconds: s.seconds, from: s.from.clone() });
                            typed.clear();
                        }
                    }
                    theme::note(ui, tr("Take points at low, middle and high values to correct both the offset and the gain."));
                });
            });
            if sensor.points.is_empty() {
                return;
            }
            ui.add_space(8.);
            points_card(ui, sensor);
            ui.add_space(8.);
            correction_card(ui, sensor);
            ui.add_space(8.);
            ui.label(tr("Remark for the report"));
            ui.add(egui::TextEdit::multiline(&mut sensor.note).desired_rows(2).desired_width(f32::INFINITY).char_limit(2000));
        });
    }

    pub(crate) fn airflow_ui(&mut self, ui: &mut egui::Ui) {
        let mut own = std::mem::take(&mut self.commissioning);
        self.airflow(&mut own, ui);
        own.removing_dialog(ui.ctx());
        own.paste_dialog(ui.ctx());
        self.commissioning = own;
    }

    fn airflow(&mut self, own: &mut Commissioning, ui: &mut egui::Ui) {
        let new = |plan: &Plan| System {
            name: free_name(tr("System"), |n| plan.systems.iter().any(|s| s.name == n)),
            ..Default::default()
        };
        if own.plan.systems.is_empty() {
            let text = tr("List the valves of a ventilation system with their designed airflow, and measure them one by one. Studio shows which valve to change next and what the fan should do.");
            if crate::page::empty(
                ui,
                crate::icons::Icon::Trace,
                tr("No ventilation systems yet"),
                text,
                Some(tr("+ System")),
            ) {
                own.plan.systems.push(new(&own.plan));
                (own.system, own.outlet) = (0, 0);
            }
            return;
        }
        let names: Vec<_> = own
            .plan
            .systems
            .iter()
            .map(|s| (s.name.clone(), system_verdict(s)))
            .collect();
        let before = own.system;
        if choose(ui, &names, &mut own.system, tr("+ System"))
            && own.plan.systems.len() < model::MAX_SYSTEMS
        {
            let last = own.plan.systems.last().cloned().unwrap_or_default();
            own.plan.systems.push(System {
                outlets: Vec::new(),
                note: String::new(),
                name: new(&own.plan).name,
                ..last
            });
            own.system = own.plan.systems.len() - 1;
        }
        own.system = own.system.min(own.plan.systems.len() - 1);
        if own.system != before {
            own.outlet = 0;
            own.typed.clear();
        }
        let channels = self.measured_channels();
        let Commissioning {
            plan,
            system: index,
            outlet,
            typed,
            paste,
            removing,
            ..
        } = own;
        let Plan {
            average_s, systems, ..
        } = plan;
        let number = *index;
        let system = &mut systems[number];
        let title = system.name.clone();
        ui.push_id(("system", number), |ui| {
            ui.add_space(6.);
            procerion_ui::card_with(
                ui,
                tr("How it is measured"),
                |ui| {
                    if ui.button(tr("Remove…")).clicked() {
                        *removing = Some((false, title.clone()));
                    }
                },
                |ui| {
                    egui::Grid::new("system-setup").num_columns(2).spacing([12., 6.]).show(ui, |ui| {
                        ui.label(tr("Name"));
                        ui.add(theme::field(&mut system.name).desired_width(312.).char_limit(80));
                        ui.end_row();
                        ui.label(tr("Method"));
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut system.method, Method::Flow, tr("Airflow")).on_hover_text(tr("A flow hood or a vane, or the damper's own measurement"));
                            ui.radio_value(&mut system.method, Method::Pressure, tr("Pressure and k-factor")).on_hover_text(tr("The airflow is k times the square root of the pressure in Pa. The k-factor is in the valve's data sheet, often for each opening."));
                        });
                        ui.end_row();
                        ui.label(tr("Instrument"));
                        channel_choice(ui, "system-channel", &mut system.channel, &channels, Some(tr("Read off the instrument and typed")));
                        ui.end_row();
                        ui.label(tr("Unit"));
                        ui.horizontal(|ui| {
                            for unit in FlowUnit::ALL {
                                ui.radio_value(&mut system.unit, unit, unit.text());
                            }
                        });
                        ui.end_row();
                        ui.label(tr("Tolerance"));
                        ui.horizontal_wrapped(|ui| {
                            let percent = |ui: &mut egui::Ui, name: &str, value: &mut f64, hint: &str| {
                                ui.label(name);
                                ui.add(drag(value).range(0.0..=100.).speed(0.1).prefix("± ").suffix(" %")).on_hover_text(hint);
                            };
                            percent(ui, tr("Per valve"), &mut system.tolerance, tr("What the contract asks for"));
                            percent(ui, tr("in total"), &mut system.total_tolerance, tr("What the contract asks for"));
                            percent(ui, tr("The instrument itself"), &mut system.uncertainty, tr("From the instrument's data sheet or calibration. A deviation this near the tolerance is shown as not certain."));
                        });
                        ui.end_row();
                    });
                },
            );
            ui.add_space(8.);
            *outlet = (*outlet).min(system.outlets.len().saturating_sub(1));
            if !system.outlets.is_empty() {
                self.valve_card(ui, system, outlet, typed, average_s, &channels);
                ui.add_space(8.);
            }
            valves_card(ui, system, outlet, paste);
            if let Some(balance) = system.balance() {
                ui.add_space(8.);
                balance_card(ui, system, &balance);
            }
            ui.add_space(8.);
            ui.label(tr("Remark for the report"));
            ui.add(egui::TextEdit::multiline(&mut system.note).desired_rows(2).desired_width(f32::INFINITY).char_limit(2000));
        });
    }

    /// The valve being measured.
    fn valve_card(
        &self,
        ui: &mut egui::Ui,
        system: &mut System,
        chosen: &mut usize,
        typed: &mut String,
        average_s: &mut f64,
        channels: &[(String, String)],
    ) {
        let pressure = system.method == Method::Pressure;
        let given = channels
            .iter()
            .find(|(path, _)| *path == system.channel)
            .map(|(_, unit)| unit.as_str())
            .unwrap_or_default();
        let stretch = self.stretch(*average_s);
        let by_hand = system.channel.is_empty();
        let measured = stretch
            .as_ref()
            .ok()
            .filter(|_| !by_hand)
            .and_then(|s| self.mean(&system.channel, s));
        let wrong_unit = !by_hand
            && if pressure {
                model::pascal(0., given).is_none()
            } else {
                model::flow_in(system.unit, 0., given).is_none()
            };
        let value = if by_hand {
            model::number(typed).filter(|v| *v >= 0.)
        } else {
            measured.and_then(|m| {
                if pressure {
                    model::pascal(m.mean, given)
                } else {
                    model::flow_in(system.unit, m.mean, given)
                }
            })
        };
        let outlet = &system.outlets[*chosen];
        let k = outlet.k;
        let flow = value.and_then(|v| {
            if pressure {
                (k > 0.).then(|| k * v.max(0.).sqrt())
            } else {
                Some(v)
            }
        });
        let steady = measured.map(|m| m.drift.abs() <= m.mean.abs() * system.tolerance / 400.);
        let unit = system.unit.text();
        let room = if outlet.room.is_empty() {
            String::new()
        } else {
            format!(" · {}", outlet.room)
        };
        let (mut take, mut undo, mut enter) = (false, false, false);
        procerion_ui::card(
            ui,
            &format("Measuring now: {}", &[&format!("{}{room}", outlet.name)]),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if by_hand {
                        enter = typed_field(ui, typed, if pressure { "Pa" } else { unit });
                        ui.add_space(18.);
                    } else if pressure {
                        figure(
                            ui,
                            tr("Pressure"),
                            value.map(|v| format!("{v:.1} Pa")),
                            theme::text(),
                        );
                    }
                    if pressure || !by_hand {
                        figure(
                            ui,
                            tr("Airflow"),
                            flow.map(|v| format!("{} {unit}", flow_text(v))),
                            theme::text(),
                        );
                    }
                    figure(
                        ui,
                        tr("Designed"),
                        (outlet.design > 0.)
                            .then(|| format!("{} {unit}", flow_text(outlet.design))),
                        theme::muted(),
                    );
                    let ratio = flow
                        .filter(|_| outlet.design > 0.)
                        .map(|v| v / outlet.design);
                    let tint = ratio.map_or(theme::text(), |r| {
                        verdict_color(verdict(
                            (r - 1.) * 100.,
                            system.tolerance,
                            system.uncertainty * r,
                        ))
                    });
                    figure(
                        ui,
                        tr("Of the design"),
                        ratio.map(|r| format!("{:.0} %", r * 100.)),
                        tint,
                    );
                });
                if wrong_unit {
                    ui.colored_label(
                        theme::warning(),
                        format(
                            "The channel is in {}, which is not {}.",
                            &[
                                given,
                                if pressure {
                                    tr("a pressure")
                                } else {
                                    tr("an airflow")
                                },
                            ],
                        ),
                    );
                }
                if pressure && k <= 0. {
                    ui.colored_label(
                        theme::warning(),
                        tr("Give the valve its k-factor in the table."),
                    );
                }
                if !by_hand {
                    self.stretch_row(ui, average_s, &stretch, steady);
                }
                ui.add_space(4.);
                let ready = flow.is_some() && (by_hand || stretch.as_ref().is_ok_and(|s| s.full));
                ui.horizontal_wrapped(|ui| {
                    take = procerion_ui::primary(ui, ready, tr("Take the reading")).clicked()
                        || (ready && enter);
                    undo = ui
                        .add_enabled(
                            !outlet.readings.is_empty(),
                            egui::Button::new(tr("Undo the last reading")),
                        )
                        .clicked();
                });
            },
        );
        if undo {
            system.outlets[*chosen].readings.pop();
        }
        if let (true, Some(flow)) = (take, flow) {
            let from = stretch.as_ref().ok().filter(|_| !by_hand);
            system.outlets[*chosen].take(Reading {
                at: now_text(),
                flow,
                seconds: from.map_or(0., |s| s.seconds),
                pressure: value.filter(|_| pressure),
                k: pressure.then_some(k),
                from: from.map(|s| s.from.clone()).unwrap_or_default(),
            });
            typed.clear();
            // On to the next one without a reading.
            let count = system.outlets.len();
            if let Some(next) = (1..count)
                .map(|n| (*chosen + n) % count)
                .find(|n| system.outlets[*n].readings.is_empty())
            {
                *chosen = next;
            }
        }
    }

    /// The panel `scope.commissioning`: what the report has, and the report.
    pub(crate) fn commissioning_ui(&mut self, ui: &mut egui::Ui) {
        let own = &mut self.commissioning;
        let plan = &mut own.plan;
        let anything = plan.sensors.iter().any(|s| !s.points.is_empty())
            || plan
                .systems
                .iter()
                .any(|s| s.outlets.iter().any(|o| !o.readings.is_empty()));
        ui.horizontal_wrapped(|ui| {
            let ready = anything && !own.exporter.busy();
            if procerion_ui::primary(ui, ready, tr("PDF report…")).clicked() {
                own.wanted = Some(Export::Pdf);
            }
            for (label, what) in [("HTML…", Export::Html), ("CSV…", Export::Csv)] {
                if ui.add_enabled(anything, egui::Button::new(label)).clicked() {
                    own.wanted = Some(what);
                }
            }
        });
        own.exporter.show_status(ui);
        if !own.message.is_empty() {
            ui.label(&own.message);
        }
        if !anything {
            theme::note(
                ui,
                tr("The report has the sensors and the valves you have taken readings of."),
            );
        }
        ui.add_space(6.);
        egui::Grid::new("commissioning-results")
            .num_columns(2)
            .spacing([12., 4.])
            .show(ui, |ui| {
                let results = plan
                    .sensors
                    .iter()
                    .map(|s| (&s.name, s.verdict()))
                    .chain(plan.systems.iter().map(|s| (&s.name, system_verdict(s))));
                for (name, verdict) in results {
                    ui.label(name);
                    ui.colored_label(
                        verdict.map_or(theme::muted(), verdict_color),
                        verdict.map_or(tr("Not measured"), verdict_text),
                    );
                    ui.end_row();
                }
            });
        ui.add_space(6.);
        ui.label(tr("Measured by"));
        ui.add(
            theme::field(&mut plan.by)
                .desired_width(f32::INFINITY)
                .char_limit(120),
        );
        ui.add_space(4.);
        ui.label(tr("Instruments used"));
        let mut remove = None;
        egui::Grid::new("commissioning-equipment")
            .num_columns(4)
            .spacing([6., 4.])
            .show(ui, |ui| {
                if !plan.equipment.is_empty() {
                    for (title, width) in [
                        (tr("Make and model"), 130.),
                        (tr("Serial number"), 90.),
                        (tr("Calibrated"), 80.),
                    ] {
                        ui.scope(|ui| {
                            ui.set_min_width(width);
                            theme::column(ui, title);
                        });
                    }
                    ui.end_row();
                }
                for (n, e) in plan.equipment.iter_mut().enumerate() {
                    for (text, width) in [
                        (&mut e.name, 130.),
                        (&mut e.serial, 90.),
                        (&mut e.calibrated, 80.),
                    ] {
                        ui.add(theme::field(text).desired_width(width).char_limit(80));
                    }
                    if procerion_ui::cross(ui, tr("Remove")).clicked() {
                        remove = Some(n);
                    }
                    ui.end_row();
                }
            });
        if let Some(n) = remove {
            plan.equipment.remove(n);
        }
        if ui
            .add_enabled(
                plan.equipment.len() < model::MAX_EQUIPMENT,
                egui::Button::new(tr("+ Instrument")),
            )
            .clicked()
        {
            plan.equipment.push(Equipment::default());
        }
        ui.add_space(4.);
        ui.label(tr("Notes"));
        ui.add(
            egui::TextEdit::multiline(&mut plan.notes)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .char_limit(4000),
        );
        theme::note(
            ui,
            tr("Customer and site come from the project information."),
        );
    }
}

/// How a whole system stands: the worst of its valves and the total; none before all are measured.
pub(crate) fn system_verdict(system: &System) -> Option<Verdict> {
    let balance = system.balance()?;
    if matches!(balance.next, Next::Measure(_)) {
        return None;
    }
    system
        .outlets
        .iter()
        .filter_map(|o| system.verdict(o))
        .chain([balance.total])
        .max_by_key(|v| *v as u8)
}

fn points_card(ui: &mut egui::Ui, sensor: &mut Sensor) {
    procerion_ui::card(ui, tr("Points"), |ui| {
        let places = decimals(sensor.tolerance);
        let mut remove = None;
        procerion_ui::wide_table::scroll(ui, "sensor-points", f32::INFINITY, |ui| {
            egui::Grid::new("sensor-points")
                .num_columns(6)
                .striped(true)
                .spacing([18., 4.])
                .show(ui, |ui| {
                    for title in [
                        tr("Time"),
                        tr("Reference"),
                        tr("Føler"),
                        tr("Deviation"),
                        "",
                        "",
                    ] {
                        theme::column(ui, title);
                    }
                    ui.end_row();
                    for (n, p) in sensor.points.iter().enumerate() {
                        let v = verdict(p.deviation(), sensor.tolerance, sensor.uncertainty);
                        let time = ui.label(&p.at);
                        if !p.from.is_empty() {
                            time.on_hover_text(&p.from);
                        }
                        ui.label(format!("{:.places$}", p.reference));
                        ui.label(format!("{:.places$}", p.sensor));
                        ui.colored_label(verdict_color(v), format!("{:+.places$}", p.deviation()));
                        ui.colored_label(verdict_color(v), verdict_text(v));
                        if procerion_ui::cross(ui, tr("Remove")).clicked() {
                            remove = Some(n);
                        }
                        ui.end_row();
                    }
                });
        });
        if let Some(n) = remove {
            sensor.points.remove(n);
        }
        if !sensor.points.is_empty() {
            picture(ui, "deviation", 230., &deviation_chart(sensor));
        }
    });
}

/// What the correction is and how far it can be trusted, as sentences.
pub(crate) fn correction_text(sensor: &Sensor, number: Numbers) -> Vec<String> {
    let Some(c) = sensor.correction() else {
        return Vec::new();
    };
    let places = decimals(sensor.tolerance);
    let left = number(format!("± {:.places$}", c.left));
    let mut lines = Vec::new();
    lines.push(if sensor.doubt(&c) {
        format("A straight line does not make the sensor right: {} {} are left. Look at the sensor, its place and its wiring before correcting it.", &[&left, &sensor.unit])
    } else if sensor.verdict() == Some(Verdict::Within) {
        tr("The sensor is within the tolerance and needs no correction.").into()
    } else if c.tested {
        format("After the correction the points are within {} {}.", &[&left, &sensor.unit])
    } else {
        tr("The correction goes through every point, so nothing tests it yet. Take one more to see that it holds.").into()
    });
    if !c.line {
        lines.push(tr("Only the offset is corrected: the points are too near each other to tell the gain.").into());
    }
    lines
}

fn correction_card(ui: &mut egui::Ui, sensor: &mut Sensor) {
    let Some(c) = sensor.correction() else { return };
    procerion_ui::card(ui, tr("Correction"), |ui| {
        for line in correction_text(sensor, |n| n) {
            ui.label(line);
        }
        if sensor.doubt(&c) {
            return;
        }
        ui.add_space(4.);
        let statement = sensor.statement(&c);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&statement).monospace());
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(statement.clone());
            }
        });
        theme::note(ui, tr("One line of ST after the program has scaled the sensor. Studio changes nothing by itself."));
        ui.add_space(4.);
        let mut use_range = sensor.range.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut use_range, tr("Or change the scaling")).on_hover_text(tr("Give what the PLC scales the sensor's lowest and highest signal to now, and get the values to use instead")).changed() {
                sensor.range = use_range.then_some([0., 100.]);
            }
            if let Some([low, high]) = &mut sensor.range {
                ui.add(drag(low).speed(0.1));
                ui.label("–");
                ui.add(drag(high).speed(0.1));
            }
            if let Some([low, high]) = sensor.new_range(&c) {
                let places = decimals(sensor.tolerance) + 1;
                ui.label("→");
                ui.label(RichText::new(format!("{low:.places$} – {high:.places$} {}", sensor.unit)).strong());
            }
        });
        if use_range {
            theme::note(ui, tr("Use one of the two, not both."));
        }
    });
}

fn valves_card(
    ui: &mut egui::Ui,
    system: &mut System,
    chosen: &mut usize,
    paste: &mut Option<(String, String)>,
) {
    let unit = system.unit.text();
    let pressure = system.method == Method::Pressure;
    let mut remove = None;
    let mut add = false;
    let title = tr("Valves");
    procerion_ui::card_with(
        ui,
        title,
        |ui| {
            if ui
                .button(tr("Paste list…"))
                .on_hover_text(tr("From a spreadsheet: valve, room, airflow and k-factor"))
                .clicked()
            {
                *paste = Some(Default::default());
            }
            add = ui.button(tr("+ Valve")).clicked();
        },
        |ui| {
            if system.outlets.is_empty() {
                theme::note(ui, tr("Add the valves with their designed airflow, or paste them from a spreadsheet."));
                return;
            }
            let balance = system.balance();
            procerion_ui::wide_table::scroll(ui, "valves", f32::INFINITY, |ui| {
                egui::Grid::new("valves").striped(true).spacing([10., 4.]).show(ui, |ui| {
                    let mut titles = vec![(String::new(), 0.), (tr("Valve").into(), 80.), (tr("Room").into(), 110.), (format!("{} [{unit}]", tr("Designed")), 0.)];
                    if pressure {
                        titles.push(("k".into(), 0.));
                    }
                    titles.extend([(tr("Position").into(), 70.), (tr("As found").into(), 0.), (tr("Now").into(), 0.), ("%".into(), 0.), (String::new(), 0.)]);
                    for (title, width) in &titles {
                        ui.scope(|ui| {
                            ui.set_min_width(*width);
                            theme::column(ui, title);
                        });
                    }
                    ui.end_row();
                    for n in 0..system.outlets.len() {
                        let v = system.verdict(&system.outlets[n]);
                        let outlet = &mut system.outlets[n];
                        ui.radio_value(chosen, n, "").on_hover_text(tr("Measure this valve"));
                        ui.add(theme::field(&mut outlet.name).desired_width(92.).char_limit(40));
                        ui.add(theme::field(&mut outlet.room).desired_width(122.).char_limit(60));
                        ui.add(drag(&mut outlet.design).range(0.0..=1e7));
                        if pressure {
                            ui.add(drag(&mut outlet.k).range(0.0..=1e5).speed(0.1)).on_hover_text(tr("For the valve's opening now. Readings already taken keep the k-factor they had."));
                        }
                        ui.add(theme::field(&mut outlet.position).desired_width(82.).char_limit(30)).on_hover_text(tr("How the valve stands, such as its opening in mm or its scale"));
                        let show = |r: &Reading| {
                            let how = match (r.pressure, r.k) {
                                (Some(p), Some(k)) => format!("\n{p:.1} Pa, k = {k}"),
                                _ => String::new(),
                            };
                            (flow_text(r.flow), format!("{}{how}", r.at))
                        };
                        for reading in [outlet.found().filter(|_| outlet.readings.len() > 1), outlet.left()] {
                            match reading.map(show) {
                                Some((text, hover)) => ui.label(text).on_hover_text(hover),
                                None => ui.label(""),
                            };
                        }
                        match (outlet.ratio(), v) {
                            (Some(ratio), Some(v)) => {
                                let index = balance.as_ref().is_some_and(|b| b.index == n) && system.outlets.len() > 1;
                                let text = RichText::new(format!("{:.0}{}", ratio * 100., if index { " ▼" } else { "" })).color(verdict_color(v)).strong();
                                let hint = if index { tr("Gets the least beside its design: this valve stays fully open.") } else { verdict_text(v) };
                                ui.label(text).on_hover_text(hint)
                            }
                            _ => ui.label(""),
                        };
                        if procerion_ui::cross(ui, tr("Remove")).clicked() {
                            remove = Some(n);
                        }
                        ui.end_row();
                    }
                });
            });
        },
    );
    if add && system.outlets.len() < model::MAX_OUTLETS {
        let name = (1..)
            .map(|n| format!("V-{n:02}"))
            .find(|name| !system.outlets.iter().any(|o| o.name == *name))
            .unwrap_or_default();
        system.outlets.push(Outlet {
            name,
            ..Default::default()
        });
    }
    if let Some(n) = remove {
        system.outlets.remove(n);
    }
}

fn balance_card(ui: &mut egui::Ui, system: &System, balance: &model::Balance) {
    procerion_ui::card(ui, tr("Next step"), |ui| {
        let done = balance.next == Next::Done;
        ui.label(
            RichText::new(next_text(system, balance.next, |n| n))
                .strong()
                .color(if done {
                    theme::success()
                } else {
                    theme::text()
                }),
        );
        if let Next::Fan(times) = balance.next {
            theme::note(ui, format("After the fan laws, with every damper as it is: the pressure changes × {} and the power about × {}. Check that the motor can take it.", &[&format!("{:.2}", times.powi(2)), &format!("{:.2}", times.powi(3))]));
        }
        ui.add_space(4.);
        let unit = system.unit.text();
        ui.horizontal_wrapped(|ui| {
            ui.label(format(
                "In total {} of {} {}",
                &[&flow_text(balance.flow), &flow_text(balance.design), unit],
            ));
            ui.colored_label(
                verdict_color(balance.total),
                format!("{:.0} %", balance.common * 100.),
            )
            .on_hover_text(verdict_text(balance.total));
        });
        picture(ui, "ratios", 210., &ratio_bars(system));
    });
}

impl Commissioning {
    fn removing_dialog(&mut self, ctx: &egui::Context) {
        let Some((sensor, name)) = self.removing.clone() else {
            return;
        };
        let mut open = true;
        let mut remove = false;
        procerion_ui::dialog(ctx, &format("Remove {}?", &[&name]), 380., |ui| {
            ui.label(tr("The readings go with it."));
            procerion_ui::dialog_buttons(ui, |ui| {
                remove = procerion_ui::danger(ui, true, tr("Remove")).clicked();
                open = !ui.button(tr("Cancel")).clicked();
            });
        });
        if remove {
            if sensor && self.sensor < self.plan.sensors.len() {
                self.plan.sensors.remove(self.sensor);
                self.sensor = self.sensor.saturating_sub(1);
            } else if !sensor && self.system < self.plan.systems.len() {
                self.plan.systems.remove(self.system);
                self.system = self.system.saturating_sub(1);
            }
            self.typed.clear();
        }
        if remove || !open {
            self.removing = None;
        }
    }

    fn paste_dialog(&mut self, ctx: &egui::Context) {
        let Some((mut text, mut problem)) = self.paste.take() else {
            return;
        };
        let (mut add, mut close) = (false, false);
        procerion_ui::dialog(ctx, tr("Paste a list of valves"), 520., |ui| {
            ui.label(tr("One line per valve: valve, room, designed airflow and, if you have it, the k-factor. Copy the columns from a spreadsheet, or write ; between them."));
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(12)
                    .desired_width(f32::INFINITY)
                    .hint_text(theme::hint("TV-01; 101; 90; 12,5")),
            );
            if !problem.is_empty() {
                ui.colored_label(theme::error(), &problem);
            }
            procerion_ui::dialog_buttons(ui, |ui| {
                add = procerion_ui::primary(ui, !text.trim().is_empty(), tr("Add the valves"))
                    .clicked();
                close = ui.button(tr("Cancel")).clicked();
            });
        });
        if add {
            match (model::pasted(&text), self.plan.systems.get_mut(self.system)) {
                (Ok(mut new), Some(system)) => {
                    new.truncate(model::MAX_OUTLETS - system.outlets.len().min(model::MAX_OUTLETS));
                    system.outlets.extend(new);
                    close = true;
                }
                (Err(why), _) => problem = why,
                _ => close = true,
            }
        }
        if !close {
            self.paste = Some((text, problem));
        }
    }
}

impl crate::Studio {
    /// The report a panel asked for: it needs the project's information and a file.
    pub(crate) fn commissioning_requests(&mut self) {
        let Some(what) = self.current_runtime_mut().scope.commissioning.wanted.take() else {
            return;
        };
        let mut head = crate::commissioning_report::Head {
            date: now_text(),
            ..Default::default()
        };
        if let Some(about) = &self.project_info {
            head.project = about.name.clone();
            head.customer = about.customer.clone();
            head.site = about.site.clone();
            head.responsible = about.responsible.clone();
        }
        let own = &mut self.current_runtime_mut().scope.commissioning;
        let (extension, text) = match what {
            Export::Csv => ("csv", crate::commissioning_report::csv(&own.plan)),
            Export::Html => ("html", crate::commissioning_report::html(&head, &own.plan)),
            Export::Pdf => ("pdf", crate::commissioning_report::html(&head, &own.plan)),
        };
        own.message.clear();
        let file = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(format!("{}.{extension}", tr("commissioning")))
            .save_file();
        let Some(path) = file.map(|p| p.with_extension(extension)) else {
            return;
        };
        let done = if what == Export::Pdf {
            let name = if head.project.is_empty() {
                tr("Commissioning report").to_owned()
            } else {
                head.project
            };
            own.exporter.start(text, path, name).map(|()| String::new())
        } else {
            std::fs::write(&path, text)
                .map(|()| format("Report exported: {}", &[&path.display().to_string()]))
                .map_err(|e| e.to_string())
        };
        own.message = done.unwrap_or_else(|why| format("Report export failed: {}", &[&why]));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::commissioning::tests::system;

    pub(crate) fn plan() -> Plan {
        let point = |sensor, reference| Point {
            at: "2026-12-29 10:15".into(),
            sensor,
            reference,
            seconds: 10.,
            ..Default::default()
        };
        let mut supply = system(&[
            (90., 121.),
            (90., 84.),
            (180., 150.),
            (60., 63.),
            (120., 96.),
        ]);
        supply.name = "360.001 supply".into();
        supply
            .outlets
            .iter_mut()
            .zip([
                "Office 101",
                "Office 102",
                "Meeting 103",
                "Copy room",
                "Corridor",
            ])
            .for_each(|(o, room)| o.room = room.into());
        supply.outlets[0].take(Reading {
            at: "2026-12-29 11:02".into(),
            flow: 101.,
            seconds: 10.,
            ..Default::default()
        });
        Plan {
            by: "A. Technician".into(),
            equipment: vec![Equipment {
                name: "Air meter".into(),
                serial: "1234".into(),
                calibrated: "2026-03".into(),
            }],
            sensors: vec![
                Sensor {
                    name: "Supply <RT401>".into(),
                    channel: "MAIN.SPEED".into(),
                    unit: "°C".into(),
                    tolerance: 0.5,
                    uncertainty: 0.1,
                    range: Some([-50., 50.]),
                    points: vec![point(5.9, 5.), point(21.1, 20.), point(41.4, 40.)],
                    ..Default::default()
                },
                Sensor {
                    name: "Extract RT501".into(),
                    channel: "MAIN.LEVEL".into(),
                    unit: "°C".into(),
                    ..Default::default()
                },
            ],
            systems: vec![supply],
            ..Default::default()
        }
    }

    pub(crate) fn scope(view: &'static str) -> Scope {
        let mut scope = Scope::default();
        scope.configure(Some(&crate::scope::tests_artifact()));
        for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT")] {
            scope.add(path, kind);
        }
        let mut data = crate::scope::tests_block(4000);
        data.values.truncate(2);
        // A steady temperature and airflow with some noise.
        let noise = |n: usize, size: f64| ((n * 7919) % 101) as f64 / 50. * size - size;
        for (n, v) in data.values[0].iter_mut().enumerate() {
            *v = 21.3 + noise(n, 0.08);
        }
        for (n, v) in data.values[1].iter_mut().enumerate() {
            *v = 88. + noise(n, 2.);
        }
        scope.feed_for_test(data);
        scope.commissioning.plan = plan();
        scope.general_view_for_test(view);
        scope
    }

    fn run(ctx: &egui::Context, scope: &mut Scope, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600., 2600.),
            )),
            events,
            ..Default::default()
        };
        procerion_ui::preview::run(ctx, input, |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| scope.show(ui, &["Fast".into()], true, false));
        })
    }

    fn texts(shape: &egui::Shape, found: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => {
                found.push((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
            }
            egui::Shape::Vec(list) => list.iter().for_each(|s| texts(s, found)),
            _ => {}
        }
    }

    /// Clicks the text `label`.
    fn click(ctx: &egui::Context, scope: &mut Scope, label: &str) {
        run(ctx, scope, vec![]);
        let output = run(ctx, scope, vec![]);
        let mut found = Vec::new();
        output
            .shapes
            .iter()
            .for_each(|s| texts(&s.shape, &mut found));
        let at = found
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("{label} is not shown: {found:?}"))
            .1;
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(ctx, scope, vec![egui::Event::PointerMoved(at)]);
        run(ctx, scope, vec![button(true)]);
        run(ctx, scope, vec![button(false)]);
    }

    #[test]
    fn a_point_is_the_mean_of_both_channels() {
        let ctx = egui::Context::default();
        let mut scope = scope("sensors");
        let sensor = &mut scope.commissioning.plan.sensors[0];
        (sensor.reference, sensor.uncertainty) = ("MAIN.LEVEL".into(), 0.);
        sensor.points.clear();
        click(&ctx, &mut scope, tr("Take the point"));
        let points = &scope.commissioning.plan.sensors[0].points;
        assert_eq!(points.len(), 1);
        assert!(
            (points[0].sensor - 21.3).abs() < 0.02 && (points[0].reference - 88.).abs() < 0.2,
            "{points:?}"
        );
        assert!((points[0].seconds - 10.).abs() < 0.1 && points[0].from.is_empty());
    }

    #[test]
    fn a_reading_goes_to_the_chosen_valve_and_on_to_the_next_without_one() {
        let ctx = egui::Context::default();
        let mut scope = scope("airflow");
        let system = &mut scope.commissioning.plan.systems[0];
        (system.channel, system.method) = ("MAIN.LEVEL".into(), Method::Pressure);
        system
            .outlets
            .iter_mut()
            .for_each(|o| (o.k, o.readings) = (9., Vec::new()));
        click(&ctx, &mut scope, tr("Take the reading"));
        let own = &scope.commissioning;
        let reading = own.plan.systems[0].outlets[0].left().expect("a reading");
        assert!(
            (reading.flow - 9. * 88_f64.sqrt()).abs() < 0.5 && reading.k == Some(9.),
            "{reading:?}"
        );
        assert_eq!(own.outlet, 1);
        // Read off and typed, with a decimal comma.
        scope.commissioning.plan.systems[0].channel.clear();
        scope.commissioning.typed = "100,0".into();
        click(&ctx, &mut scope, tr("Take the reading"));
        let own = &mut scope.commissioning;
        assert_eq!(
            own.plan.systems[0].outlets[1]
                .readings
                .pop()
                .expect("typed")
                .flow,
            90.
        );
        assert!(own.outlet == 2 && own.typed.is_empty());
        (own.outlet, own.plan.systems[0].channel) = (1, "MAIN.LEVEL".into());
        // The end of a recording that has stopped is not now.
        scope.stop_for_test();
        click(&ctx, &mut scope, tr("Take the reading"));
        assert!(scope.commissioning.plan.systems[0].outlets[1]
            .readings
            .is_empty());
        scope.set_cursors_for_test(2., 6.);
        click(&ctx, &mut scope, tr("Take the reading"));
        let reading = scope.commissioning.plan.systems[0].outlets[1]
            .left()
            .expect("between the cursors");
        assert!((reading.seconds - 4.).abs() < 0.05, "{reading:?}");
    }

    #[test]
    fn holes_give_no_mean_and_a_drift_is_seen() {
        assert_eq!(mean_of(&[]), None);
        assert_eq!(mean_of(&[1., f64::NAN, f64::NAN]), None);
        let m = mean_of(&[1., 1., 3., 3.]).unwrap();
        assert_eq!((m.mean, m.least, m.most, m.drift), (2., 1., 3., 2.));
    }

    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_commissioning() {
        let folder = procerion_ui::preview::folder().expect("PROCERION_UI_PREVIEW");
        tr("Lagre");
        for language in crate::ui_preview::languages() {
            assert!(procerion_i18n::set_code(&language));
            for (theme, colours) in [("dark", theme::Theme::Dark), ("light", theme::Theme::Green)] {
                for (view, report) in [("sensors", false), ("airflow", false), ("airflow", true)] {
                    let ctx = egui::Context::default();
                    theme::set_for_test(&ctx, colours);
                    let mut scope = scope(view);
                    scope.commissioning.plan.systems[0].channel = "MAIN.LEVEL".into();
                    if report {
                        scope.only_panel_for_test("scope.commissioning");
                    }
                    let name = if report { "report" } else { view };
                    let picture =
                        crate::ui_preview::render(&ctx, egui::vec2(1600., 1500.), |ctx| {
                            egui::CentralPanel::default()
                                .show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                        });
                    std::fs::write(
                        folder.join(format!("{name}-{theme}-{language}.svg")),
                        picture,
                    )
                    .unwrap();
                }
            }
            let head = crate::commissioning_report::Head {
                project: "Plant".into(),
                customer: "Customer".into(),
                site: "Site".into(),
                responsible: "Responsible".into(),
                date: "2026-12-29 12:00".into(),
            };
            std::fs::write(
                folder.join(format!("commissioning-{language}.html")),
                crate::commissioning_report::html(&head, &plan()),
            )
            .unwrap();
        }
    }
}
