//! Virtualized scope/POU/network navigation; identities never come from splitting labels.
use super::{Change, Location};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Group {
    Scope(Option<u64>),
    Pou(Option<u64>, String),
}
#[derive(Debug)]
enum Row<'a> {
    Group {
        key: Group,
        label: &'a str,
        count: usize,
        indent: usize,
    },
    Network {
        index: usize,
        change: &'a Change,
    },
}
type Networks<'a> = Vec<(usize, &'a Change)>;
type Pous<'a> = BTreeMap<String, Networks<'a>>;
type Scopes<'a> = BTreeMap<Option<u64>, Pous<'a>>;
fn groups<'a>(list: &[(usize, &'a Change)]) -> Scopes<'a> {
    let mut groups: Scopes<'a> = BTreeMap::new();
    for &(index, change) in list {
        groups
            .entry(change.location.owner)
            .or_default()
            .entry(change.location.pou.to_lowercase())
            .or_default()
            .push((index, change));
    }
    for pous in groups.values_mut() {
        for networks in pous.values_mut() {
            networks.sort_by_key(|(_, c)| c.location.order);
        }
    }
    groups
}
fn rows<'a>(list: &[(usize, &'a Change)], closed: &BTreeSet<Group>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    for (owner, pous) in groups(list) {
        let first = pous.values().next().and_then(|v| v.first()).unwrap().1;
        let scope = Group::Scope(owner);
        let count = pous.values().map(Vec::len).sum();
        rows.push(Row::Group {
            key: scope.clone(),
            label: &first.location.scope,
            count,
            indent: 0,
        });
        if closed.contains(&scope) {
            continue;
        }
        for (name, networks) in pous {
            let key = Group::Pou(owner, name);
            rows.push(Row::Group {
                key: key.clone(),
                label: &networks[0].1.location.pou,
                count: networks.len(),
                indent: 1,
            });
            if !closed.contains(&key) {
                for (index, change) in networks {
                    rows.push(Row::Network { index, change });
                }
            }
        }
    }
    rows
}
fn group_keys(list: &[(usize, &Change)]) -> BTreeSet<Group> {
    list.iter()
        .flat_map(|(_, c)| {
            [
                Group::Scope(c.location.owner),
                Group::Pou(c.location.owner, c.location.pou.to_lowercase()),
            ]
        })
        .collect()
}
type NetworkKey = (Option<u64>, String, u64);
fn network_key(location: &Location) -> NetworkKey {
    (
        location.owner,
        location.pou.to_lowercase(),
        location.network_id,
    )
}
pub(super) fn reveal(ctx: &egui::Context, state_id: egui::Id, location: &Location) {
    let key = state_id.with("closed-groups");
    ctx.data_mut(|d| {
        let mut closed = d.get_temp::<BTreeSet<Group>>(key).unwrap_or_default();
        closed.remove(&Group::Scope(location.owner));
        closed.remove(&Group::Pou(location.owner, location.pou.to_lowercase()));
        d.insert_temp(key, closed);
        d.insert_temp(state_id.with("reveal-network"), Some(network_key(location)));
    });
}
pub(super) fn show(
    ui: &mut egui::Ui,
    list: &[(usize, &Change)],
    selected: &mut usize,
    state_id: egui::Id,
    signature: &str,
) {
    let key = state_id.with("closed-groups");
    let signature_id = state_id.with("outline-filter");
    let mut closed = ui
        .ctx()
        .data_mut(|d| d.get_temp::<BTreeSet<Group>>(key).unwrap_or_default());
    let mut reveal = ui.ctx().data_mut(|d| {
        d.get_temp::<Option<NetworkKey>>(state_id.with("reveal-network"))
            .flatten()
    });
    let previous = ui.ctx().data_mut(|d| d.get_temp::<String>(signature_id));
    if previous.as_deref() != Some(signature) {
        reveal = list
            .iter()
            .find(|(i, _)| i == selected)
            .map(|(_, c)| network_key(&c.location));
        for key in group_keys(list) {
            closed.remove(&key);
        }
    }
    ui.horizontal(|ui| {
        ui.strong(crate::i18n::tr("Changed networks"));
        if ui.small_button(crate::i18n::tr("Expand all")).clicked() {
            closed.clear();
            reveal = list
                .iter()
                .find(|(i, _)| i == selected)
                .map(|(_, c)| network_key(&c.location));
        }
        if ui.small_button(crate::i18n::tr("Collapse all")).clicked() {
            closed.extend(group_keys(list));
            reveal = None;
        }
    });
    let rows = rows(list, &closed);
    let height = ui.text_style_height(&egui::TextStyle::Button) + 10.;
    let target_row = reveal.as_ref().and_then(|key| {
        rows.iter().position(
            |row| matches!(row,Row::Network{change,..} if &network_key(&change.location)==key),
        )
    });
    let mut scroll = egui::ScrollArea::vertical()
        .max_height(180.)
        .id_salt(state_id.with("tree"));
    if let Some(row) = target_row {
        let old = ui.ctx().data_mut(|d| {
            d.get_temp::<f32>(state_id.with("tree-offset"))
                .unwrap_or(0.)
        });
        let visible = ui.ctx().data_mut(|d| {
            d.get_temp::<f32>(state_id.with("tree-height"))
                .unwrap_or(180.)
        });
        let step = height + ui.spacing().item_spacing.y;
        let top = row as f32 * step;
        if top < old {
            scroll = scroll.vertical_scroll_offset((top - 2. * step).max(0.));
        } else if top + height > old + visible {
            scroll = scroll.vertical_scroll_offset((top + height - visible).max(0.));
        }
    }
    let output = scroll.show_rows(ui, height, rows.len(), |ui, range| {
        for row in &rows[range] {
            match row {
                Row::Group {
                    key,
                    label,
                    count,
                    indent,
                } => {
                    ui.push_id(key, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(height);
                            ui.add_space(*indent as f32 * 16.);
                            let (_, icon) = ui.allocate_exact_size(
                                egui::vec2(16., height - 4.),
                                egui::Sense::click(),
                            );
                            egui::collapsing_header::paint_default_icon(
                                ui,
                                if closed.contains(key) { 0. } else { 1. },
                                &icon,
                            );
                            let caption = format!(
                                "{} ({count})",
                                super::super::display_line(label).replace(['\r', '\n'], " ")
                            );
                            let clicked = ui
                                .add(
                                    egui::Button::new(egui::RichText::new(caption).strong())
                                        .frame(false)
                                        .wrap_mode(egui::TextWrapMode::Truncate),
                                )
                                .on_hover_text(*label)
                                .clicked();
                            if clicked || icon.clicked() {
                                if !closed.remove(key) {
                                    closed.insert(key.clone());
                                }
                                ui.ctx().request_repaint();
                            }
                        });
                    });
                }
                Row::Network { index, change } => {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(height);
                            ui.add_space(48.);
                            let width = (ui.available_width() * 0.60).max(150.);
                            if ui
                                .add_sized(
                                    [width, height - 4.],
                                    egui::Button::new(
                                        super::shown_network(&change.location.network).replace(['\r', '\n'], " "),
                                    )
                                    .selected(*selected == *index)
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                                )
                                .on_hover_text(&change.label)
                                .clicked()
                            {
                                *selected = *index;
                            }
                            ui.add(
                                egui::Label::new(format!("{} · {}", change.shown_summary(), super::fields_text(change.details.len())))
                                .truncate(),
                            )
                            .on_hover_text(change.shown_summary());
                        });
                    });
                }
            }
        }
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(state_id.with("tree-offset"), output.state.clamped_offset().y);
        d.insert_temp(state_id.with("tree-height"), output.inner_rect.height());
        d.insert_temp(key, closed);
        d.insert_temp(signature_id, signature.to_owned());
        d.insert_temp(state_id.with("reveal-network"), Option::<NetworkKey>::None);
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn change(owner: Option<u64>, scope: &str, pou: &str, order: usize) -> Change {
        Change {
            label: format!("{scope}/{pou}/{order}"),
            location: Location {
                owner,
                scope: scope.into(),
                pou: pou.into(),
                network: format!("Network {}", order + 1),
                order,
                network_id: order as u64,
                macro_path: Vec::new(),
            },
            before: None,
            after: None,
            details: Vec::new(),
            search: String::new(),
        }
    }
    #[test]
    fn grouping_uses_identity_and_execution_order_instead_of_path_text() {
        let a = change(Some(1), "Same name / PLC", "POU / nested", 2);
        let b = change(Some(2), "Same name / PLC", "POU / nested", 0);
        let c = change(Some(1), "Same name / PLC", "POU / nested", 0);
        let d = change(None, "Project", "Local", 0);
        let list = vec![(0, &a), (1, &b), (2, &c), (3, &d)];
        let all = rows(&list, &BTreeSet::new());
        let indices: Vec<_> = all
            .iter()
            .filter_map(|r| {
                if let Row::Network { index, .. } = r {
                    Some(*index)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(indices, vec![3, 2, 0, 1]);
        let scopes = all
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Row::Group {
                        key: Group::Scope(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(scopes, 3);
        let closed = [Group::Scope(Some(1))].into_iter().collect();
        assert_eq!(
            rows(&list, &closed)
                .iter()
                .filter(|r| matches!(r, Row::Network { .. }))
                .count(),
            2
        );
    }
    #[test]
    fn navigation_reveals_only_the_selected_scope_and_pou() {
        let a = change(Some(1), "PLC A", "First", 0);
        let b = change(Some(2), "PLC B", "Second", 0);
        let list = vec![(0, &a), (1, &b)];
        let ctx = egui::Context::default();
        let id = egui::Id::unique("outline-test");
        ctx.data_mut(|d| d.insert_temp(id.with("closed-groups"), group_keys(&list)));
        reveal(&ctx, id, &b.location);
        let closed = ctx.data_mut(|d| {
            d.get_temp::<BTreeSet<Group>>(id.with("closed-groups"))
                .unwrap()
        });
        assert!(closed.contains(&Group::Scope(Some(1))));
        assert!(!closed.contains(&Group::Scope(Some(2))));
        assert_eq!(
            rows(&list, &closed)
                .iter()
                .filter(|r| matches!(r, Row::Network { index: 1, .. }))
                .count(),
            1
        );
    }
    #[test]
    fn revealing_a_distant_network_scrolls_virtual_rows_and_filter_changes_expose_hits() {
        fn contains(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| contains(s, needle)),
                _ => false,
            }
        }
        let changes: Vec<_> = (0..200)
            .map(|i| change(Some(1), "PLC / A", "Control / POU", i))
            .collect();
        let list: Vec<_> = changes.iter().enumerate().collect();
        let ctx = egui::Context::default();
        let id = egui::Id::unique("scroll-to-network");
        let mut selected = 199;
        ctx.data_mut(|d| {
            d.insert_temp(id.with("closed-groups"), group_keys(&list));
            d.insert_temp(id.with("outline-filter"), "all".to_owned());
        });
        reveal(&ctx, id, &changes[199].location);
        let draw = |selected: &mut usize, list: &[(usize, &Change)], signature: &str| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| show(ui, list, selected, id, signature));
                },
            )
        };
        let _ = draw(&mut selected, &list, "all");
        let output = draw(&mut selected, &list, "all");
        assert!(output
            .shapes
            .iter()
            .any(|s| contains(&s.shape, "Network 200")));
        assert_eq!(selected, 199);
        ctx.data_mut(|d| d.insert_temp(id.with("closed-groups"), group_keys(&list)));
        let filtered = vec![(199, &changes[199])];
        let _ = draw(&mut selected, &filtered, "search hit");
        let output = draw(&mut selected, &filtered, "search hit");
        assert!(output
            .shapes
            .iter()
            .any(|s| contains(&s.shape, "Network 200")));
        assert!(ctx
            .data_mut(|d| d
                .get_temp::<BTreeSet<Group>>(id.with("closed-groups"))
                .unwrap())
            .is_empty());
    }
    #[test]
    fn initial_selection_keeps_project_and_pou_headers_in_view() {
        let change = change(Some(1), "PLC A", "Control", 0);
        let ctx = egui::Context::default();
        let id = egui::Id::unique("initial-tree-offset");
        let mut selected = 0;
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, &[(0, &change)], &mut selected, id, "all")
            });
        });
        assert_eq!(
            ctx.data_mut(|d| d.get_temp::<f32>(id.with("tree-offset"))),
            Some(0.)
        );
    }
}
