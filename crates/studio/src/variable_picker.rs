//! Finding variables among all of the build's (0.999.370): a search field with the hits right under
//! it, used by Watch and the scope, and a window to choose many at once.
use crate::watch_trend::Signal;
use eframe::egui;
use egui::{Key, Modifiers};

/// A variable to choose, and whether it is chosen already.
#[derive(Clone, Copy)]
pub struct Item<'a> {
    pub path: &'a str,
    pub kind: &'a str,
    pub chosen: bool,
}

/// What the user did with a variable: add it, or take it out again when it was chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub path: String,
    pub kind: String,
    pub chosen: bool,
}

/// How many hits the list under the field shows.
const SHOWN: usize = 100;
const ROW: f32 = 24.;

fn last(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The variables that match every word of `query` in name or type: the best first (the name
/// itself, names that begin with it, names that hold it), the outer ones before the members of
/// blocks. An empty query gives all of them.
pub fn search(items: &[Item], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(usize, usize, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let path = item.path.to_lowercase();
            let kind = item.kind.to_lowercase();
            if !words.iter().all(|word| path.contains(word) || kind.starts_with(word)) {
                return None;
            }
            let name = last(&path);
            let rank = match words.first() {
                None => 0,
                Some(word) if name == word || path == *word => 0,
                Some(word) if name.starts_with(word.as_str()) => 1,
                Some(word) if name.contains(word.as_str()) => 2,
                Some(_) => 3,
            };
            Some((rank, path.matches('.').count() + path.matches('[').count(), index))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, _, index)| index).collect()
}

/// One hit: a tick when it is chosen, the name with its last part clear, and the type.
fn row(ui: &mut egui::Ui, item: &Item, marked: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, item.chosen, item.path));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter_at(rect);
    if marked || response.hovered() {
        painter.rect_filled(rect, 3., if marked { crate::theme::selection() } else { crate::theme::text().gamma_multiply(0.08) });
    }
    let tick = egui::Rect::from_center_size(egui::pos2(rect.left() + 13., rect.center().y), egui::vec2(13., 13.));
    painter.rect_stroke(tick, 2., egui::Stroke::new(1_f32, if item.chosen { crate::theme::accent() } else { crate::theme::muted().gamma_multiply(0.6) }), egui::StrokeKind::Inside);
    if item.chosen {
        painter.rect_filled(tick, 2., crate::theme::accent());
        let stroke = egui::Stroke::new(1.8_f32, crate::theme::on_accent());
        painter.line_segment([tick.min + egui::vec2(3., 6.5), tick.min + egui::vec2(5.5, 9.)], stroke);
        painter.line_segment([tick.min + egui::vec2(5.5, 9.), tick.min + egui::vec2(10., 4.)], stroke);
    }
    let kind = painter.text(
        egui::pos2(rect.right() - 8., rect.center().y),
        egui::Align2::RIGHT_CENTER,
        item.kind,
        egui::FontId::proportional(11.5),
        crate::theme::type_color(),
    );
    let path = crate::spelling::shown(item.path);
    let name = last(&path);
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat { font_id: egui::FontId::proportional(13.), color, ..Default::default() };
    job.append(&path[..path.len() - name.len()], 0., format(crate::theme::muted()));
    job.append(name, 0., format(crate::theme::text()));
    let clip = egui::Rect::from_min_max(rect.min + egui::vec2(28., 0.), egui::pos2(kind.left() - 10., rect.bottom()));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let cut = galley.size().x > clip.width();
    painter.with_clip_rect(clip.intersect(ui.clip_rect())).galley(egui::pos2(clip.left(), rect.center().y - galley.size().y / 2.), galley, crate::theme::text());
    if cut {
        return response.on_hover_text(path);
    }
    response
}

fn pick(item: &Item) -> Pick {
    Pick { path: item.path.into(), kind: item.kind.into(), chosen: item.chosen }
}

fn signal(item: &Item, program: &str, target: u64) -> Signal {
    Signal { path: item.path.into(), kind: item.kind.into(), program: program.into(), target }
}

#[derive(Clone, Default)]
struct State {
    text: String,
    marked: usize,
    open: bool,
}

/// The field with `text` in it and its hits shown, for a preview.
#[cfg(test)]
pub fn open_for_test(ctx: &egui::Context, id: egui::Id, text: &str) {
    ctx.data_mut(|d| d.insert_temp(id, State { text: text.into(), marked: 1, open: true }));
}

