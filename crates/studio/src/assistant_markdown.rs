//! The assistant's answers: headings, lists, tables, bold and code as the model writes them in
//! Markdown. Code blocks have a copy button. What it does not know is shown as it is written.
use eframe::egui;
use egui::text::{LayoutJob, TextFormat};

/// A line's text with `code` and **bold** as (text, code, bold).
fn spans(line: &str) -> Vec<(String, bool, bool)> {
    let mut out: Vec<(String, bool, bool)> = Vec::new();
    let mut rest = line;
    let mut bold = false;
    let mut plain = String::new();
    let mut flush = |plain: &mut String, bold| {
        if !plain.is_empty() {
            out.push((std::mem::take(plain), false, bold));
        }
    };
    let mut code = Vec::new();
    while let Some(c) = rest.chars().next() {
        if c == '`' {
            if let Some(end) = rest[1..].find('`').filter(|end| *end > 0) {
                flush(&mut plain, bold);
                code.push((rest[1..1 + end].to_owned(), bold));
                // The place in the line; filled in below.
                plain.push('\u{0}');
                flush(&mut plain, bold);
                rest = &rest[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("**") {
            if bold || after.contains("**") {
                flush(&mut plain, bold);
                bold = !bold;
                rest = after;
                continue;
            }
        }
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut plain, bold);
    let mut code = code.into_iter();
    for span in &mut out {
        if span.0 == "\u{0}" {
            if let Some((text, bold)) = code.next() {
                *span = (text, true, bold);
            }
        }
    }
    out
}

fn job(ui: &egui::Ui, line: &str, size: f32, strong: bool) -> LayoutJob {
    let visuals = ui.visuals();
    let mut job = LayoutJob::default();
    for (text, code, bold) in spans(line) {
        let color = if strong || bold {
            visuals.strong_text_color()
        } else {
            visuals.text_color()
        };
        job.append(
            &text,
            0.,
            TextFormat {
                font_id: if code {
                    egui::FontId::monospace(size)
                } else {
                    egui::FontId::proportional(size)
                },
                color,
                background: if code {
                    visuals.code.bg_color
                } else {
                    egui::Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    job
}

/// The mark of a list item ("•" or "2.") with its depth, and its text.
fn item(line: &str) -> Option<(usize, String, &str)> {
    let text = line.trim_start();
    let depth = (line.len() - text.len()) / 2;
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| text.strip_prefix(m)) {
        return Some((depth, "•".into(), rest));
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = text[digits..].strip_prefix(". ")?;
    (1..=3)
        .contains(&digits)
        .then(|| (depth, format!("{}.", &text[..digits]), rest))
}

/// The cells of a table row; None for another line.
fn cells(line: &str) -> Option<Vec<String>> {
    let inner = line.trim().strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut code = false;
    let mut before = ' ';
    for c in inner.chars() {
        code ^= c == '`';
        if c == '|' && !code && before != '\\' {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
        before = c;
    }
    Some(
        out.into_iter()
            .map(|c| c.trim().replace("\\|", "|"))
            .collect(),
    )
}

fn divider(cells: &[String]) -> bool {
    cells
        .iter()
        .all(|c| !c.is_empty() && c.chars().all(|c| "-: ".contains(c)))
}

fn code_ui(ui: &mut egui::Ui, id: (usize, usize), text: &str) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if ui
                .push_id(id, |ui| ui.small_button(crate::i18n::tr("Kopier")))
                .inner
                .clicked()
            {
                ui.ctx().copy_text(text.to_owned());
            }
        });
        egui::ScrollArea::horizontal()
            .id_salt(("assistant-code", id))
            .show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(text).monospace()).extend());
            });
    });
}

fn table_ui(ui: &mut egui::Ui, id: (usize, usize), rows: &[Vec<String>], size: f32) {
    egui::ScrollArea::horizontal()
        .id_salt(("assistant-table", id))
        .show(ui, |ui| {
            egui::Grid::new(("assistant-grid", id))
                .striped(true)
                .spacing([12., 4.])
                .show(ui, |ui| {
                    for (at, row) in rows.iter().enumerate() {
                        for cell in row {
                            let mut job = job(ui, cell, size, at == 0);
                            job.wrap.max_width = 220.;
                            ui.label(ui.fonts_mut(|f| f.layout_job(job)));
                        }
                        ui.end_row();
                    }
                });
        });
}

pub(super) fn markdown_ui(ui: &mut egui::Ui, id: usize, text: &str) {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let lines: Vec<&str> = text.lines().collect();
    let (mut at, mut block) = (0, 0);
    while at < lines.len() {
        let line = lines[at];
        let start = line.trim_start();
        if start.starts_with("```") {
            let end = lines[at + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with("```"))
                .map_or(lines.len(), |n| at + 1 + n);
            code_ui(ui, (id, block), &lines[at + 1..end].join("\n"));
            block += 1;
            at = end + 1;
            continue;
        }
        if cells(line).is_some() {
            let rows: Vec<_> = lines[at..].iter().map_while(|l| cells(l)).collect();
            at += rows.len();
            let rows: Vec<_> = rows.into_iter().filter(|r| !divider(r)).collect();
            table_ui(ui, (id, block), &rows, size);
            block += 1;
            continue;
        }
        at += 1;
        let level = start.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&level) && start[level..].starts_with(' ') {
            ui.add_space(4.);
            ui.label(job(
                ui,
                start[level..].trim(),
                size + [5., 3., 1.5][level.min(3) - 1],
                true,
            ));
        } else if let Some((depth, mark, text)) = item(line) {
            ui.horizontal_top(|ui| {
                ui.add_space(6. + 12. * depth.min(4) as f32);
                ui.label(mark);
                ui.add(egui::Label::new(job(ui, text, size, false)).wrap());
            });
        } else if start.is_empty() {
            ui.add_space(4.);
        } else if start.len() >= 3 && start.trim_end().bytes().all(|b| b == b'-') {
            ui.separator();
        } else {
            ui.label(job(ui, line, size, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_formats_and_the_rest_stays_as_written() {
        let plain = |s: &str| (s.to_owned(), false, false);
        assert_eq!(
            spans("a **b `c`** d"),
            [
                plain("a "),
                ("b ".into(), false, true),
                ("c".into(), true, true),
                plain(" d")
            ]
        );
        assert_eq!(spans("2 ** 3 and `open"), [plain("2 ** 3 and `open")]);
        assert_eq!(item("  - x"), Some((1, "•".into(), "x")));
        assert_eq!(item("12. x"), Some((0, "12.".into(), "x")));
        assert_eq!(item("2026. x"), None);
        assert_eq!(item("1.5 A"), None);
        assert_eq!(
            cells("| a | `b|c` |"),
            Some(vec!["a".into(), "`b|c`".into()])
        );
        assert!(divider(&cells("|---|:-:|").unwrap()));
        assert_eq!(cells("a | b"), None);
        // Half of an answer, as it streams in, and letters beyond ASCII.
        let ctx = egui::Context::default();
        let text = "# Lyskryss\n\n| Fase | Tid |\n|---|---|\n| **Grønn** | `T#10s` |\n\n1. Én\n   - to\n---\n```iecst\nx := 1;";
        for end in (0..=text.len()).filter(|e| text.is_char_boundary(*e)) {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| markdown_ui(ui, 0, &text[..end]));
            });
        }
    }
}
