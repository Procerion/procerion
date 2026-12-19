//! The status bar's message: the last result of saving, opening, exporting, importing and the
//! like, with the earlier ones a click away. Before, these were shown only in the File menu.
use std::collections::VecDeque;
use std::time::Instant;

const KEEP: usize = 50;
/// The most of a message the status bar shows; the rest is in the list.
const SHORT: usize = 140;

#[derive(Default)]
pub struct Messages {
    /// The message last seen, so a new one is noticed once.
    seen: String,
    /// Newest last.
    entries: VecDeque<(Instant, String)>,
    /// The user closed the latest message.
    hidden: bool,
    open: bool,
}

/// A message that reports a failure, by its wording (messages are plain text).
pub fn is_error(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "feil",
        "kunne ikke",
        "ugyldig",
        "mislyktes",
        "error",
        "failed",
        "could not",
        "cannot",
        "invalid",
        "was not",
        "refused",
    ]
    .iter()
    .any(|word| text.contains(word))
}

/// The first line, shortened for the status bar.
fn short(text: &str) -> String {
    let first = text.lines().next().unwrap_or("").trim();
    let mut short: String = first.chars().take(SHORT).collect();
    if short.len() < first.len() || text.trim().lines().count() > 1 {
        short.push_str(" …");
    }
    short
}

fn ago(at: Instant) -> String {
    let seconds = at.elapsed().as_secs();
    if seconds < 60 {
        crate::i18n::tr("nå").to_owned()
    } else if seconds < 3600 {
        crate::i18n::format("{} min siden", &[&(seconds / 60).to_string()])
    } else {
        crate::i18n::format("{} t siden", &[&(seconds / 3600).to_string()])
    }
}

impl Messages {
    /// The last `count` messages, oldest first.
    pub fn recent(&self, count: usize) -> Vec<String> {
        let skip = self.entries.len().saturating_sub(count);
        self.entries.iter().skip(skip).map(|(_, text)| text.clone()).collect()
    }
    /// Notices a new message; call every frame with the current one.
    pub fn track(&mut self, current: &str) {
        if current == self.seen {
            return;
        }
        self.seen = current.to_owned();
        if !current.trim().is_empty() {
            self.entries.push_back((Instant::now(), current.to_owned()));
            while self.entries.len() > KEEP {
                self.entries.pop_front();
            }
            self.hidden = false;
        }
    }

    #[cfg(test)]
    fn latest(&self) -> Option<&str> {
        (!self.hidden)
            .then(|| self.entries.back().map(|(_, text)| text.as_str()))
            .flatten()
    }

    /// The latest message in a right-to-left status bar: a close button, then the text, which
    /// opens the list of earlier messages.
    pub fn show(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui::{self, RichText};
        let tr = crate::i18n::tr;
        if let (false, Some((_, latest))) = (self.hidden, self.entries.back()) {
            let latest = latest.clone();
            if ui
                .small_button("×")
                .on_hover_text(tr("Skjul meldingen"))
                .clicked()
            {
                self.hidden = true;
            }
            let colour = if is_error(&latest) {
                crate::theme::warning()
            } else {
                ui.visuals().text_color()
            };
            let response = ui
                .add(
                    egui::Label::new(RichText::new(short(&latest)).color(colour))
                        .truncate()
                        .sense(egui::Sense::click()),
                )
                .on_hover_text(format!(
                    "{latest}\n\n{}",
                    tr("Klikk for tidligere meldinger.")
                ));
            if response.clicked() {
                self.open = !self.open;
            }
            ui.separator();
        } else if !self.entries.is_empty()
            && ui
                .small_button(tr("Meldinger"))
                .on_hover_text(tr(
                    "Tidligere meldinger fra lagring, åpning, eksport og import.",
                ))
                .clicked()
        {
            self.open = !self.open;
        }
        if !self.open {
            return;
        }
        let mut open = true;
        let mut clear = false;
        egui::Window::new(tr("Meldinger"))
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -32.0))
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Kopier alle")).clicked() {
                        let text: Vec<&str> =
                            self.entries.iter().rev().map(|(_, t)| t.as_str()).collect();
                        ui.ctx().copy_text(text.join("\n\n"));
                    }
                    if ui.button(tr("Tøm")).clicked() {
                        clear = true;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (at, text) in self.entries.iter().rev() {
                            ui.horizontal_top(|ui| {
                                ui.weak(ago(*at));
                                let colour = if is_error(text) {
                                    crate::theme::warning()
                                } else {
                                    ui.visuals().text_color()
                                };
                                ui.add(egui::Label::new(RichText::new(text).color(colour)).wrap());
                            });
                            ui.add_space(4.0);
                        }
                    });
            });
        if clear {
            self.entries.clear();
        }
        self.open = open && !self.entries.is_empty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_message_is_kept_once_and_shown_until_closed() {
        let mut messages = Messages::default();
        messages.track("");
        assert_eq!(messages.latest(), None);
        messages.track("Lagret: a.plcproj");
        messages.track("Lagret: a.plcproj");
        assert_eq!(messages.entries.len(), 1);
        assert_eq!(messages.latest(), Some("Lagret: a.plcproj"));
        messages.hidden = true;
        assert_eq!(messages.latest(), None);
        // Clearing the message does not hide or add anything; the next one shows again.
        messages.track("");
        messages.track("Lagring feilet: disk full");
        assert_eq!(messages.latest(), Some("Lagring feilet: disk full"));
        assert_eq!(messages.entries.len(), 2);
        for i in 0..KEEP + 5 {
            messages.track(&format!("m{i}"));
        }
        assert_eq!(messages.entries.len(), KEEP);
    }

    #[test]
    fn failures_are_told_apart_and_long_messages_shortened() {
        assert!(is_error("Lagring feilet: disk full"));
        assert!(is_error("Project was not opened: missing file"));
        assert!(!is_error("Lagret: C:\\prosjekt\\anlegg.plcproj"));
        assert_eq!(short("første\nandre"), "første …");
        assert_eq!(short(&"x".repeat(200)).chars().count(), SHORT + 2);
        assert_eq!(short("kort"), "kort");
    }
}
