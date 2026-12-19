//! In-memory FBD group clipboard; never includes wires to unselected blocks.
use crate::{fbd::{Block, BlockKind, Wire}, networks::{Document, Network}};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone)]
pub struct Fragment {
    pub blocks: Vec<Block>,
    pub wires: Vec<Wire>,
}
impl Fragment {
    pub fn capture(network: &Network, ids: &BTreeSet<u64>) -> Option<Self> {
        let blocks: Vec<_> = network.graph.blocks.iter().filter(|b| ids.contains(&b.id)).cloned().collect();
        if blocks.len() < 2 { return None; }
        Some(Self { blocks, wires: network.graph.wires.iter()
            .filter(|w| ids.contains(&w.from) && ids.contains(&w.to)).cloned().collect() })
    }
    pub fn supported(&self, supported: &[String]) -> bool {
        self.blocks.iter().all(|b| supported.iter().any(|kind| kind == b.kind.id()))
    }
    pub fn paste(&self, document: &mut Document, network: u64, moving: bool) -> Result<Vec<u64>, String> {
        if self.blocks.is_empty() || document.block_count() + self.blocks.len() > 512
            || document.networks.iter().map(|n| n.graph.wires.len()).sum::<usize>() + self.wires.len() > 1024 {
            return Err("Block or wire limit reached".into());
        }
        let mut candidate = document.clone();
        let graph = &mut candidate.networks.iter_mut().find(|n| n.id == network)
            .ok_or("Select a network first")?.graph;
        let min_x = self.blocks.iter().map(|b| b.x).fold(f32::INFINITY, f32::min);
        let min_y = self.blocks.iter().map(|b| b.y).fold(f32::INFINITY, f32::min);
        let width = self.blocks.iter().map(|b| b.x + 180.).fold(0., f32::max) - min_x;
        let height = self.blocks.iter().map(|b| b.y + b.height()).fold(0., f32::max) - min_y;
        if !width.is_finite() || !height.is_finite() || width > 4000. || height > 3000. {
            return Err("No free space for the copied selection".into());
        }
        let original = moving.then_some((min_x, min_y));
        let preferred = [(((min_x + width + 24.) / 24.).ceil() * 24., min_y),
                         (min_x, ((min_y + height + 24.) / 24.).ceil() * 24.)];
        let (x, y) = original.into_iter().chain(preferred)
            .chain((0..=125).flat_map(|row| (0..=166).map(move |col| (col as f32 * 24., row as f32 * 24.))))
            .find(|&(x, y)| x >= 0. && y >= 0. && x + width <= 4000. && y + height <= 3000.
                && graph.blocks.iter().all(|b| x + width + 12. <= b.x || b.x + 192. <= x
                    || y + height + 12. <= b.y || b.y + b.height() + 12. <= y))
            .ok_or("No free space for the copied selection")?;
        let mut ids = BTreeMap::new();
        for source in &self.blocks {
            let id = (1..=513).find(|id| graph.blocks.iter().all(|b| b.id != *id))
                .ok_or("Block limit reached")?;
            let mut block = source.clone();
            block.id = id;
            if !moving || graph.blocks.iter().any(|b| b.name.eq_ignore_ascii_case(&source.name)) {
                block.name = crate::networks::copy_name(&source.name, graph.blocks.iter().map(|b| b.name.as_str()));
            }
            block.x = x + source.x - min_x;
            block.y = y + source.y - min_y;
            if !moving && block.kind == BlockKind::Output { block.binding.clear(); }
            ids.insert(source.id, id);
            graph.blocks.push(block);
        }
        for wire in &self.wires {
            let mut wire = wire.clone();
            wire.from = *ids.get(&wire.from).ok_or("Clipboard wire source is missing")?;
            wire.to = *ids.get(&wire.to).ok_or("Clipboard wire target is missing")?;
            graph.wires.push(wire);
        }
        candidate.validate()?;
        *document = candidate;
        Ok(self.blocks.iter().map(|b| ids[&b.id]).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragment_remaps_internal_wires_and_preserves_geometry_and_wire_flags() {
        let mut document = Document::demo();
        document.networks[0].graph.wires[0].inverted = true;
        document.networks[0].graph.wires[0].feedback = true;
        let fragment = Fragment::capture(&document.networks[0], &[1, 2].into()).unwrap();
        assert_eq!(fragment.wires.len(), 1);
        let old = document.clone();
        let ids = fragment.paste(&mut document, 2, false).unwrap();
        assert_eq!(document.networks[0], old.networks[0]);
        assert_eq!(document.networks[1].graph.blocks.len(), 5);
        let graph = &document.networks[1].graph;
        let a = graph.blocks.iter().find(|b| b.id == ids[0]).unwrap();
        let b = graph.blocks.iter().find(|b| b.id == ids[1]).unwrap();
        assert_eq!(b.x - a.x, fragment.blocks[1].x - fragment.blocks[0].x);
        assert_eq!(b.y - a.y, fragment.blocks[1].y - fragment.blocks[0].y);
        let mut wire = fragment.wires[0].clone();
        wire.from = ids[0]; wire.to = ids[1];
        assert_eq!(graph.wires.last(), Some(&wire));
        assert!(ids.iter().all(|id| *id > 3));
        document.validate().unwrap();
    }
    #[test]
    fn copied_outputs_clear_binding_but_first_cut_paste_preserves_it() {
        for moving in [false, true] {
            let mut document = Document::demo();
            document.networks[0].graph.blocks[2].binding = "Lamp".into();
            let fragment = Fragment::capture(&document.networks[0], &[2, 3].into()).unwrap();
            let target = document.add_network().unwrap();
            let ids = fragment.paste(&mut document, target, moving).unwrap();
            let output = document.networks.last().unwrap().graph.blocks.iter().find(|b| b.id == ids[1]).unwrap();
            assert_eq!(output.binding, if moving { "Lamp" } else { "" });
        }
    }
    #[test]
    fn invalid_target_limit_and_no_room_do_not_partially_modify_document() {
        let mut document = Document::demo();
        let mut fragment = Fragment::capture(&document.networks[0], &[1, 2].into()).unwrap();
        let before = document.clone();
        assert!(fragment.paste(&mut document, 999, false).is_err());
        assert_eq!(document, before);
        fragment.blocks[0].x = 0.; fragment.blocks[1].x = 3900.;
        assert!(fragment.paste(&mut document, 2, false).is_err());
        assert_eq!(document, before);
        fragment.blocks = vec![fragment.blocks[0].clone(); 512];
        assert!(fragment.paste(&mut document, 2, false).is_err());
        assert_eq!(document, before);
    }
    #[test]
    fn profile_must_support_every_selected_block() {
        let document = Document::demo();
        let fragment = Fragment::capture(&document.networks[0], &[1, 2].into()).unwrap();
        let one = vec![fragment.blocks[0].kind.id().into()];
        assert!(!fragment.supported(&one));
        let both = fragment.blocks.iter().map(|b| b.kind.id().into()).collect::<Vec<_>>();
        assert!(fragment.supported(&both));
    }
}
