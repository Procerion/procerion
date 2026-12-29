//! The commissioning report for the customer (Studio 0.999.373), in the language Studio is in:
//! a page of HTML that stands alone, which also becomes the PDF, and a CSV file with every reading.
use crate::commissioning::{
    decimals, verdict, FlowUnit, Method, Next, Plan, Sensor, System, Verdict,
};
use crate::commissioning_ui::{
    correction_text, flow_text, next_text, system_verdict, verdict_text,
};
use crate::i18n::{format, tr};
use std::fmt::Write;

/// What the project says about itself.
#[derive(Clone, Debug, Default)]
pub struct Head {
    pub project: String,
    pub customer: String,
    pub site: String,
    pub responsible: String,
    pub date: String,
}

const STYLE: &str = "@page{size:A4;margin:16mm}*{box-sizing:border-box}body{font:14px/1.45 'Segoe UI',system-ui,sans-serif;color:#1c2430;max-width:960px;margin:24px auto;padding:0 16px}\
@media print{body{margin:0;padding:0;font-size:11.5px}}h1{font-size:1.9em;margin:0 0 .2em}h2{font-size:1.3em;margin:1.6em 0 .4em;border-bottom:2px solid #1f6f8b;padding-bottom:.2em}h3{font-size:1.05em;margin:1.2em 0 .3em}\
table{border-collapse:collapse;width:100%;margin:.5em 0}th,td{text-align:left;padding:.3em .6em;border-bottom:1px solid #d5dbe2;vertical-align:top}th{color:#55606e;font-weight:600}td.n,th.n{text-align:right;font-variant-numeric:tabular-nums}\
tr,.keep{break-inside:avoid}thead{display:table-header-group}table.head{width:auto}table.head th{padding-left:0}td .track{margin-top:.35em}.within{color:#1d7a3e}.unsure{color:#a05a00}.outside{color:#b3261e}.within,.unsure,.outside{font-weight:600}\
p.note{white-space:pre-wrap}code{background:#eef2f5;padding:.15em .4em}.track{position:relative;height:9px;background:#e6ebf0;min-width:110px}.fill{position:absolute;left:0;top:0;bottom:0}.mark{position:absolute;top:-3px;bottom:-3px;width:2px;background:#1c2430}\
.sign{display:flex;gap:40px;margin-top:48px;break-inside:avoid}.sign div{flex:1;border-top:1px solid #1c2430;padding-top:.3em;color:#55606e}";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A number as the language writes it.
fn local(number: String) -> String {
    if crate::i18n::code() == "en" {
        number
    } else {
        number.replace('.', ",")
    }
}

fn class(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Within => "within",
        Verdict::Unsure => "unsure",
        Verdict::Outside => "outside",
    }
}

fn result(verdict: Option<Verdict>) -> String {
    match verdict {
        Some(v) => format!(
            "<span class=\"{}\">{}</span>",
            class(v),
            escape(verdict_text(v))
        ),
        None => escape(tr("Not measured")),
    }
}

/// The heading of a table; `>` first in a name puts the column to the right.
fn heading(out: &mut String, names: &[&str]) {
    out.push_str("<table><thead><tr>");
    for name in names {
        let _ = match name.strip_prefix('>') {
            Some(name) => write!(out, "<th class=\"n\">{}</th>", escape(name)),
            None => write!(out, "<th>{}</th>", escape(name)),
        };
    }
    out.push_str("</tr></thead><tbody>");
}

fn right(name: &str) -> String {
    format!(">{name}")
}

fn measured_sensors(plan: &Plan) -> impl Iterator<Item = &Sensor> {
    plan.sensors.iter().filter(|s| !s.points.is_empty())
}

fn measured_systems(plan: &Plan) -> impl Iterator<Item = &System> {
    plan.systems
        .iter()
        .filter(|s| s.outlets.iter().any(|o| !o.readings.is_empty()))
}

