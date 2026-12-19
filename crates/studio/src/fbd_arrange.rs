//! Explicit, transactional layout commands. Logic, wires and block identities never change.
use crate::networks::Network;
use std::collections::BTreeSet;
#[derive(Clone, Copy)]
pub enum Action { Left, CenterX, Right, Top, CenterY, Bottom, SpaceX, SpaceY }
impl Action {
    pub const ALL: [Self; 8] = [Self::Left, Self::CenterX, Self::Right, Self::Top, Self::CenterY, Self::Bottom, Self::SpaceX, Self::SpaceY];
    pub fn id(self) -> &'static str {
        match self { Self::Left => "left", Self::CenterX => "center-x", Self::Right => "right", Self::Top => "top", Self::CenterY => "center-y", Self::Bottom => "bottom", Self::SpaceX => "space-x", Self::SpaceY => "space-y" }
    }
    pub fn label(self) -> &'static str {
        match self { Self::Left => crate::i18n::tr("Align left edges"), Self::CenterX => "Align horizontal centers", Self::Right => "Align right edges", Self::Top => "Align top edges", Self::CenterY => "Align vertical centers", Self::Bottom => "Align bottom edges", Self::SpaceX => "Equal horizontal gaps", Self::SpaceY => "Equal vertical gaps" }
    }
    pub fn minimum(self) -> usize { if matches!(self, Self::SpaceX | Self::SpaceY) { 3 } else { 2 } }
}
pub fn apply(network: &mut Network, ids: &BTreeSet<u64>, action: Action) -> Result<(), String> {
    let blocks: Vec<_> = network.graph.blocks.iter().enumerate().filter(|(_, b)| ids.contains(&b.id)).collect();
    if blocks.len() != ids.len() || blocks.len() < action.minimum() {
        return Err(format!("Select at least {} blocks in the same network", action.minimum()));
    }
    if blocks.iter().any(|(_, b)| !b.x.is_finite() || !b.y.is_finite()) { return Err("Block positions must be finite".into()); }
    let min_x = blocks.iter().map(|(_, b)| b.x).fold(f32::INFINITY, f32::min);
    let max_x = blocks.iter().map(|(_, b)| b.x).fold(0., f32::max);
    let min_y = blocks.iter().map(|(_, b)| b.y).fold(f32::INFINITY, f32::min);
    let bottom = blocks.iter().map(|(_, b)| b.y + b.height()).fold(0., f32::max);
    let mut plan: Vec<_> = blocks.iter().map(|(index, b)| {
        let (x, y) = match action {
            Action::Left => (min_x, b.y), Action::CenterX => ((min_x + max_x) / 2., b.y),
            Action::Right => (max_x, b.y), Action::Top => (b.x, min_y),
            Action::CenterY => (b.x, (min_y + bottom - b.height()) / 2.),
            Action::Bottom => (b.x, bottom - b.height()), _ => (b.x, b.y),
        };
        (*index, x, y)
    }).collect();
    if matches!(action, Action::SpaceX | Action::SpaceY) {
        let horizontal = matches!(action, Action::SpaceX);
        let mut ordered = blocks.clone();
        let start = |b: &crate::fbd::Block| if horizontal { b.x } else { b.y };
        let extent = |b: &crate::fbd::Block| if horizontal { 180. } else { b.height() };
        ordered.sort_by(|(_, a), (_, b)| start(a).total_cmp(&start(b)).then(a.id.cmp(&b.id)));
        let first = ordered.first().unwrap().1;
        let last = ordered.last().unwrap().1;
        let gap = (start(last) + extent(last) - start(first) - ordered.iter().map(|(_, b)| extent(b)).sum::<f32>()) / (ordered.len() - 1) as f32;
        if gap < 0. { return Err("The selection needs more room for equal gaps without overlap".into()); }
        plan.clear();
        let mut cursor = start(first);
        for (position, (index, block)) in ordered.iter().enumerate() {
            let value = if position + 1 == ordered.len() { start(last) } else { cursor };
            plan.push((*index, if horizontal { value } else { block.x }, if horizontal { block.y } else { value }));
            cursor += extent(block) + gap;
        }
    }
    if plan.iter().any(|(_, x, y)| !x.is_finite() || !y.is_finite() || !(0. ..=4000.).contains(x) || !(0. ..=3000.).contains(y)) {
        return Err("The arrangement would exceed the canvas limits".into());
    }
    for (index, x, y) in plan { network.graph.blocks[index].x = x; network.graph.blocks[index].y = y; }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fbd::BlockKind, networks::Document};
    #[test]
    fn alignments_change_only_selected_positions_and_handle_different_heights() {
        for action in Action::ALL.into_iter().take(6) {
            let mut network = Document::demo().networks.remove(0);
            network.graph.blocks[1].kind = BlockKind::And;
            network.graph.blocks[1].input_count = 8;
            network.graph.blocks[1].y = 250.;
            let before = network.clone();
            apply(&mut network, &[1, 2].into(), action).unwrap();
            let a = &network.graph.blocks[0]; let b = &network.graph.blocks[1];
            match action {
                Action::Left | Action::Right | Action::CenterX => assert_eq!(a.x, b.x),
                Action::Top => assert_eq!(a.y, b.y),
                Action::CenterY => assert!((a.y + a.height()/2. - b.y - b.height()/2.).abs() < 0.01),
                Action::Bottom => assert_eq!(a.y + a.height(), b.y + b.height()), _ => unreachable!(),
            }
            for (block, old) in network.graph.blocks.iter_mut().zip(&before.graph.blocks) { block.x = old.x; block.y = old.y; }
            assert_eq!(network, before);
        }
    }
    #[test]
    fn horizontal_distribution_keeps_endpoints_and_sets_equal_gaps() {
        let mut network = Document::demo().networks.remove(0);
        network.graph.blocks[2].x = 1000.;
        let before = network.clone();
        apply(&mut network, &[1, 2, 3].into(), Action::SpaceX).unwrap();
        let b = &network.graph.blocks;
        assert_eq!(b[0], before.graph.blocks[0]); assert_eq!(b[2], before.graph.blocks[2]);
        assert!(((b[1].x-b[0].x-180.) - (b[2].x-b[1].x-180.)).abs() < 0.01);
        assert_eq!(network.graph.wires, before.graph.wires);
    }
    #[test]
    fn vertical_distribution_accounts_for_block_heights() {
        let mut network = Document::demo().networks.remove(0);
        network.graph.blocks[1].kind = BlockKind::And;
        network.graph.blocks[1].input_count = 8;
        network.graph.blocks[1].y = 400.; network.graph.blocks[2].y = 1500.;
        let before = network.clone();
        apply(&mut network, &[1, 2, 3].into(), Action::SpaceY).unwrap();
        let b = &network.graph.blocks;
        assert_eq!(b[0], before.graph.blocks[0]); assert_eq!(b[2], before.graph.blocks[2]);
        assert!(((b[1].y-b[0].y-b[0].height()) - (b[2].y-b[1].y-b[1].height())).abs() < 0.01);
    }
    #[test]
    fn invalid_selections_and_too_little_space_leave_network_unchanged() {
        let mut network = Document::demo().networks.remove(0);
        network.graph.blocks[1].x = 50.; network.graph.blocks[2].x = 60.;
        let before = network.clone();
        assert!(apply(&mut network, &[1, 2, 3].into(), Action::SpaceX).is_err());
        assert_eq!(network, before);
        assert!(apply(&mut network, &[1, 99].into(), Action::Left).is_err());
        assert!(apply(&mut network, &[1, 2].into(), Action::SpaceY).is_err());
        assert_eq!(network, before);
    }
}
