//! Static SVG for the persisted Ladder model; no runtime values or editor state.
use super::escape;
use crate::ladder::{Coil, CompareOp, Edge, Rung};
fn line(svg: &mut String, x1: usize, y1: usize, x2: usize, y2: usize) {
    svg.push_str(&format!(
        "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"/>"
    ));
}
fn label(svg: &mut String, x: usize, y: usize, value: &str) {
    let short: String = value.chars().take(24).collect();
    let short = if value.chars().count() > 24 {
        format!("{short}…")
    } else {
        short
    };
    svg.push_str(&format!("<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" stroke=\"none\" fill=\"currentColor\"><title>{}</title>{}</text>", escape(value), escape(&short)));
}
fn block(svg: &mut String, x: usize, kind: &str, title: &str, detail: &str, fill: &str) {
    svg.push_str(&format!("<g data-kind=\"{kind}\"><rect x=\"{x}\" y=\"45\" width=\"130\" height=\"70\" fill=\"{fill}\"/>"));
    label(svg, x + 65, 69, title);
    label(svg, x + 65, 96, detail);
    svg.push_str("</g>");
}
pub(super) fn render(rung: &Rung) -> String {
    let columns = rung
        .branches
        .iter()
        .map(|branch| branch.len())
        .max()
        .unwrap_or(0)
        .max(1);
    let merge = 70 + columns * 160;
    let operators = usize::from(rung.comparison.is_some())
        + usize::from(rung.counter.is_some())
        + usize::from(rung.timer.is_some());
    let coil = merge + operators * 170 + 100;
    let right = coil + 80;
    let height = 150 + rung.branches.len().saturating_sub(1) * 110;
    let (color, fill) = if rung.enabled {
        ("#173f55", "#ffffff")
    } else {
        ("#777777", "#f3f3f3")
    };
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {height}\" role=\"img\" aria-label=\"Configured Ladder network\" style=\"width:100%;height:auto;color:{color};background:{fill}\"><title>{}</title><rect width=\"100%\" height=\"100%\" fill=\"{fill}\"/><g stroke=\"currentColor\" stroke-width=\"2\" font-family=\"monospace\" font-size=\"13\">", right+30, escape(&rung.name));
    line(&mut svg, 30, 35, 30, height - 25);
    line(&mut svg, right, 35, right, height - 25);
    for (branch, series) in rung.branches.iter().enumerate() {
        let y = 80 + branch * 110;
        line(&mut svg, 30, y, merge, y);
        for (index, contact) in series.iter().enumerate() {
            let x = 110 + index * 160;
            svg.push_str(&format!("<g data-kind=\"contact\" data-branch=\"{}\" data-contact=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"48\" height=\"44\" stroke=\"none\" fill=\"{fill}\"/>",branch+1,index+1,x-24,y-22));
            if contact.is_box() {
                let (title, detail) = match (&contact.timer, &contact.counter) {
                    (Some(timer), _) => (timer.kind.label().to_owned(), format!("PT {} ms", timer.preset_ms)),
                    (_, Some(counter)) => (counter.kind.label().to_owned(), format!("PV {} · {}", counter.preset, counter.output())),
                    _ => (contact.caption(), contact.block.as_ref().map_or(String::new(), |block| format!("{} → {}", block.power_in_label(), block.power_out_label()))),
                };
                svg.push_str(&format!("<rect x=\"{}\" y=\"{}\" width=\"96\" height=\"44\" fill=\"{fill}\"/>", x - 48, y - 22));
                label(&mut svg, x, y - 4, &title);
                label(&mut svg, x, y + 14, &detail);
                svg.push_str("</g>");
                continue;
            }
            label(&mut svg, x, y - 32, &contact.variable);
            line(&mut svg, x - 10, y - 18, x - 10, y + 18);
            line(&mut svg, x + 10, y - 18, x + 10, y + 18);
            if contact.normally_closed {
                line(&mut svg, x - 18, y + 20, x + 18, y - 20);
            }
            let edge = match contact.edge {
                Edge::Level => "",
                Edge::Rising => "P",
                Edge::Falling => "N",
                Edge::FallingInitialPulse => "N*",
            };
            label(&mut svg, x, y + 5, edge);
            if !contact.parallel.is_empty() {
                // Nested parallel branches as text under the contact they go round.
                let around = if contact.bridges == 0 { String::new() } else { format!(" (+{})", contact.bridges) };
                label(&mut svg, x, y + 40, &format!("|| {}{around}", contact.parallel_text()));
            }
            svg.push_str("</g>");
        }
    }
    line(
        &mut svg,
        merge,
        80,
        merge,
        80 + rung.branches.len().saturating_sub(1) * 110,
    );
    line(&mut svg, merge, 80, right, 80);
    let mut x = merge + 20;
    if let Some(value) = &rung.comparison {
        let op = match value.operator {
            CompareOp::Eq => "=",
            CompareOp::Ne => "<>",
            CompareOp::Lt => "<",
            CompareOp::Le => "<=",
            CompareOp::Gt => ">",
            CompareOp::Ge => ">=",
        };
        block(
            &mut svg,
            x,
            "comparison",
            op,
            &format!("{} / {}", value.left, value.right),
            fill,
        );
        x += 170;
    }
    if let Some(value) = &rung.counter {
        block(
            &mut svg,
            x,
            "counter",
            &format!("{:?}", value.kind).to_uppercase(),
            &format!(
                "PV {} · {}",
                value.preset,
                if value.kind == crate::ladder::CounterKind::Ctud {
                    if value.lower_output {
                        "QD"
                    } else {
                        "QU"
                    }
                } else {
                    "Q"
                }
            ),
            fill,
        );
        x += 170;
    }
    if let Some(value) = &rung.timer {
        block(
            &mut svg,
            x,
            "timer",
            &format!("{:?}", value.kind).to_uppercase(),
            &format!("PT {} ms", value.preset_ms),
            fill,
        );
    }
    svg.push_str(&format!("<g data-kind=\"coil\"><rect x=\"{}\" y=\"58\" width=\"60\" height=\"44\" stroke=\"none\" fill=\"{fill}\"/><path d=\"M {} 62 Q {} 80 {} 98 M {} 62 Q {} 80 {} 98\" fill=\"none\"/>",coil-30,coil-10,coil-30,coil-10,coil+10,coil+30,coil+10));
    let parallel: Vec<String> = rung
        .coils
        .iter()
        .map(|c| format!("{} {}", c.coil.mark(), c.output).trim().to_owned())
        .collect();
    label(
        &mut svg,
        coil,
        43,
        &if parallel.is_empty() {
            rung.output.clone()
        } else {
            format!("{} + {}", rung.output, parallel.join(", "))
        },
    );
    match rung.coil {
        Coil::Normal => {}
        Coil::Set => label(&mut svg, coil, 85, "S"),
        Coil::Reset => label(&mut svg, coil, 85, "R"),
        Coil::Negated => line(&mut svg, coil - 13, 100, coil + 13, 60),
        Coil::Rising => label(&mut svg, coil, 85, "P"),
        Coil::Falling => label(&mut svg, coil, 85, "N"),
        Coil::Jump => label(&mut svg, coil, 85, ">>"),
        Coil::Return => label(&mut svg, coil, 85, "RET"),
    }
    svg.push_str("</g></g></svg>");
    svg
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_contacts_edges_and_coil_are_rendered_without_markup_injection() {
        let mut rung = Rung {
            label: String::new(),
            name: "<script>".into(),
            coil: Coil::Reset,
            ..Rung::default()
        };
        rung.branches[0][0].variable = "A<&".into();
        rung.branches[0][0].edge = Edge::Rising;
        let mut branch = rung.branches[0].clone();
        branch[0].normally_closed = true;
        branch[0].edge = Edge::Falling;
        rung.branches.push(branch);
        let svg = render(&rung);
        assert!(!svg.contains("<script>"));
        assert!(svg.contains("A&lt;&amp;"));
        assert_eq!(svg.matches("data-kind=\"contact\"").count(), 2);
        assert!(svg.contains(">P</text>"));
        assert!(svg.contains(">N</text>"));
        assert!(svg.contains(">R</text>"));
        rung.enabled = false;
        assert!(render(&rung).contains("#777777"));
    }
    #[test]
    fn comparison_counter_timer_order_and_long_label_fallback_are_explicit() {
        let mut rung = Rung {
            label: String::new(),
            comparison: Some(crate::ladder::Comparison::default()),
            counter: Some(crate::ladder::Counter {
                kind: crate::ladder::CounterKind::Ctud,
                preset: 3,
                control: "Reset".into(),
                value: "Count".into(),
                down: "Down".into(),
                load: "Load".into(),
                lower_output: true,
            }),
            timer: Some(crate::ladder::Timer {
                kind: crate::ladder::TimerKind::Ton,
                preset_ms: 1000,
                elapsed: "Elapsed".into(),
            }),
            ..Rung::default()
        };
        rung.output = "VeryLongVariableNameThatIsKeptInTheTitle".into();
        let svg = render(&rung);
        assert!(
            svg.find("data-kind=\"comparison\"").unwrap()
                < svg.find("data-kind=\"counter\"").unwrap()
        );
        assert!(
            svg.find("data-kind=\"counter\"").unwrap() < svg.find("data-kind=\"timer\"").unwrap()
        );
        assert!(svg.contains("QD"));
        assert!(svg.contains("PT 1000 ms"));
        assert!(svg.contains(&format!("<title>{}</title>", rung.output)));
    }
}