/// The search field. Typing (or clicking in it) opens the list of hits; Enter or a click takes one
/// and leaves the list open for the next, the arrow keys move, Esc closes. A hit can also be
/// dragged to a graph. `program` and `target` go with a dragged variable.
pub fn field(ui: &mut egui::Ui, id: egui::Id, width: f32, hint: &str, items: &[Item], program: &str, target: u64) -> Option<Pick> {
    let mut state = ui.ctx().data_mut(|d| d.get_temp::<State>(id)).unwrap_or_default();
    let text_id = id.with("text");
    let focused = ui.memory(|m| m.has_focus(text_id));
    let mut taken = None;
    // Taken before the text field sees them: Enter would leave the field.
    let key = |ui: &egui::Ui, key| focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let (down, up) = (key(ui, Key::ArrowDown), key(ui, Key::ArrowUp));
    let enter = key(ui, Key::Enter);
    if state.open && ui.input(|i| i.key_pressed(Key::Escape)) {
        state.open = false;
    }
    let response = ui.add_enabled(
        !items.is_empty(),
        crate::theme::field(&mut state.text).id(text_id).desired_width(width).hint_text(crate::theme::hint(hint)),
    );
    if response.changed() {
        state.marked = 0;
    }
    if response.changed() || response.clicked() || response.gained_focus() || down {
        state.open = true;
    }
    // A drag to a graph: the list is in the way.
    if crate::variable_drag::dragged(ui.ctx()).is_some() {
        state.open = false;
    }
    if state.open {
        let hits = search(items, &state.text);
        let shown = hits.len().min(SHOWN);
        if down {
            state.marked += 1;
        }
        if up {
            state.marked = state.marked.saturating_sub(1);
        }
        state.marked = state.marked.min(shown.saturating_sub(1));
        if enter {
            taken = hits.get(state.marked).map(|&hit| pick(&items[hit]));
        }
        // Below the field, or above it when the field is far down (Watch is at the bottom).
        let screen = ui.ctx().content_rect();
        let wanted = (shown.max(1) as f32 * ROW + 34.).min(330.);
        let below = screen.bottom() - response.rect.bottom() - 8.;
        let above = response.rect.top() - screen.top() - 8.;
        let upward = below < wanted && above > below;
        let height = wanted.min(if upward { above } else { below }).max(80.);
        let (at, pivot) = if upward {
            (response.rect.left_top() - egui::vec2(0., 3.), egui::Align2::LEFT_BOTTOM)
        } else {
            (response.rect.left_bottom() + egui::vec2(0., 3.), egui::Align2::LEFT_TOP)
        };
        let area = egui::Area::new(id.with("hits")).order(egui::Order::Foreground).fixed_pos(at).pivot(pivot).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(5)).show(ui, |ui| {
                ui.set_width(response.rect.width().max(420.).min(screen.width() - 40.));
                ui.spacing_mut().item_spacing.y = 0.;
                if hits.is_empty() {
                    crate::theme::note(ui, crate::i18n::tr("No variable matches. Is it in the latest build?"));
                }
                egui::ScrollArea::vertical().id_salt("hits").max_height(height - 34.).show(ui, |ui| {
                    for (index, &hit) in hits.iter().take(SHOWN).enumerate() {
                        let item = &items[hit];
                        let response = row(ui, item, index == state.marked);
                        if index == state.marked && (down || up) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            state.marked = index;
                            taken = Some(pick(item));
                        }
                        response.dnd_set_drag_payload(signal(item, program, target));
                    }
                });
                if !hits.is_empty() {
                    ui.add_space(4.);
                    let count = if hits.len() > SHOWN {
                        crate::i18n::format("The first {} of {} hits", &[&SHOWN.to_string(), &hits.len().to_string()])
                    } else {
                        crate::i18n::format("{} variabler", &[&hits.len().to_string()])
                    };
                    crate::theme::note(ui, format!("{count} · {}", crate::i18n::tr("Enter or click chooses, Esc closes")));
                }
            });
        });
        // Asking again while it has the focus would hand the arrow keys back to egui.
        if taken.is_some() && !ui.memory(|m| m.has_focus(text_id)) {
            ui.memory_mut(|m| m.request_focus(text_id));
        }
        let outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !response.rect.contains(p)));
        if outside {
            state.open = false;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    taken
}

/// The window to choose many variables at once.
#[derive(Default)]
pub struct Browser {
    pub open: bool,
    pub(crate) text: String,
}

