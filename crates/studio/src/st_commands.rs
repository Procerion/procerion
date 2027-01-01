//! Searchable, keyboard-operated editor commands. Never edits source directly.
use crate::editor::ContextAction as Action;
use crate::st_snippets::Surround;
use eframe::egui;
const COMMANDS: &[(&str, &str, Action)] = &[
    (
        "Find Declaration Name in Project",
        "search identifier source declaration names types fields",
        Action::FindProjectDeclaration,
    ),
    (
        "Go to Symbol",
        "navigation outline declarations variables types fields enum POUs Ctrl Shift O",
        Action::GoToSymbol,
    ),
    (
        "Preview Reindentation",
        "review indent formatting selected lines",
        Action::PreviewReindent,
    ),
    (
        "Preview Assignment Spacing",
        "format review changes whitespace :=",
        Action::PreviewSpacing,
    ),
    (
        "Normalize Assignment Spacing in Selection",
        "format selected lines whitespace :=",
        Action::NormalizeSpacingSelection,
    ),
    (
        "Normalize Assignment Spacing",
        "format whitespace assignment :=",
        Action::NormalizeSpacing,
    ),
    (
        "Find Symbol Name in Project",
        "search identifier whole word code",
        Action::FindProjectName,
    ),
    (
        "Peek Definition",
        "preview declaration Alt F12",
        Action::Peek,
    ),
    (
        "Go to Definition",
        "navigation declaration F12",
        Action::Definition,
    ),
    (
        "Find References",
        "navigation usages Shift F12",
        Action::References,
    ),
    ("Rename Symbol", "refactor F2", Action::Rename),
    (
        "Symbol Information",
        "hover type documentation Ctrl I",
        Action::Info,
    ),
    ("Find in ST", "search replace Ctrl F", Action::Find),
    ("Go to Line", "navigation position Ctrl G", Action::GoTo),
    (
        "Reindent Document",
        "indent formatting Shift Alt F",
        Action::Reindent,
    ),
    (
        "Surround with IF",
        "wrap condition",
        Action::Surround(Surround::If),
    ),
    (
        "Surround with IF / ELSE",
        "wrap condition",
        Action::Surround(Surround::IfElse),
    ),
    (
        "Surround with WHILE",
        "wrap loop",
        Action::Surround(Surround::While),
    ),
    (
        "Surround with FOR",
        "wrap loop index",
        Action::Surround(Surround::For),
    ),
    (
        "Surround with REPEAT",
        "wrap loop until",
        Action::Surround(Surround::Repeat),
    ),
];
fn matches(name: &str, keywords: &str, query: &str) -> bool {
    let text = format!("{name} {keywords}").to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}