pub fn html(head: &Head, plan: &Plan) -> String {
    let title = tr("Commissioning report");
    let mut out = format!("<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title><style>{STYLE}</style></head><body><h1>{}</h1><table class=\"head\"><tbody>", crate::i18n::code(), escape(title), escape(title));
    for (name, value) in [
        (tr("Project"), &head.project),
        (tr("Customer"), &head.customer),
        (tr("Site"), &head.site),
        (tr("Responsible"), &head.responsible),
        (tr("Measured by"), &plan.by),
        (tr("Report made"), &head.date),
    ] {
        if !value.is_empty() {
            let _ = write!(
                out,
                "<tr><th>{}</th><td>{}</td></tr>",
                escape(name),
                escape(value)
            );
        }
    }
    out.push_str("</tbody></table>");

    let _ = write!(out, "<h2>{}</h2>", escape(tr("Results")));
    heading(&mut out, &[tr("What was checked"), tr("Result")]);
    let results = measured_sensors(plan)
        .map(|s| (&s.name, s.verdict()))
        .chain(measured_systems(plan).map(|s| (&s.name, system_verdict(s))));
    for (name, verdict) in results {
        let _ = write!(
            out,
            "<tr><td>{}</td><td>{}</td></tr>",
            escape(name),
            result(verdict)
        );
    }
    out.push_str("</tbody></table>");
    if !plan.notes.trim().is_empty() {
        let _ = write!(out, "<p class=\"note\">{}</p>", escape(plan.notes.trim()));
    }

    let equipment: Vec<_> = plan
        .equipment
        .iter()
        .filter(|e| !e.name.trim().is_empty())
        .collect();
    if !equipment.is_empty() {
        let _ = write!(out, "<h2>{}</h2>", escape(tr("Instruments used")));
        heading(
            &mut out,
            &[tr("Make and model"), tr("Serial number"), tr("Calibrated")],
        );
        for e in equipment {
            let _ = write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&e.name),
                escape(&e.serial),
                escape(&e.calibrated)
            );
        }
        out.push_str("</tbody></table>");
    }
    if measured_sensors(plan).next().is_some() {
        let _ = write!(
            out,
            "<h2>{}</h2>",
            escape(tr("Sensors against a reference"))
        );
        measured_sensors(plan).for_each(|s| sensor(&mut out, s));
    }
    if measured_systems(plan).next().is_some() {
        let _ = write!(out, "<h2>{}</h2>", escape(tr("Airflow")));
        measured_systems(plan).for_each(|s| system(&mut out, s));
    }
    let _ = write!(
        out,
        "<div class=\"sign\"><div>{}</div><div>{}</div></div></body></html>",
        escape(tr("Date and signature, contractor")),
        escape(tr("Date and signature, customer"))
    );
    out
}

fn uncertainty(text: &str) -> String {
    format(". The instrument itself: {}", &[text])
}

