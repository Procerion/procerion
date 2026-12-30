//! Ordered FBD networks. Wires and BOOL previews are local to each network.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use crate::fbd::Graph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    pub id: u64,
    pub name: String,
    pub comment: String,
    /// The diagram's permanent ID (Studio 0.999.374), given when the diagrams are exported for the
    /// electrical design: it stays when the network is renamed, moved or changed. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    /// Where a jump goes (IEC 61131-3 table 75). A plain value, so before the graph (TOML).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub graph: Graph,
}
fn enabled_default() -> bool {
    true
}
pub fn copy_name<'a>(source: &str, names: impl Iterator<Item = &'a str>) -> String {
    let existing: BTreeSet<_> = names.map(str::to_lowercase).collect();
    let base = format!("{source} copy");
    std::iter::once(base.clone())
        .chain((2..).map(|number| format!("{base} {number}")))
        .find(|name| !existing.contains(&name.to_lowercase()))
        .expect("A finite set of names always has an unused suffix")
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub schema_version: u32,
    pub networks: Vec<Network>,
}
impl Default for Document {
    fn default() -> Self {
        let mut document = Self {
            schema_version: 2,
            networks: Vec::new(),
        };
        document
            .add_network()
            .expect("The empty document has capacity");
        document
    }
}
impl Document {
    pub fn demo() -> Self {
        let mut document = Self::default();
        document.networks[0].name = "Startbetingelse".into();
        document.networks[0].comment = "Enable -> NOT -> Lamp".into();
        document.networks[0].graph = Graph::default();
        document.add_network().unwrap();
        document.networks[1].name = "Tillatelse".into();
        document.networks[1].comment = "Et eget network med uavhengige BOOL-signaler".into();
        let graph = &mut document.networks[1].graph;
        *graph = Graph::default();
        graph.blocks[1].kind = crate::fbd::BlockKind::And;
        graph.blocks[1].name = "Permit".into();
        document
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 2 || self.networks.is_empty() || self.networks.len() > 128 {
            return Err(procerion_i18n::tr("Dokumentet må ha 1–128 networks og skjema 2").into());
        }
        let mut ids = BTreeSet::new();
        let mut blocks = 0;
        let mut wires = 0;
        for network in &self.networks {
            if network.id == 0 || !ids.insert(network.id) || network.name.trim().is_empty() {
                return Err(procerion_i18n::tr("Networks krever unike ID-er og navn som ikke er tomme").into());
            }
            network.graph.validate()?;
            blocks += network.graph.blocks.len();
            wires += network.graph.wires.len();
        }
        if blocks > 512 || wires > 1024 {
            return Err(procerion_i18n::tr("Dokumentet overskrider 512 blokker eller 1024 koblinger").into());
        }
        Ok(())
    }
    pub fn from_toml(text: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Header {
            schema_version: u32,
        }
        let header: Header = toml::from_str(text).map_err(|e| e.to_string())?;
        let document = match header.schema_version {
            1 => Self {
                schema_version: 2,
                networks: vec![Network { uid: String::new(), label: String::new(),
                    enabled: true,
                    id: 1,
                    name: "Network 1".into(),
                    comment: "Importert fra FBD-skjema 1".into(),
                    graph: toml::from_str(text).map_err(|e| e.to_string())?,
                }],
            },
            2 => toml::from_str(text).map_err(|e| e.to_string())?,
            _ => return Err(procerion_i18n::tr("Ukjent FBD-skjema").into()),
        };
        document.validate()?;
        Ok(document)
    }
    pub fn add_network(&mut self) -> Result<u64, String> {
        if self.networks.len() >= 128 {
            return Err(procerion_i18n::tr("At most 128 networks").into());
        }
        let id = (1..=129)
            .find(|id| self.networks.iter().all(|n| n.id != *id))
            .unwrap();
        self.networks.push(Network { uid: String::new(), label: String::new(),
            enabled: true,
            id,
            name: format!("Network {id}"),
            comment: String::new(),
            graph: Graph {
                schema_version: 1,
                blocks: vec![],
                wires: vec![],
            },
        });
        Ok(id)
    }
    pub fn remove_network(&mut self, id: u64) -> bool {
        if self.networks.len() == 1 {
            return false;
        }
        let before = self.networks.len();
        self.networks.retain(|n| n.id != id);
        before != self.networks.len()
    }
    pub fn insert_network(&mut self, target: u64, before: bool) -> Result<u64, String> {
        if !self.networks.iter().any(|n| n.id == target) {
            return Err(procerion_i18n::tr("Unknown network").into());
        }
        let id = self.add_network()?;
        self.reorder(id, target, before);
        Ok(id)
    }
    pub fn reorder(&mut self, source: u64, target: u64, before: bool) {
        if source == target || !self.networks.iter().any(|n| n.id == target) {
            return;
        }
        if let Some(index) = self.networks.iter().position(|n| n.id == source) {
            let network = self.networks.remove(index);
            let target = self.networks.iter().position(|n| n.id == target).unwrap();
            self.networks.insert(target + usize::from(!before), network);
        }
    }
    pub fn block_count(&self) -> usize {
        self.networks.iter().map(|n| n.graph.blocks.len()).sum()
    }
    pub fn duplicate_network(&mut self, source: u64) -> Result<u64, String> {
        let mut copy = self
            .networks
            .iter()
            .find(|n| n.id == source)
            .ok_or(procerion_i18n::tr("Unknown network"))?
            .clone();
        let mut candidate = self.clone();
        let id = candidate.add_network()?;
        copy.id = id;
        copy.uid.clear();
        copy.name = copy_name(&copy.name, self.networks.iter().map(|n| n.name.as_str()));
        for block in &mut copy.graph.blocks {
            if block.kind == crate::fbd::BlockKind::Output {
                block.binding.clear();
            }
        }
        candidate.networks.pop();
        let index = candidate
            .networks
            .iter()
            .position(|n| n.id == source)
            .unwrap()
            + 1;
        candidate.networks.insert(index, copy);
        candidate.validate()?;
        *self = candidate;
        Ok(id)
    }
    pub fn paste_block(&mut self, network: u64, source: &crate::fbd::Block) -> Result<u64, String> {
        self.place_block(network, source, false)
    }
    pub fn paste_cut_block(
        &mut self,
        network: u64,
        source: &crate::fbd::Block,
    ) -> Result<u64, String> {
        self.place_block(network, source, true)
    }
    fn place_block(
        &mut self,
        network: u64,
        source: &crate::fbd::Block,
        moving: bool,
    ) -> Result<u64, String> {
        let mut candidate = self.clone();
        let graph = &mut candidate
            .networks
            .iter_mut()
            .find(|n| n.id == network)
            .ok_or(procerion_i18n::tr("Select a network first"))?
            .graph;
        let id = (1..=513)
            .find(|id| graph.blocks.iter().all(|b| b.id != *id))
            .ok_or(procerion_i18n::tr("Block limit reached"))?;
        let mut block = source.clone();
        block.id = id;
        if !moving
            || graph
                .blocks
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(&block.name))
        {
            block.name = copy_name(&block.name, graph.blocks.iter().map(|b| b.name.as_str()));
        }
        let preferred = [
            (
                ((source.x + 204.) / 24.).ceil() * 24.,
                (source.y / 24.).round() * 24.,
            ),
            (
                (source.x / 24.).round() * 24.,
                ((source.y + source.height() + 24.) / 24.).ceil() * 24.,
            ),
        ];
        let (x, y) = preferred
            .into_iter()
            .chain((0..=125).flat_map(|row| {
                (0..=166).map(move |column| (column as f32 * 24., row as f32 * 24.))
            }))
            .find(|&(x, y)| {
                x + 180. <= 4000.
                    && y + block.height() <= 3000.
                    && graph.blocks.iter().all(|b| {
                        x + 192. <= b.x
                            || b.x + 192. <= x
                            || y + block.height() + 12. <= b.y
                            || b.y + b.height() + 12. <= y
                    })
            })
            .ok_or(procerion_i18n::tr("No free space for the copied block"))?;
        block.x = x;
        block.y = y;
        if !moving && block.kind == crate::fbd::BlockKind::Output {
            block.binding.clear();
        }
        graph.blocks.push(block);
        candidate.validate()?;
        *self = candidate;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pasted_blocks_have_free_space_and_no_room_preserves_document() {
        let mut document = Document::default();
        document.networks[0].graph = Graph::default();
        let source = document.networks[0].graph.blocks[1].clone();
        for _ in 0..5 {
            document.paste_block(1, &source).unwrap();
        }
        let graph = &document.networks[0].graph;
        for copy in &graph.blocks[3..] {
            assert!(graph
                .blocks
                .iter()
                .filter(|b| b.id != copy.id)
                .all(|b| copy.x + 180. <= b.x
                    || b.x + 180. <= copy.x
                    || copy.y + copy.height() <= b.y
                    || b.y + b.height() <= copy.y));
        }
        let mut filled = Document::default();
        for row in 0..21 {
            for column in 0..20 {
                let mut block = source.clone();
                block.id = (row * 20 + column + 1) as u64;
                block.x = column as f32 * 200.;
                block.y = row as f32 * 144.;
                filled.networks[0].graph.blocks.push(block);
            }
        }
        let before = filled.clone();
        assert!(filled.paste_block(1, &source).is_err());
        assert_eq!(filled, before);
    }
    #[test]
    fn repeated_copies_get_distinct_names_without_renaming_originals() {
        let mut document = Document::default();
        document.networks[0].name = "Control".into();
        document.networks[0].graph = Graph::default();
        let first = document.duplicate_network(1).unwrap();
        document
            .networks
            .iter_mut()
            .find(|n| n.id == first)
            .unwrap()
            .name = "CONTROL COPY".into();
        let second = document.duplicate_network(1).unwrap();
        assert_eq!(
            document
                .networks
                .iter()
                .find(|n| n.id == second)
                .unwrap()
                .name,
            "Control copy 2"
        );
        let source = document.networks[0].graph.blocks[0].clone();
        document.paste_block(1, &source).unwrap();
        document.paste_block(1, &source).unwrap();
        let graph = &document.networks[0].graph;
        assert_eq!(graph.blocks[0], source);
        assert_eq!(graph.blocks[3].name, "Enable copy");
        assert_eq!(graph.blocks[4].name, "Enable copy 2");
        document.validate().unwrap();
    }
    #[test]
    fn inserting_networks_preserves_neighbors_and_rejects_invalid_targets_and_limits() {
        let mut document = Document::demo();
        let original = document.clone();
        let before = document.insert_network(1, true).unwrap();
        let after = document.insert_network(1, false).unwrap();
        assert_eq!(
            document.networks.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![before, 1, after, 2]
        );
        assert_eq!(document.networks[1], original.networks[0]);
        assert_eq!(document.networks[3], original.networks[1]);
        assert!(document.networks[0].graph.blocks.is_empty());
        let snapshot = document.clone();
        assert!(document.insert_network(999, true).is_err());
        assert_eq!(document, snapshot);
        while document.networks.len() < 128 {
            document.add_network().unwrap();
        }
        let snapshot = document.clone();
        assert!(document.insert_network(1, false).is_err());
        assert_eq!(document, snapshot);
        document.validate().unwrap();
    }
    #[test]
    fn copies_keep_wires_and_parameters_but_separate_output_writers() {
        let mut document = Document::default();
        document.networks[0].graph = Graph::default();
        document.networks[0].graph.blocks[2].binding = "Lamp".into();
        document.networks[0].graph.blocks[1].delay_ms = 4321;
        let source = document.networks[0].clone();
        let id = document.duplicate_network(1).unwrap();
        let copy = document.networks.iter().find(|n| n.id == id).unwrap();
        assert_eq!(copy.graph.wires, source.graph.wires);
        assert_eq!(copy.graph.blocks[1].delay_ms, 4321);
        assert!(copy.graph.blocks[2].binding.is_empty());
        let block = source.graph.blocks[2].clone();
        let pasted = document.paste_block(1, &block).unwrap();
        let graph = &document.networks[0].graph;
        assert_ne!(pasted, block.id);
        assert_eq!(graph.wires, source.graph.wires);
        assert!(graph
            .blocks
            .iter()
            .find(|b| b.id == pasted)
            .unwrap()
            .binding
            .is_empty());
        document.validate().unwrap();
    }
    #[test]
    fn moving_networks_preserves_ids_names_positions_and_connections() {
        let mut document = Document::demo();
        let before = toml::to_string(&document.networks[0]).unwrap();
        document.reorder(1, 2, false);
        assert_eq!(
            document.networks.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![2, 1]
        );
        assert_eq!(toml::to_string(&document.networks[1]).unwrap(), before);
        document.reorder(1, 2, true);
        assert_eq!(document.networks[0].id, 1);
        document.reorder(1, 1, false);
        document.reorder(1, 999, false);
        document.validate().unwrap();
    }
    #[test]
    fn old_files_migrate_and_new_files_keep_network_order() {
        let legacy = include_str!("../../../examples/fbd/BoolDemo.fbd.toml");
        let migrated = Document::from_toml(legacy).unwrap();
        assert_eq!(migrated.networks[0].graph.wires.len(), 2);
        let mut document = Document::demo();
        document.reorder(2, 1, true);
        let loaded = Document::from_toml(&toml::to_string_pretty(&document).unwrap()).unwrap();
        assert_eq!(loaded.networks[0].id, 2);
        assert_eq!(
            loaded.networks[1].graph.wires,
            document.networks[1].graph.wires
        );
    }
    #[test]
    fn deleting_a_network_keeps_other_networks_and_requires_one_remaining() {
        let mut document = Document::demo();
        assert!(document.remove_network(1));
        assert_eq!(document.networks[0].id, 2);
        assert!(!document.remove_network(2));
        document.validate().unwrap();
    }
    #[test]
    fn cross_network_connections_and_duplicate_network_ids_are_rejected() {
        let mut document = Document::demo();
        document.networks[1].id = 1;
        assert!(document.validate().is_err());
        document = Document::demo();
        document.networks[1].graph.blocks[0].id = 50;
        assert!(document.validate().is_err());
    }
}