fn choices(query: &str) -> Vec<(String, String, Action)> {
    let mut commands = COMMANDS
        .iter()
        .map(|(name, words, action)| ((*name).to_owned(), (*words).to_owned(), *action))
        .collect::<Vec<_>>();
    commands.extend(
        st_language::SNIPPETS
            .iter()
            .enumerate()
            .map(|(index, (name, body))| {
                (
                    format!("Insert {name} snippet"),
                    format!("template block {body}"),
                    Action::Snippet(index),
                )
            }),
    );
    commands.retain(|(name, words, _)| matches(name, words, query));
    commands
}
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    query: String,
    selected: usize,
    focus: bool,
    recent: Vec<Action>,
}
impl Palette {
    pub fn record(&mut self, action: Action) {
        if !choices("")
            .iter()
            .any(|(_, _, candidate)| *candidate == action)
        {
            return;
        }
        self.recent.retain(|previous| *previous != action);
        self.recent.insert(0, action);
        self.recent.truncate(6);
    }
    fn ordered_choices(&self) -> Vec<(String, String, Action)> {
        let mut items = choices(&self.query);
        if self.query.trim().is_empty() {
            items.sort_by_key(|(_, _, action)| {
                self.recent
                    .iter()
                    .position(|recent| recent == action)
                    .unwrap_or(usize::MAX)
            });
        }
        items
    }
    pub fn begin(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.focus = true;
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        unavailable: impl Fn(Action) -> Option<&'static str>,
    ) -> Option<Action> {
        if !self.open {
            return None;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.open = false;
            return None;
        }
        let mut chosen = None;
        let response = egui::Modal::new(id.with("st-command-palette")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 50.).clamp(220., 560.));
            ui.heading(crate::i18n::tr("ST Editor Commands"));
            let up =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            let down = ui
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let enter =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let search = ui.add(
                crate::theme::field(&mut self.query)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Search commands…")))
                    .char_limit(100)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut self.focus) {
                search.request_focus();
            }
            if search.changed() {
                self.selected = 0;
            }
            let choices = self.ordered_choices();
            if !choices.is_empty() {
                self.selected = self.selected.min(choices.len() - 1);
                if up {
                    self.selected = (self.selected + choices.len() - 1) % choices.len();
                }
                if down {
                    self.selected = (self.selected + 1) % choices.len();
                }
                if enter && unavailable(choices[self.selected].2).is_none() {
                    chosen = Some(choices[self.selected].2);
                }
            }
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() * 0.5).min(360.))
                .show(ui, |ui| {
                    for (index, (name, _, action)) in choices.iter().enumerate() {
                        let reason = unavailable(*action);
                        let available = reason.is_none();
                        let label = if self.query.trim().is_empty() && self.recent.contains(action)
                        {
                            format!("{} · {}", crate::i18n::tr(name), crate::i18n::tr("Recent"))
                        } else {
                            crate::i18n::tr(name).to_owned()
                        };
                        let row = ui.add_enabled(
                            available,
                            egui::Button::new(label)
                                .selected(index == self.selected)
                                .min_size(egui::vec2(ui.available_width(), 26.)),
                        );
                        if index == self.selected && (up || down) {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        let row = if let Action::Snippet(index) = action {
                            row.on_hover_ui(|ui| {
                                ui.monospace(st_language::SNIPPETS[*index].1);
                            })
                        } else {
                            row
                        };
                        if row
                            .on_disabled_hover_text(reason.unwrap_or_default())
                            .clicked()
                        {
                            chosen = Some(*action);
                        }
                    }
                    if choices.is_empty() {
                        ui.weak(crate::i18n::tr("No matching commands."));
                    }
                });
            ui.separator();
            if let Some((name, _, action)) = choices.get(self.selected) {
                ui.strong(name);
                if let Some(reason) = unavailable(*action) {
                    ui.label(reason);
                } else {
                    ui.weak(crate::i18n::tr("Ready to run. Recent commands are remembered in this editor session."));
                }
            }
            ui.weak(crate::i18n::tr("↑ / ↓ select · Enter runs · Esc closes"));
        });
        if chosen.is_some() || response.should_close() {
            self.open = false;
        }
        chosen
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_commands_are_unique_bounded_and_do_not_reorder_search_results() {
        let mut palette = Palette::default();
        for &(_, _, action) in COMMANDS {
            palette.record(action);
        }
        assert_eq!(palette.recent.len(), 6);
        palette.record(Action::Find);
        palette.record(Action::Find);
        assert_eq!(palette.recent.len(), 6);
        assert!(palette.ordered_choices()[0].2 == Action::Find);
        palette.query = "wrap loop".into();
        assert!(palette.ordered_choices()[0].2 == Action::Surround(Surround::While));
        palette.begin();
        assert!(palette.ordered_choices()[0].2 == Action::Find);
    }
    #[test]
    fn unavailable_keyboard_command_stays_open_and_is_not_recorded() {
        let ctx = egui::Context::default();
        let mut palette = Palette::default();
        palette.begin();
        let mut chosen = None;
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            palette.show(ctx, egui::Id::unique("test"), |_| Some("Check ST first."));
        });
        let _ = procerion_ui::preview::run(&ctx, 
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                chosen = palette.show(ctx, egui::Id::unique("test"), |_| Some("Check ST first."));
            },
        );
        assert!(chosen.is_none());
        assert!(palette.open);
        assert!(palette.recent.is_empty());
    }
    #[test]
    fn palette_snippets_use_the_shared_catalog_and_match_search() {
        let items = choices("insert snippet");
        assert_eq!(items.len(), st_language::SNIPPETS.len());
        for (_, _, action) in items {
            let Action::Snippet(index) = action else {
                panic!("expected snippet")
            };
            assert!(
                crate::st_snippets::prepare("", 0..0, st_language::SNIPPETS[index].1).is_some()
            );
        }
        let items = choices("insert repeat");
        assert_eq!(items.len(), 1);
        assert!(items[0].0.contains("REPEAT"));
    }
    #[test]
    fn command_search_matches_multiple_words_and_keywords() {
        assert!(matches(
            "Go to Definition",
            "navigation declaration F12",
            "DECL f12"
        ));
        assert!(!matches(
            "Go to Definition",
            "navigation declaration F12",
            "rename"
        ));
        assert_eq!(
            COMMANDS
                .iter()
                .filter(|(name, words, _)| matches(name, words, "wrap loop"))
                .count(),
            3
        );
    }
    #[test]
    fn palette_keyboard_selects_commands_and_escape_cancels() {
        let ctx = egui::Context::default();
        let mut palette = Palette::default();
        palette.begin();
        let mut chosen = None;
        let frame = |palette: &mut Palette, events, chosen: &mut Option<Action>| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    *chosen = palette.show(ctx, egui::Id::unique("test"), |_| None);
                },
            );
        };
        frame(&mut palette, vec![], &mut chosen);
        palette.query = "wrap loop".into();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut palette,
            vec![key(egui::Key::ArrowDown), key(egui::Key::Enter)],
            &mut chosen,
        );
        assert!(matches!(chosen, Some(Action::Surround(Surround::For))));
        assert!(!palette.open);
        palette.begin();
        frame(&mut palette, vec![key(egui::Key::Escape)], &mut chosen);
        assert!(chosen.is_none());
        assert!(!palette.open);
    }
}