fn sensor(out: &mut String, s: &Sensor) {
    let places = decimals(s.tolerance);
    let _ = write!(
        out,
        "<h3>{} — {}</h3>",
        escape(&s.name),
        result(s.verdict())
    );
    let mut limits = format(
        "Tolerance ± {} {}",
        &[&local(s.tolerance.to_string()), &s.unit],
    );
    if s.uncertainty > 0. {
        limits += &uncertainty(&format!(
            "± {} {}",
            local(s.uncertainty.to_string()),
            s.unit
        ));
    }
    let _ = write!(out, "<p>{}</p>", escape(&limits));
    let unit = if s.unit.is_empty() {
        String::new()
    } else {
        format!(" [{}]", s.unit)
    };
    let column = |name: &str| right(&format!("{name}{unit}"));
    heading(
        out,
        &[
            tr("Time"),
            &column(tr("Reference")),
            &column(tr("Føler")),
            &column(tr("Deviation")),
            tr("Result"),
        ],
    );
    for p in &s.points {
        let v = verdict(p.deviation(), s.tolerance, s.uncertainty);
        let _ = write!(out, "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td></tr>", escape(&p.at), local(format!("{:.places$}", p.reference)), local(format!("{:.places$}", p.sensor)), local(format!("{:+.places$}", p.deviation())), result(Some(v)));
    }
    out.push_str("</tbody></table>");
    for line in correction_text(s, local) {
        let _ = write!(out, "<p>{}</p>", escape(&line));
    }
    // A sensor that is right keeps what it has.
    if let Some(c) = s
        .correction()
        .filter(|c| !s.doubt(c) && s.verdict() != Some(Verdict::Within))
    {
        let _ = write!(
            out,
            "<p>{}: <code>{}</code>",
            escape(tr("Proposed correction")),
            escape(&s.statement(&c))
        );
        if let (Some([a, b]), Some([low, high])) = (s.range, s.new_range(&c)) {
            let places = places + 1;
            let _ = write!(
                out,
                "<br>{}",
                escape(&format(
                    "or the scaling {} instead of {}",
                    &[
                        &format!(
                            "{} {}",
                            local(format!("{low:.places$} – {high:.places$}")),
                            s.unit
                        ),
                        &format!("{} {}", local(format!("{a} – {b}")), s.unit)
                    ]
                ))
            );
        }
        out.push_str("</p>");
    }
    if !s.note.trim().is_empty() {
        let _ = write!(out, "<p class=\"note\">{}</p>", escape(s.note.trim()));
    }
}

fn system(out: &mut String, s: &System) {
    let unit = s.unit.text();
    let _ = write!(
        out,
        "<h3>{} — {}</h3>",
        escape(&s.name),
        result(system_verdict(s))
    );
    let mut limits = format(
        "Tolerance ± {} % per valve and ± {} % in total",
        &[
            &local(s.tolerance.to_string()),
            &local(s.total_tolerance.to_string()),
        ],
    );
    if s.uncertainty > 0. {
        limits += &uncertainty(&format!("± {} %", local(s.uncertainty.to_string())));
    }
    if s.method == Method::Pressure {
        limits += &format!(
            ". {}",
            tr("The airflow is worked out from the pressure and the valve's k-factor")
        );
    }
    let _ = write!(out, "<p>{}.</p>", escape(&limits));
    let column = |name: &str| right(&format!("{name} [{unit}]"));
    heading(
        out,
        &[
            tr("Valve"),
            tr("Room"),
            tr("Position"),
            &column(tr("Designed")),
            &column(tr("As found")),
            &column(tr("As left")),
            ">%",
            "",
        ],
    );
    // The bars go to 150 % of the design, with a mark at 100 %.
    let share = |ratio: f64| (ratio / 1.5 * 100.).clamp(0., 100.);
    for o in &s.outlets {
        let text = |flow: Option<f64>| flow.map(|f| local(flow_text(f))).unwrap_or_default();
        let _ = write!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td>",
            escape(&o.name),
            escape(&o.room),
            escape(&o.position),
            text((o.design > 0.).then_some(o.design)),
            text(o.found().map(|r| r.flow)),
            text(o.left().map(|r| r.flow)),
        );
        match o.ratio().zip(s.verdict(o)) {
            Some((ratio, v)) => {
                let colour = match v {
                    Verdict::Within => "#3d9a5f",
                    Verdict::Unsure => "#d98a1f",
                    Verdict::Outside => "#c9453c",
                };
                let _ = write!(out, "<td class=\"n {}\">{:.0}</td><td><div class=\"track\"><div class=\"fill\" style=\"width:{:.1}%;background:{colour}\"></div><div class=\"mark\" style=\"left:{:.1}%\"></div></div></td></tr>", class(v), ratio * 100., share(ratio), share(1.));
            }
            None => out.push_str("<td></td><td></td></tr>"),
        }
    }
    out.push_str("</tbody></table>");
    if let Some(b) = s.balance() {
        let _ = write!(
            out,
            "<p>{} (<span class=\"{}\">{:.0} %</span>)</p>",
            escape(&format(
                "In total {} of {} {}",
                &[&local(flow_text(b.flow)), &local(flow_text(b.design)), unit]
            )),
            class(b.total),
            b.common * 100.
        );
        if b.next != Next::Done {
            let _ = write!(
                out,
                "<p>{}: {}</p>",
                escape(tr("What is left")),
                escape(&next_text(s, b.next, local))
            );
        }
    }
    if !s.note.trim().is_empty() {
        let _ = write!(out, "<p class=\"note\">{}</p>", escape(s.note.trim()));
    }
}

