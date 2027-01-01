//! Shared logical extent and view state for the two captured diagram versions.
use super::{Change, Diagram};
use eframe::egui::{self, Rect, Sense, Vec2};
#[derive(Clone, Copy, Debug)]
pub(super) struct Scene {
    pub(super) size: Vec2,
    pub(super) operators: usize,
}
impl Scene {
    fn for_change(change: &Change) -> Self {
        let mut size = Vec2::new(350., 160.);
        let mut operators = 0;
        let mut columns = 1;
        let mut branches = 1;
        for version in [&change.before, &change.after].into_iter().flatten() {
            match version {
                Diagram::Fbd(_, n) => {
                    // As high and wide as the editor makes the canvas (Studio 0.999.282).
                    for b in &n.graph.blocks {
                        size = size.max(Vec2::new(b.x + 220., b.y + b.height() + 15.));
                    }
                }
                Diagram::Sfc(c) => {
                    size = size.max(crate::sfc_ui::step_boxes(c).1);
                }
                Diagram::Ld(r) => {
                    columns = columns.max(
                        r.branches
                            .iter()
                            .map(|b| b.contacts.len())
                            .max()
                            .unwrap_or(1),
                    );
                    branches = branches.max(r.branches.len());
                    operators = operators.max(
                        usize::from(r.comparison.is_some())
                            + usize::from(r.counter.is_some())
                            + usize::from(r.timer.is_some()),
                    );
                    size = size.max(Vec2::new(
                        70. + columns as f32 * 125. + operators as f32 * 140. + 100.,
                        branches as f32 * 95. + 60.,
                    ));
                }
            }
        }
        Self { size, operators }
    }
}
/// A network title with «disabled» after it when the network is switched off.
fn with_state(name: String, enabled: bool) -> String {
    if enabled {
        name
    } else {
        format!("{name} · {}", crate::i18n::tr("deaktivert"))
    }
}
fn element_bounds(version: &Diagram, key: &str, scene: Scene) -> Option<Rect> {
    match version {
        Diagram::Sfc(c) => {
            let (boxes, _) = crate::sfc_ui::step_boxes(c);
            let id = |prefix: &str| {
                key.strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(']'))
                    .and_then(|s| s.parse::<u32>().ok())
            };
            if let Some(id) = id("steps[#") {
                return boxes.get(&id).copied();
            }
            let t = c
                .transitions
                .iter()
                .find(|t| Some(t.id) == id("transitions[#"))?;
            super::sfc_bar(c, &boxes, t).map(|(_, area)| area)
        }
        Diagram::Fbd(_, n) => {
            let block_rect = |id| {
                n.graph
                    .blocks
                    .iter()
                    .find(|b| b.id == id)
                    .map(super::fbd_rect)
            };
            if let Some(id) = key
                .strip_prefix("blocks[#")
                .and_then(|v| v.strip_suffix(']'))
                .and_then(|v| v.parse::<u64>().ok())
            {
                return block_rect(id);
            }
            for w in &n.graph.wires {
                if key == format!("wires[{}:{} -> {}:{}]", w.from, w.from_pin, w.to, w.pin) {
                    let points = super::fbd_wire(n, w)?;
                    return Some(Rect::from_points(&points).expand(8.));
                }
            }
            None
        }
        Diagram::Ld(r) => {
            let right = scene.size.x - 12.;
            let merge = right - 80. - scene.operators as f32 * 140.;
            if key == "Output coil" {
                return Some(Rect::from_center_size(
                    egui::pos2(right - 35., 52.),
                    Vec2::new(75., 65.),
                ));
            }
            if let Some(branch) = key.strip_prefix("branches[") {
                let (number, rest) = branch.split_once(']')?;
                let bi = number.parse::<usize>().ok()?.checked_sub(1)?;
                let b = r.branches.get(bi)?;
                let y = 60. + bi as f32 * 95.;
                if rest.is_empty() {
                    return Some(Rect::from_min_max(
                        egui::pos2(12., y - 40.),
                        egui::pos2(merge, y + 30.),
                    ));
                }
                let ci = rest
                    .strip_prefix(".contacts[")?
                    .strip_suffix(']')?
                    .parse::<usize>()
                    .ok()?
                    .checked_sub(1)?;
                b.contacts.get(ci)?;
                let x = 42. + ci as f32 * (merge - 62.) / b.contacts.len().max(1) as f32;
                return Some(Rect::from_center_size(
                    egui::pos2(x, y - 8.),
                    Vec2::new(70., 65.),
                ));
            }
            let operators = [
                ("Comparison", r.comparison.is_some()),
                ("Counter", r.counter.is_some()),
                ("Timer", r.timer.is_some()),
            ];
            for (i, (name, _)) in operators.iter().filter(|(_, present)| *present).enumerate() {
                if key == *name {
                    return Some(Rect::from_center_size(
                        egui::pos2(merge + 70. + i as f32 * 140., 60.),
                        Vec2::new(125., 65.),
                    ));
                }
            }
            None
        }
    }
}
fn focus_bounds(change: &Change, key: &str, scene: Scene) -> Option<Rect> {
    // An LD branch or contact has its own place in each version (Studio 0.999.283).
    let keys = super::ld_keys(change.before.as_ref(), change.after.as_ref());
    [&change.before, &change.after]
        .into_iter()
        .enumerate()
        .filter_map(|(side, v)| element_bounds(v.as_ref()?, &keys.placed(side, key)?, scene))
        .reduce(|a, b| a.union(b))
}
#[derive(Clone, Debug)]
struct View {
    key: String,
    zoom: f32,
    offset: Vec2,
    fitted: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            key: String::new(),
            zoom: 1.,
            offset: Vec2::ZERO,
            fitted: false,
        }
    }
}
impl View {
    fn fit(&mut self, scene: Scene, viewport: Vec2) {
        self.zoom = (viewport.x / scene.size.x)
            .min(viewport.y / scene.size.y)
            .clamp(0.05, 1.);
        self.offset = Vec2::ZERO;
        self.fitted = true;
    }
    fn focus(&mut self, bounds: Rect, scene: Scene, viewport: Vec2) {
        let bounds = bounds.expand(20.);
        self.zoom = self
            .zoom
            .min((viewport.x / bounds.width()).min(viewport.y / bounds.height()))
            .clamp(0.05, 2.);
        self.offset = (bounds.center().to_vec2() * self.zoom - viewport / 2.)
            .max(Vec2::ZERO)
            .min((scene.size * self.zoom - viewport).max(Vec2::ZERO));
        self.fitted = true;
    }
    fn zoom_to(&mut self, next: f32, anchor: Vec2) {
        let next = if next.is_finite() {
            next.clamp(0.05, 2.)
        } else {
            1.
        };
        self.offset = ((self.offset + anchor) / self.zoom * next - anchor).max(Vec2::ZERO);
        self.zoom = next;
    }
}
fn canvas(
    ui: &mut egui::Ui,
    version: Option<&Diagram>,
    other: Option<&Diagram>,
    after: bool,
    scene: Scene,
    zoom: f32,
    id: egui::Id,
) {
    let (outer, _) = ui.allocate_exact_size(scene.size * zoom, Sense::hover());
    let transform = egui::emath::TSTransform::from_translation(outer.min.to_vec2() * (1. - zoom))
        * egui::emath::TSTransform::from_scaling(zoom);
    let layer = egui::LayerId::new(ui.layer_id().order, id.with("paint"));
    ui.ctx().set_sublayer(ui.layer_id(), layer);
    ui.ctx().set_transform_layer(layer, transform);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .layer_id(layer)
            .max_rect(Rect::from_min_size(outer.min, scene.size)),
    );
    child.set_clip_rect(transform.inverse() * ui.clip_rect().intersect(outer));
    let selected = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(id.with("selected-element")))
        .unwrap_or_default();
    let allowed = ui
        .ctx()
        .data_mut(|d| d.get_temp::<std::collections::BTreeSet<String>>(id.with("pick-allowed")))
        .unwrap_or_default();
    ui.ctx().data_mut(|d| {
        d.insert_temp(child.scope_id().with("pick-allowed"), allowed);
        d.remove::<String>(child.scope_id().with("picked-element"));
    });
    match version {
        Some(Diagram::Fbd(_, n)) => super::fbd(&mut child, n, other, after, scene.size, &selected),
        Some(Diagram::Ld(r)) => super::ld(&mut child, r, other, after, scene, &selected),
        Some(Diagram::Sfc(c)) => super::sfc(&mut child, c, other, after, scene.size, &selected),
        None => {
            child.label(crate::i18n::tr("Ikke med i denne versjonen"));
        }
    }
    if let Some(picked) = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(child.scope_id().with("picked-element")))
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with("picked-element"), picked));
    }
}
pub(super) fn show(ui: &mut egui::Ui, change: &Change, state_id: egui::Id) {
    let id = state_id.with("shared-viewport");
    let scene = Scene::for_change(change);
    let allowed: std::collections::BTreeSet<String> = change
        .details
        .iter()
        .map(|d| super::element_path(&d.path).to_owned())
        .collect();
    let mut view = ui
        .ctx()
        .data_mut(|d| d.get_temp::<View>(id).unwrap_or_default());
    if view.key != change.label {
        view.key = change.label.clone();
        view.fitted = false;
    }
    let viewport = Vec2::new(
        ((ui.available_width() - ui.spacing().item_spacing.x) / 2. - 30.).max(100.),
        240.,
    );
    if !view.fitted {
        view.fit(scene, viewport);
    }
    let selected = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(state_id.with(("property-element", &change.label))))
        .unwrap_or_default();
    let focus = focus_bounds(change, &selected, scene);
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Diagram zoom"));
        let mut percent = view.zoom * 100.;
        if ui
            .add(
                egui::Slider::new(&mut percent, 5. ..=200.)
                    .suffix("%")
                    .logarithmic(true),
            )
            .on_hover_text(crate::i18n::tr("Shared diagram zoom; application zoom stays unchanged."))
            .changed()
        {
            view.zoom_to(percent / 100., viewport / 2.);
        }
        if ui.button(crate::i18n::tr("Fit both")).clicked() {
            view.fit(scene, viewport);
        }
        if ui.button("100%").clicked() {
            view.zoom_to(1., viewport / 2.);
        }
        if ui.button(crate::i18n::tr("Reset pan")).clicked() {
            view.offset = Vec2::ZERO;
        }
        if ui.add_enabled(focus.is_some(), egui::Button::new(crate::i18n::tr("Show selected element")))
            .on_hover_text(crate::i18n::tr("Pan both versions to the selected element. Zoom out when needed to include its old and new positions."))
            .clicked() {
            if let Some(bounds) = focus { view.focus(bounds, scene, viewport); }
        }
    });
    ui.weak(crate::i18n::tr("Click a changed block, connection, contact or coil to inspect its properties. Drag or scroll either diagram to pan both."));
    let desired = view.offset;
    let mut actual = [desired; 2];
    let mut rectangles = [Rect::NOTHING; 2];
    ui.columns(2,|columns|{
        for (side,(version,other,title)) in [(&change.before,&change.after,"Before"),(&change.after,&change.before,"After")].into_iter().enumerate(){
            let ui=&mut columns[side];ui.strong(crate::i18n::tr(title));
            let (name,comment)=match version {
                Some(Diagram::Fbd(order,n))=>(with_state(crate::i18n::format("Nettverk {}: {}",&[&(order+1).to_string(),&n.name]),n.enabled),n.comment.as_str()),
                Some(Diagram::Ld(r))=>(with_state(r.name.clone(),r.enabled),r.comment.as_str()),
                Some(Diagram::Sfc(c))=>(crate::i18n::format("{} trinn / {} overganger",&[&c.steps.len().to_string(),&c.transitions.len().to_string()]),c.reset.as_str()),
                None=>(crate::i18n::tr("Ikke med i denne versjonen").into(),"")
            };
            let line_height=ui.text_style_height(&egui::TextStyle::Body);ui.add_sized([ui.available_width(),line_height],egui::Label::new(name).truncate());ui.add_sized([ui.available_width(),line_height],egui::Label::new(super::super::display_line(comment)).truncate());
            let pane_id=id.with(("pane",side));
            let selected=ui.ctx().data_mut(|d| d.get_temp::<String>(state_id.with(("property-element", &change.label)))).unwrap_or_default();
            ui.ctx().data_mut(|d| {
                d.insert_temp(pane_id.with("selected-element"), selected);
                d.insert_temp(pane_id.with("pick-allowed"), allowed.clone());
                d.remove::<String>(pane_id.with("picked-element"));
            });
            let result=egui::Frame::new().fill(crate::theme::editor()).stroke(egui::Stroke::new(1_f32,crate::theme::border())).inner_margin(4.).show(ui,|ui|egui::ScrollArea::both().scroll_source(egui::scroll_area::ScrollSource { drag: if true { egui::scroll_area::DragScroll::Always } else { egui::scroll_area::DragScroll::Never }, ..Default::default() }).id_salt(pane_id).max_height(260.).min_scrolled_height(260.).auto_shrink([false,false]).scroll_offset(desired).show(ui,|ui|{
                canvas(ui,version.as_ref(),other.as_ref(),side==1,scene,view.zoom,pane_id);
            })).inner;
            if let Some(picked)=ui.ctx().data_mut(|d| d.get_temp::<String>(pane_id.with("picked-element"))) {
                if allowed.contains(&picked) {
                    ui.ctx().data_mut(|d| d.insert_temp(state_id.with(("property-element", &change.label)), picked));
                    ui.ctx().request_repaint();
                }
            }
            actual[side]=result.state.clamped_offset();rectangles[side]=result.inner_rect;
            if let Some(version)=version {
                ui.push_id((id,side),|ui|{ui.collapsing(crate::i18n::tr("Nøyaktige lagrede innstillinger"),|ui|{
                    let full=super::text(version);
                    if ui.small_button(crate::i18n::tr("Copy complete network settings")).clicked(){ui.ctx().copy_text(full.clone());}
                    let lines:Vec<_>=full.lines().take(10000).map(super::super::display_line).collect();
                    if full.lines().count()>10000{ui.weak(crate::i18n::tr("Preview limited to 10,000 lines; Copy preserves complete settings."));}
                    let height=ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both().max_height(260.).id_salt(("settings",side)).show_rows(ui,height,lines.len(),|ui,range|{for line in &lines[range]{ui.monospace(line);}});
                });});
            }
        }
    });
    if let Some(offset) = actual
        .into_iter()
        .find(|offset| (*offset - desired).length_sq() > 0.01)
    {
        view.offset = offset;
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(id, view);
        d.insert_temp(id.with("rectangles"), rectangles);
        d.insert_temp(id.with("offsets"), actual);
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn change(before: Diagram, after: Diagram) -> Change {
        Change {
            label: "Viewport test".into(),
            location: super::super::Location {
                owner: None,
                scope: "Project".into(),
                pou: "Test".into(),
                network: "Network".into(),
                order: 0,
                network_id: 0,
                macro_path: Vec::new(),
            },
            before: Some(before),
            after: Some(after),
            details: Vec::new(),
            search: String::new(),
        }
    }
    #[test]
    fn clicking_either_scaled_diagram_selects_changed_elements_without_editing_sources() {
        let doc = crate::networks::Document::demo();
        let before = Diagram::Fbd(0, doc.networks[0].clone());
        let mut after = before.clone();
        let block = match &mut after {
            Diagram::Fbd(_, n) => {
                n.graph.blocks[0].binding = "Changed".into();
                n.graph.blocks[0].id
            }
            _ => unreachable!(),
        };
        let mut wire_network = doc.networks[0].clone();
        let wire = wire_network.graph.wires[0].clone();
        for b in &mut wire_network.graph.blocks {
            if b.id == wire.from {
                b.x = 20.;
                b.y = 20.;
            } else if b.id == wire.to {
                b.x = 400.;
                b.y = 160.;
            } else {
                b.y = 700.;
            }
        }
        let wire_before = Diagram::Fbd(0, wire_network.clone());
        wire_network.graph.wires[0].inverted = !wire.inverted;
        let wire_after = Diagram::Fbd(0, wire_network);
        let wire_key = format!(
            "wires[{}:{} -> {}:{}]",
            wire.from, wire.from_pin, wire.to, wire.pin
        );
        let rung = crate::ladder::Rung::default();
        let mut changed_rung = rung.clone();
        changed_rung.output = "ChangedOutput".into();
        changed_rung.branches[0].contacts[0].variable = "ChangedContact".into();
        for (before, after, key) in [
            (before, after, format!("blocks[#{block}]")),
            (wire_before, wire_after, wire_key),
            (
                Diagram::Ld(rung.clone()),
                Diagram::Ld(changed_rung.clone()),
                "Output coil".into(),
            ),
            (
                Diagram::Ld(rung),
                Diagram::Ld(changed_rung),
                "branches[1].contacts[1]".into(),
            ),
        ] {
            let mut c = change(before, after);
            c.details = super::super::detail_changes(c.before.as_ref(), c.after.as_ref());
            let original = (
                super::super::text(c.before.as_ref().unwrap()),
                super::super::text(c.after.as_ref().unwrap()),
            );
            for side in [0, 1] {
                let ctx = egui::Context::default();
                let scope = egui::Id::unique("scaled-click-test");
                let target_id = egui::Id::unique(("diagram-pick-test", key.as_str()));
                let selection_id = scope.with(("property-element", &c.label));
                ctx.data_mut(|d| {
                    d.insert_temp(
                        scope.with("shared-viewport"),
                        View {
                            key: c.label.clone(),
                            zoom: 0.5,
                            offset: Vec2::ZERO,
                            fitted: true,
                        },
                    )
                });
                let mut time = 0.;
                let mut frame = |events| {
                    time += 0.1;
                    ctx.data_mut(|d| d.remove::<Vec<Rect>>(target_id));
                    let _ = procerion_ui::preview::run(
                        &ctx,
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                Vec2::new(1400., 900.),
                            )),
                            time: Some(time),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                show(ui, &c, scope);
                            });
                        },
                    );
                };
                frame(vec![]);
                frame(vec![]);
                let targets = ctx.data_mut(|d| d.get_temp::<Vec<Rect>>(target_id).unwrap());
                assert_eq!(targets.len(), 2);
                let pos = targets[side].center();
                frame(vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::default(),
                    }]);
                }
                assert_eq!(
                    ctx.data_mut(|d| d.get_temp::<String>(selection_id)),
                    Some(key.clone())
                );
                ctx.data_mut(|d| d.remove::<String>(selection_id));
                frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }]);
                let end = pos - Vec2::new(35., 15.);
                frame(vec![egui::Event::PointerMoved(end)]);
                frame(vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }]);
                assert!(
                    ctx.data_mut(|d| d.get_temp::<String>(selection_id))
                        .is_none(),
                    "Dragging must not select an element"
                );
                assert_eq!(ctx.zoom_factor(), 1.);
            }
            assert_eq!(original.0, super::super::text(c.before.as_ref().unwrap()));
            assert_eq!(original.1, super::super::text(c.after.as_ref().unwrap()));
        }
    }
    #[test]
    fn focus_includes_old_and_new_positions_and_handles_missing_elements() {
        let doc = crate::networks::Document::demo();
        let before = doc.networks[0].clone();
        let mut after = before.clone();
        let id = after.graph.blocks[0].id;
        after.graph.blocks[0].x = 2500.;
        after.graph.blocks[0].y = 1800.;
        let c = change(Diagram::Fbd(0, before), Diagram::Fbd(0, after));
        let scene = Scene::for_change(&c);
        let key = format!("blocks[#{id}]");
        let bounds = focus_bounds(&c, &key, scene).unwrap();
        let mut view = View::default();
        let viewport = Vec2::new(500., 240.);
        view.focus(bounds, scene, viewport);
        for version in [&c.before, &c.after].into_iter().flatten() {
            let r = element_bounds(version, &key, scene).unwrap();
            let min = r.min.to_vec2() * view.zoom - view.offset;
            let max = r.max.to_vec2() * view.zoom - view.offset;
            assert!(min.x >= -0.01 && min.y >= -0.01);
            assert!(max.x <= viewport.x + 0.01 && max.y <= viewport.y + 0.01);
        }
        assert!(focus_bounds(&c, "Network settings", scene).is_none());
        assert!(focus_bounds(&c, "blocks[#999999]", scene).is_none());
        let r = crate::ladder::Rung::default();
        let c = change(Diagram::Ld(r.clone()), Diagram::Ld(r));
        let scene = Scene::for_change(&c);
        assert!(focus_bounds(&c, "branches[1].contacts[1]", scene).is_some());
        assert!(focus_bounds(&c, "Output coil", scene).is_some());
        assert!(focus_bounds(&c, "Timer", scene).is_none());
        assert!(focus_bounds(&c, "branches[0].contacts[1]", scene).is_none());
    }
    #[test]
    fn shared_extents_include_both_versions_and_fit_and_zoom_preserve_anchor() {
        let f = crate::networks::Document::demo();
        let before = f.networks[0].clone();
        let mut after = before.clone();
        after.graph.blocks[0].x = 2500.;
        after.graph.blocks[0].y = 1800.;
        let c = change(Diagram::Fbd(0, before), Diagram::Fbd(0, after));
        let scene = Scene::for_change(&c);
        let height = c.after.as_ref().map_or(0., |d| match d {
            Diagram::Fbd(_, n) => n.graph.blocks[0].height(),
            _ => 0.,
        });
        assert_eq!(scene.size, Vec2::new(2500. + 220., 1800. + height + 15.));
        let mut view = View::default();
        view.fit(scene, Vec2::new(500., 240.));
        assert!(scene.size.x * view.zoom <= 500.);
        assert!(scene.size.y * view.zoom <= 240.);
        view.zoom = 1.;
        view.offset = Vec2::new(200., 150.);
        let anchor = Vec2::new(200., 100.);
        let world = (view.offset + anchor) / view.zoom;
        view.zoom_to(1.5, anchor);
        assert!(((view.offset + anchor) / view.zoom - world).length() < 0.001);
        assert_eq!(view.zoom, 1.5);
        view.zoom_to(99., anchor);
        assert_eq!(view.zoom, 2.);
        view.zoom_to(f32::NAN, anchor);
        assert_eq!(view.zoom, 1.);
    }
    #[test]
    fn ld_uses_common_columns_branches_and_operator_space() {
        let before = crate::ladder::Rung::default();
        let mut after = before.clone();
        after.branches.push(after.branches[0].clone());
        let contact = after.branches[0].contacts[0].clone();
        after.branches[0].contacts.push(contact);
        after.timer = Some(crate::ladder::Timer {
            kind: crate::ladder::TimerKind::Ton,
            preset_ms: 1000,
            elapsed: String::new(),
        });
        let c = change(Diagram::Ld(before), Diagram::Ld(after));
        let scene = Scene::for_change(&c);
        assert_eq!(scene.operators, 1);
        assert_eq!(scene.size, Vec2::new(560., 250.));
    }
    #[test]
    fn scrolling_either_pane_updates_one_shared_offset_without_editing_diagrams() {
        let f = crate::networks::Document::demo();
        let before = f.networks[0].clone();
        let mut after = before.clone();
        after.graph.blocks[0].x = 2500.;
        after.graph.blocks[0].y = 1800.;
        let c = change(Diagram::Fbd(0, before), Diagram::Fbd(0, after));
        let original_before = super::super::text(c.before.as_ref().unwrap());
        let original_after = super::super::text(c.after.as_ref().unwrap());
        let ctx = egui::Context::default();
        let scope = egui::Id::unique("viewport-input-test");
        let id = scope.with("shared-viewport");
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                View {
                    key: c.label.clone(),
                    zoom: 1.,
                    offset: Vec2::ZERO,
                    fitted: true,
                },
            )
        });
        let mut time = 0.;
        let mut frame = |events| {
            time += 0.1;
            let _ = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1400., 900.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        show(ui, &c, scope);
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![]);
        for side in [0, 1] {
            let rectangles =
                ctx.data_mut(|d| d.get_temp::<[Rect; 2]>(id.with("rectangles")).unwrap());
            frame(vec![
                egui::Event::PointerMoved(rectangles[side].center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    delta: Vec2::new(-100., -80.),
                    modifiers: egui::Modifiers::default(),
                },
            ]);
            frame(vec![egui::Event::PointerMoved(egui::pos2(1., 1.))]);
            frame(vec![]);
            let view = ctx.data_mut(|d| d.get_temp::<View>(id).unwrap());
            let offsets = ctx.data_mut(|d| d.get_temp::<[Vec2; 2]>(id.with("offsets")).unwrap());
            assert!(view.offset.x > 0. || view.offset.y > 0.);
            assert!((offsets[0] - offsets[1]).length() < 0.1);
        }
        let rectangles = ctx.data_mut(|d| d.get_temp::<[Rect; 2]>(id.with("rectangles")).unwrap());
        let start = rectangles[1].right_bottom() - Vec2::new(35., 35.);
        let old = ctx.data_mut(|d| d.get_temp::<View>(id).unwrap().offset);
        frame(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ]);
        frame(vec![egui::Event::PointerMoved(start - Vec2::new(70., 45.))]);
        frame(vec![egui::Event::PointerButton {
            pos: start - Vec2::new(70., 45.),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
        for _ in 0..20 {
            frame(vec![egui::Event::PointerMoved(egui::pos2(1., 1.))]);
        }
        let view = ctx.data_mut(|d| d.get_temp::<View>(id).unwrap());
        assert!(view.offset.x > old.x || view.offset.y > old.y);
        let offsets = ctx.data_mut(|d| d.get_temp::<[Vec2; 2]>(id.with("offsets")).unwrap());
        assert!((offsets[0] - offsets[1]).length() < 0.1);
        assert_eq!(
            original_before,
            super::super::text(c.before.as_ref().unwrap())
        );
        assert_eq!(
            original_after,
            super::super::text(c.after.as_ref().unwrap())
        );
        assert_eq!(ctx.zoom_factor(), 1.);
    }
}
