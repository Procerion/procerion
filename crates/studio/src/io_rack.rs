use crate::io_topology::Module;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::{collections::BTreeMap, path::PathBuf};

pub struct Rack {
    pub list: bool,
    pub hidden: bool,
    height: f32,
    revealed: Option<u16>,
    textures: BTreeMap<String, Option<egui::TextureHandle>>,
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            list: false,
            hidden: false,
            height: 180.,
            revealed: None,
            textures: BTreeMap::new(),
        }
    }
}

// Terminal filenames describe generic artwork, not exact article variants.
fn artwork(model: &str) -> Option<&'static str> {
    match model {
        "750-362" => Some("Coupler/07500362.bmp"),
        "750-400" => Some("Terminal/0750_DI_01.bmp"),
        "750-504" | "750-507" | "750-508" => Some("Terminal/0750_DO_01.bmp"),
        "750-466" => Some("Terminal/0750_AI_01.bmp"),
        _ => None,
    }
}
impl Rack {
    fn texture(&mut self, ctx: &egui::Context, model: &str) -> Option<egui::TextureHandle> {
        let file = artwork(model)?;
        self.textures
            .entry(file.into())
            .or_insert_with(|| {
                let root = std::env::var_os("ProgramFiles(x86)")?;
                let path = PathBuf::from(root)
                    .join("WAGO Software/WAGO-IO-CHECK 3/Image")
                    .join(file);
                let bytes = std::fs::read(path).ok()?;
                let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Bmp)
                    .ok()?
                    .into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                Some(ctx.load_texture(
                    file,
                    egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                    egui::TextureOptions::LINEAR,
                ))
            })
            .clone()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        modules: &[Module],
        slots: &[u16],
        visible: &[u16],
        selected: &mut u16,
    ) -> bool {
        let mut setup = false;
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            if ui.button(if self.hidden {crate::i18n::tr("Show overview")} else {crate::i18n::tr("Hide overview")}).on_hover_text(crate::i18n::tr("Hide the rack or table to leave more room for channels and values. Selection and readings are kept.")).clicked() { self.hidden = !self.hidden; self.revealed = None; }
            if self.hidden {
                let current = modules.iter().find(|module| module.slot == *selected);
                let label = current.map_or_else(|| crate::i18n::format("Slot {} · {}", &[&selected.to_string(), crate::i18n::tr("Not configured")]), |module|crate::i18n::format("Slot {} · {}", &[&module.slot.to_string(), &module.model]));
                egui::ComboBox::from_id_salt("compact-module-picker").selected_text(label).width(160.).show_ui(ui, |ui| {
                    for slot in visible {
                        let model=modules.iter().find(|module| module.slot == *slot).map_or(crate::i18n::tr("Not configured"), |module|module.model.as_str());
                        ui.selectable_value(selected, *slot, crate::i18n::format("Slot {} · {}", &[&slot.to_string(), model]));
                    }
                    if visible.is_empty() {ui.weak(crate::i18n::tr("No modules match this search."));}
                });
            } else {
            for (list, label) in [(false, crate::i18n::tr("As a rack")), (true, crate::i18n::tr("As a list"))] {
                if ui.selectable_label(self.list == list, label).on_hover_text(if list {crate::i18n::tr("Show the same modules as a table")} else {crate::i18n::tr("Show the same modules as a graphical rack")}).clicked() {self.list = list;}
            }
            if !self.list {
                ui.label(crate::i18n::tr("Size"));
                ui.add(egui::Slider::new(&mut self.height, 140.0..=280.0).show_value(false))
                    .on_hover_text(crate::i18n::tr("Adjust rack height to leave more room for channels. Saved for this view session."));
                if ui.small_button(crate::i18n::tr("Reset")).clicked() { self.height = 180.; }
            }
            ui.weak("Info").on_hover_text(crate::i18n::tr("Click a module to open its channels. Rack order follows project slots. The bar and count show mapped variables only, not verified physical channels or runtime activity. Images are illustrations, not live LED states. Local WAGO images are used when installed; otherwise schematic symbols are shown. Scan-only modules do not identify exact digital article numbers."));
            }
            let previous = adjacent(visible, *selected, false);
            let next = adjacent(visible, *selected, true);
            ui.separator();
            if crate::icons::tool(ui, previous.is_some(), "disclosure-left", "Previous module").clicked() { *selected = previous.unwrap(); }
            if crate::icons::tool(ui, next.is_some(), "disclosure-right", "Next module").clicked() { *selected = next.unwrap(); }
            let unmapped = next_unmapped(modules, visible, *selected);
            if ui.add_enabled(unmapped.is_some(), egui::Button::new(crate::i18n::tr("Next unmapped"))).on_hover_text(crate::i18n::tr("Go to the next visible module with an unassigned channel; wraps at the end. No mappings are changed.")).clicked() { *selected = unmapped.unwrap(); }
        });
        if self.list || self.hidden {
            return false;
        }
        let reveal = self.revealed != Some(*selected);
        let mut scroll = egui::ScrollArea::horizontal().id_salt("physical-rack");
        if reveal {
            if let Some(index) = slots.iter().position(|slot| *slot == *selected) {
                let center = 107. + index as f32 * 59. + 28.;
                scroll =
                    scroll.horizontal_scroll_offset((center - ui.available_width() / 2.).max(0.));
            }
        }
        scroll.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                if self
                    .card(ui, None, 0, false, true)
                    .on_hover_text(crate::i18n::tr("Open coupler settings: name, IP address, port and Unit ID"))
                    .clicked()
                {
                    setup = true;
                }
                for slot in slots {
                    let module = modules.iter().find(|module| module.slot == *slot);
                    let response = self.card(
                        ui,
                        module,
                        *slot,
                        *selected == *slot,
                        visible.contains(slot),
                    );
                    let description = module.map_or_else(
                        || crate::i18n::tr("Reported slot · exact module not configured").into(),
                        |module| {
                            let count = |keep: fn(&&crate::io_mapping::Channel) -> bool| {
                                module.channels.iter().filter(keep).count().to_string()
                            };
                            crate::i18n::format(
                                "{} channels · {} mapped · {} addresses checked",
                                &[
                                    &module.channels.len().to_string(),
                                    &count(|c| c.target.is_some()),
                                    &count(|c| c.address_confirmed),
                                ],
                            )
                        },
                    );
                    if response.on_hover_text(description).clicked() {
                        *selected = *slot;
                    }
                }
            });
        });
        self.revealed = Some(*selected);
        setup
    }

    fn card(
        &mut self,
        ui: &mut egui::Ui,
        module: Option<&Module>,
        slot: u16,
        selected: bool,
        matched: bool,
    ) -> egui::Response {
        let model = if slot == 0 {
            "750-362"
        } else {
            module.map_or(crate::i18n::tr("Unknown"), |module| module.model.as_str())
        };
        let width = if slot == 0 { 104. } else { 56. };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, self.height), Sense::click());
        let accent = crate::theme::accent();
        let border = if selected {
            accent
        } else if response.hovered() {
            crate::theme::wire()
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        };
        ui.painter().rect(
            rect.shrink(1.),
            4.,
            if selected {
                crate::theme::selection()
            } else {
                ui.visuals().extreme_bg_color
            },
            Stroke::new(if selected { 2_f32 } else { 1_f32 }, border),
            egui::StrokeKind::Inside,
        );
        let text = if matched {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        ui.painter().text(
            rect.center_top() + Vec2::new(0., 12.),
            egui::Align2::CENTER_CENTER,
            if slot == 0 {
                crate::i18n::tr("Coupler").into()
            } else {
                crate::i18n::format("Slot {}", &[&slot.to_string()])
            },
            egui::FontId::proportional(12.),
            text,
        );
        let area = Rect::from_min_max(rect.min + Vec2::new(5., 27.), rect.max - Vec2::new(5., 43.));
        if let Some(texture) = self.texture(ui.ctx(), model) {
            let size = texture.resolution_vec2();
            let scale = (area.width() / size.x).min(area.height() / size.y);
            let image = Rect::from_center_size(area.center(), size * scale);
            ui.painter().image(
                texture.id(),
                image,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                if matched {
                    Color32::WHITE
                } else {
                    Color32::from_white_alpha(75)
                },
            );
        } else {
            ui.painter()
                .rect_filled(area.shrink(4.), 2., Color32::from_rgb(86, 96, 103));
            ui.painter().rect_filled(
                Rect::from_min_size(
                    area.min + Vec2::new(7., 6.),
                    Vec2::new(area.width() - 14., 9.),
                ),
                1.,
                Color32::from_rgb(115, 162, 180),
            );
            let painter = ui.painter().with_clip_rect(area);
            for row in 0..6 {
                for col in 0..2 {
                    painter.circle_stroke(
                        area.min
                            + Vec2::new(
                                14. + col as f32 * (area.width() - 28.),
                                28. + row as f32 * ((area.height() - 42.) / 5.),
                            ),
                        5.,
                        Stroke::new(1.5_f32, Color32::LIGHT_GRAY),
                    );
                }
            }
        }
        ui.painter().text(
            rect.center_bottom() - Vec2::new(0., 30.),
            egui::Align2::CENTER_CENTER,
            model,
            egui::FontId::proportional(11.),
            text,
        );
        let mapped = module.map_or(0, |module| {
            module
                .channels
                .iter()
                .filter(|c| c.target.is_some())
                .count()
        });
        let total = module.map_or(0, |module| module.channels.len());
        let footer = if !matched {
            crate::i18n::tr("Filtered out").into()
        } else if slot == 0 {
            crate::i18n::tr("Illustration").into()
        } else if total == 0 {
            crate::i18n::tr("No channels").into()
        } else {
            crate::i18n::format("{}/{} mapped", &[&mapped.to_string(), &total.to_string()])
        };
        if total > 0 {
            let bar = Rect::from_min_size(
                rect.left_bottom() + Vec2::new(5., -4.),
                Vec2::new(rect.width() - 10., 2.),
            );
            ui.painter().rect_filled(bar, 0., Color32::from_gray(60));
            let fill = Rect::from_min_size(
                bar.min,
                Vec2::new(bar.width() * mapped as f32 / total as f32, bar.height()),
            );
            ui.painter().rect_filled(
                fill,
                0.,
                if matched {
                    Color32::from_rgb(100, 181, 208)
                } else {
                    Color32::from_gray(95)
                },
            );
        }
        ui.painter().text(
            rect.center_bottom() - Vec2::new(0., 13.),
            egui::Align2::CENTER_CENTER,
            footer,
            egui::FontId::proportional(9.),
            ui.visuals().weak_text_color(),
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

// Numeric slot order is stable even when the project stores modules out of order.
fn adjacent(slots: &[u16], current: u16, forward: bool) -> Option<u16> {
    if forward {
        slots.iter().copied().filter(|slot| *slot > current).min()
    } else {
        slots.iter().copied().filter(|slot| *slot < current).max()
    }
}
fn next_unmapped(modules: &[Module], visible: &[u16], current: u16) -> Option<u16> {
    let slots: Vec<_> = modules
        .iter()
        .filter(|module| {
            visible.contains(&module.slot)
                && module
                    .channels
                    .iter()
                    .any(|channel| channel.target.is_none())
        })
        .map(|module| module.slot)
        .collect();
    adjacent(&slots, current, true).or_else(|| slots.into_iter().min())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_respects_filter_gaps_and_boundaries() {
        let slots = [9, 2, 5];
        assert_eq!(adjacent(&slots, 2, false), None);
        assert_eq!(adjacent(&slots, 2, true), Some(5));
        assert_eq!(adjacent(&slots, 8, false), Some(5));
        assert_eq!(adjacent(&slots, 5, true), Some(9));
        assert_eq!(adjacent(&slots, 9, true), None);
        assert_eq!(adjacent(&[], 0, true), None);
    }
    #[test]
    fn unmapped_navigation_wraps_skips_empty_and_keeps_project_unchanged() {
        let make = |slot, channels| Module { submodule: String::new(), parameters: Vec::new(),
            slot,
            model: "750-400".into(),
            version: String::new(),
            source_hash: String::new(),
            channels,
        };
        let mut mapped = crate::io_mapping::Channel::new(1);
        mapped.target = Some(crate::io_mapping::Target {
            source: "Main".into(),
            scope: "local".into(),
            instance: "MainInstance".into(),
            path: "MainInstance.Enable".into(),
            datatype: crate::io_mapping::DataType::Bool,
            writable: true,
        });
        let modules = vec![
            make(7, vec![crate::io_mapping::Channel::new(1)]),
            make(3, vec![mapped]),
            make(5, vec![]),
            make(1, vec![crate::io_mapping::Channel::new(1)]),
        ];
        let before = modules.clone();
        assert_eq!(next_unmapped(&modules, &[1, 3, 5, 7], 1), Some(7));
        assert_eq!(next_unmapped(&modules, &[1, 3, 5, 7], 7), Some(1));
        assert_eq!(next_unmapped(&modules, &[3, 5], 1), None);
        assert_eq!(next_unmapped(&modules, &[], 1), None);
        assert_eq!(modules, before);
    }
}