/// Every reading, one per line, for a spreadsheet: `;` between, a BOM, and the decimal comma where
/// the language has one.
pub fn csv(plan: &Plan) -> String {
    let comma = crate::i18n::code() != "en";
    let number = |v: f64| {
        let text = format!("{v:.4}");
        let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
        if comma {
            text.replace('.', ",")
        } else {
            text
        }
    };
    let cell = |text: &str| {
        // A name must not become a formula.
        let text = if text.starts_with(['=', '+', '-', '@']) {
            format!("'{text}")
        } else {
            text.to_owned()
        };
        if text.contains([';', '"', '\n', '\r']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    };
    let mut out = String::from("\u{feff}");
    let mut line = |cells: Vec<String>| {
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    };
    let names = |names: &[&str]| names.iter().map(|n| cell(n)).collect::<Vec<_>>();
    line(names(&[
        tr("What was checked"),
        tr("Point"),
        tr("Room"),
        tr("Time"),
        tr("Reference or design"),
        tr("Measured"),
        tr("Unit"),
        tr("Deviation"),
        tr("Pressure [Pa]"),
        tr("k-factor"),
        tr("Seconds"),
        tr("From file"),
    ]));
    for s in &plan.sensors {
        for (n, p) in s.points.iter().enumerate() {
            line(vec![
                cell(&s.name),
                (n + 1).to_string(),
                String::new(),
                cell(&p.at),
                number(p.reference),
                number(p.sensor),
                cell(&s.unit),
                number(p.deviation()),
                String::new(),
                String::new(),
                number(p.seconds),
                cell(&p.from),
            ]);
        }
    }
    for s in &plan.systems {
        for o in &s.outlets {
            for r in &o.readings {
                let or_none = |v: Option<f64>| v.map(number).unwrap_or_default();
                line(vec![
                    cell(&s.name),
                    cell(&o.name),
                    cell(&o.room),
                    cell(&r.at),
                    number(o.design),
                    number(r.flow),
                    FlowUnit::text(s.unit).into(),
                    number(r.flow - o.design),
                    or_none(r.pressure),
                    or_none(r.k),
                    number(r.seconds),
                    cell(&r.from),
                ]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commissioning_ui::tests::plan;

    #[test]
    fn the_report_has_what_was_measured_and_nothing_of_the_rest() {
        let head = Head {
            project: "Plant & Co".into(),
            ..Default::default()
        };
        let page = html(&head, &plan());
        assert!(
            page.contains("Plant &amp; Co")
                && page.contains("Supply &lt;RT401&gt;")
                && !page.contains("<RT401>")
        );
        // Not measured: left out. The first and the last reading of the valve that was changed.
        assert!(!page.contains("Extract RT501"));
        assert!(page.contains(">121<") && page.contains(">101<"));
        assert!(page.contains("SPEED := SPEED * 0.9"), "{page}");
        assert!(!page.contains("NaN") && page.ends_with("</html>"));
    }

    #[test]
    fn every_reading_is_a_line_that_cannot_become_a_formula() {
        let mut plan = plan();
        plan.systems[0].outlets[0].room = "=HYPERLINK(1);x".into();
        let text = csv(&plan);
        // A heading, three points, five valves and the second reading of one.
        assert_eq!(text.lines().count(), 1 + 3 + 6);
        assert!(text.contains("\"'=HYPERLINK(1);x\""), "{text}");
        assert!(text.lines().skip(1).all(|l| l.matches(';').count() >= 11));
    }
}