impl Browser {
    /// `room`: how many more can be chosen.
    pub fn show(&mut self, ctx: &egui::Context, title: &str, items: &[Item], room: usize, program: &str, target: u64) -> Vec<Pick> {
        let mut picks = Vec::new();
        if !self.open {
            return picks;
        }
        let mut open = true;
        let size = ctx.content_rect().size();
        egui::Window::new(title)
            .id(egui::Id::unique(("variable-browser", target)))
            .open(&mut open)
            .collapsible(false)
            .default_size([(size.x - 80.).min(620.), (size.y - 120.).min(560.)])
            .default_pos(egui::pos2((size.x - 620.).max(40.) / 2., (size.y - 600.).max(40.) / 2.))
            .show(ctx, |ui| {
                ui.add(crate::theme::field(&mut self.text).desired_width(f32::INFINITY).hint_text(crate::theme::hint(crate::i18n::tr("Search by name or type, for example «motor bool»"))));
                let hits = search(items, &self.text);
                let left: Vec<&Item> = hits.iter().map(|&h| &items[h]).filter(|i| !i.chosen).collect();
                let chosen: Vec<&Item> = hits.iter().map(|&h| &items[h]).filter(|i| i.chosen).collect();
                ui.horizontal_wrapped(|ui| {
                    let fits = left.len() <= room;
                    if ui
                        .add_enabled(!left.is_empty() && fits, egui::Button::new(crate::i18n::format("Add all {}", &[&left.len().to_string()])))
                        .on_hover_text(crate::i18n::tr("Every variable in the list below"))
                        .on_disabled_hover_text(if fits {
                            crate::i18n::tr("All of them are chosen.").to_owned()
                        } else {
                            crate::i18n::format("There is room for {} more. Search for fewer.", &[&room.to_string()])
                        })
                        .clicked()
                    {
                        picks.extend(left.iter().map(|i| pick(i)));
                    }
                    if ui
                        .add_enabled(!chosen.is_empty(), egui::Button::new(crate::i18n::format("Remove all {}", &[&chosen.len().to_string()])))
                        .clicked()
                    {
                        picks.extend(chosen.iter().map(|i| pick(i)));
                    }
                    crate::theme::note(ui, crate::i18n::format("{} variabler", &[&hits.len().to_string()]));
                });
                ui.separator();
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW, hits.len(), |ui, rows| {
                    for &hit in &hits[rows] {
                        let item = &items[hit];
                        let response = row(ui, item, false);
                        if response.clicked() && (item.chosen || room > 0) {
                            picks.push(pick(item));
                        }
                        response.dnd_set_drag_payload(signal(item, program, target));
                    }
                });
            });
        self.open = open;
        picks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [(&str, &str); 6] = [
        ("MAIN.MOTOR.SPEED", "REAL"),
        ("MAIN.SPEED", "REAL"),
        ("MAIN.SPEEDLIMIT", "INT"),
        ("MAIN.MAXSPEED", "REAL"),
        ("SPEEDS.COUNT", "INT"),
        ("LAMP", "BOOL"),
    ];

    fn items(chosen: &[&str]) -> Vec<Item<'static>> {
        NAMES.iter().map(|&(path, kind)| Item { path, kind, chosen: chosen.contains(&path) }).collect()
    }

    #[test]
    fn the_best_hits_come_first_and_every_word_must_match() {
        let items = items(&[]);
        let found = |query: &str| search(&items, query).into_iter().map(|i| items[i].path).collect::<Vec<_>>();
        assert_eq!(found("speed"), ["MAIN.SPEED", "MAIN.MOTOR.SPEED", "MAIN.SPEEDLIMIT", "MAIN.MAXSPEED", "SPEEDS.COUNT"]);
        assert_eq!(found("speed real"), ["MAIN.SPEED", "MAIN.MOTOR.SPEED", "MAIN.MAXSPEED"]);
        assert_eq!(found("motor speed"), ["MAIN.MOTOR.SPEED"]);
        assert_eq!(found("").len(), 6);
        assert_eq!(found("")[0], "LAMP", "globals before members");
        assert!(found("nothing").is_empty());
    }

    #[test]
    fn typing_and_enter_choose_the_marked_hit_and_the_list_stays_open() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("picker-test");
        let items = items(&[]);
        let frame = |events: Vec<egui::Event>| {
            let mut taken = None;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.))), events, ..Default::default() };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| taken = field(ui, id, 300., "Search", &items, "build", 1));
            });
            taken
        };
        let press = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(vec![]);
        ctx.memory_mut(|m| m.request_focus(id.with("text")));
        frame(vec![]);
        assert_eq!(frame(vec![egui::Event::Text("speed".into())]), None);
        assert_eq!(frame(vec![press(Key::Enter)]).unwrap().path, "MAIN.SPEED");
        frame(vec![press(Key::ArrowDown)]);
        assert_eq!(frame(vec![press(Key::Enter)]).unwrap().path, "MAIN.MOTOR.SPEED", "still open, one further down");
        frame(vec![press(Key::Escape)]);
        assert!(!ctx.data(|d| d.get_temp::<State>(id)).unwrap().open);
    }
}
