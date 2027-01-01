//! Captured diagram comparison; never instantiates an editor or contacts a runtime.
#[path = "diagram_elements.rs"]
mod elements;
#[path = "diagram_match.rs"]
mod matching;
#[path = "diagram_outline.rs"]
mod outline;
#[path = "diagram_viewport.rs"]
mod viewport;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Deserialize, Serialize)]
struct Project {
    schema_version: u32,
    #[serde(default)]
    devices: Vec<Device>,
    #[serde(default)]
    objects: Vec<Object>,
}
#[derive(Deserialize, Serialize)]
struct Device {
    id: u64,
    name: String,
}
#[derive(Deserialize, Serialize)]
struct Object {
    owner: Option<u64>,
    name: String,
    language: crate::objects::Language,
    #[serde(default)]
    fbd: Option<crate::networks::Document>,
    #[serde(default)]
    ladder: Option<crate::ladder::Document>,
    #[serde(default)]
    sfc: Option<crate::sfc::Chart>,
}
// A few networks are compared at a time; a rung by value is simpler than a box.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
enum Diagram {
    Fbd(usize, crate::networks::Network),
    Ld(crate::ladder::Rung),
    /// A whole SFC chart, one per object (Studio 0.999.280).
    Sfc(crate::sfc::Chart),
}
/// The diagram tabs of the comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Lang {
    Fbd,
    Ld,
    Sfc,
}
impl Diagram {
    fn lang(&self) -> Lang {
        match self {
            Self::Fbd(..) => Lang::Fbd,
            Self::Ld(_) => Lang::Ld,
            Self::Sfc(_) => Lang::Sfc,
        }
    }
}
impl Change {
    fn lang(&self) -> Option<Lang> {
        self.after.as_ref().or(self.before.as_ref()).map(Diagram::lang)
    }
}
#[derive(Debug)]
pub(super) struct Change {
    label: String,
    location: Location,
    before: Option<Diagram>,
    after: Option<Diagram>,
    details: Vec<Detail>,
    search: String,
}
#[derive(Clone, Debug)]
struct Location {
    owner: Option<u64>,
    scope: String,
    pou: String,
    network: String,
    order: usize,
    network_id: u64,
    /// The ids of the macro steps leading to an SFC chart level (empty for the chart and FBD/LD).
    macro_path: Vec<u32>,
}
struct Snapshot {
    location: Location,
    diagram: Diagram,
}
impl Snapshot {
    fn label(&self) -> String {
        format!(
            "{} / {} / {}",
            self.location.scope, self.location.pou, self.location.network
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Logic,
    Layout,
    Metadata,
    Order,
    Structure,
}
impl Category {
    /// The label in the UI language; the copied summary and the report keep `label`.
    fn shown(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::Logic => "Logikk / parametere",
            Self::Layout => "Plassering",
            Self::Metadata => "Beskrivelse",
            Self::Order => "Rekkefølge (gjennomgang)",
            Self::Structure => "Struktur",
        })
    }
    fn label(self) -> &'static str {
        match self {
            Self::Logic => "Logic / parameters",
            Self::Layout => "Layout",
            Self::Metadata => "Description",
            Self::Order => "Order (review)",
            Self::Structure => "Structure",
        }
    }
}
#[derive(Debug)]
struct Detail {
    path: String,
    before: Option<String>,
    after: Option<String>,
    category: Category,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Logic,
    LayoutOnly,
    MetadataOnly,
    OrderStructure,
}
impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All changes",
            Self::Logic => "Logic / parameters",
            Self::LayoutOnly => "Layout only",
            Self::MetadataOnly => "Descriptions only",
            Self::OrderStructure => "Order / structure",
        }
    }
    fn shown(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::All => "Alle endringer",
            Self::Logic => "Logikk / parametere",
            Self::LayoutOnly => "Bare plassering",
            Self::MetadataOnly => "Bare beskrivelser",
            Self::OrderStructure => "Rekkefølge / struktur",
        })
    }
}
/// The title of a network or chart level in the UI language; the stored title stays English.
pub(super) fn shown_network(title: &str) -> String {
    if title == "Chart" {
        return crate::i18n::tr("Chart").to_owned();
    }
    if let Some(path) = title.strip_prefix("Macro step ") {
        return crate::i18n::format("Makrotrinn {}", &[path]);
    }
    if let Some((number, name)) = title.strip_prefix("Network ").and_then(|rest| rest.split_once(": ")) {
        return crate::i18n::format("Nettverk {}: {}", &[number, name]);
    }
    title.to_owned()
}
/// «Project / Main / Network 1: Start» in the UI language.
fn shown_location(location: &Location) -> String {
    let scope = if location.scope == "Project" { crate::i18n::tr("Prosjekt") } else { location.scope.as_str() };
    format!("{} / {} / {}", scope, location.pou, shown_network(&location.network))
}
/// «1 field», «3 fields» in the UI language.
pub(super) fn fields_text(count: usize) -> String {
    if count == 1 {
        crate::i18n::tr("1 felt").to_owned()
    } else {
        crate::i18n::format("{} felt", &[&count.to_string()])
    }
}
impl Change {
    /// The summary in the UI language.
    pub(super) fn shown_summary(&self) -> String {
        if self.before.is_none() {
            return crate::i18n::tr("Lagt til nettverk").into();
        }
        if self.after.is_none() {
            return crate::i18n::tr("Fjernet nettverk").into();
        }
        [Category::Logic, Category::Layout, Category::Metadata, Category::Order, Category::Structure]
            .into_iter()
            .filter(|k| self.details.iter().any(|d| d.category == *k))
            .map(Category::shown)
            .collect::<Vec<_>>()
            .join(" + ")
    }
    fn summary(&self) -> String {
        if self.before.is_none() {
            return "Added network".into();
        }
        if self.after.is_none() {
            return "Removed network".into();
        }
        let categories = [
            Category::Logic,
            Category::Layout,
            Category::Metadata,
            Category::Order,
            Category::Structure,
        ];
        categories
            .into_iter()
            .filter(|k| self.details.iter().any(|d| d.category == *k))
            .map(Category::label)
            .collect::<Vec<_>>()
            .join(" + ")
    }
    fn accepts(&self, filter: Filter, query: &str) -> bool {
        let category_match = match filter {
            Filter::All => true,
            Filter::Logic => self.details.iter().any(|d| {
                matches!(
                    d.category,
                    Category::Logic | Category::Structure | Category::Order
                )
            }),
            Filter::LayoutOnly => {
                !self.details.is_empty()
                    && self.details.iter().all(|d| d.category == Category::Layout)
            }
            Filter::MetadataOnly => {
                !self.details.is_empty()
                    && self
                        .details
                        .iter()
                        .all(|d| d.category == Category::Metadata)
            }
            Filter::OrderStructure => self
                .details
                .iter()
                .any(|d| matches!(d.category, Category::Order | Category::Structure)),
        };
        category_match
            && query
                .split_whitespace()
                .all(|word| self.search.contains(&word.to_lowercase()))
    }
}
fn classify(path: &str, before: &Option<String>, after: &Option<String>) -> Category {
    if path == "network_order" || path == "block_order" || path == "wire_order" || path == "step_order" || path.ends_with(".priority") {
        Category::Order
    } else if path == "name" || path == "comment" || path.ends_with(".comment") {
        Category::Metadata
    } else if path.starts_with("steps[#") && path.contains(".offset[") {
        // Where a step was dragged to in the SFC diagram.
        Category::Layout
    } else if before.is_none() || after.is_none() {
        Category::Structure
    } else if path.starts_with("blocks[#") && (path.ends_with(".x") || path.ends_with(".y")) {
        Category::Layout
    } else {
        Category::Logic
    }
}
/// The keys of LD branches and contacts in a comparison (Studio 0.999.283). The older version
/// keeps its places as keys (`branches[2].contacts[3]`); in the newer version a branch or contact
/// paired with one of the older version by content and name (see `diagram_match`) takes its key,
/// and a new one gets a number above those of the older version. So a contact inserted first in a
/// branch is the only change, and the contacts after it keep their keys.
#[derive(Default)]
struct LdKeys {
    branches: [Vec<usize>; 2],
    contacts: [Vec<Vec<usize>>; 2],
}
/// Branches are paired by the contact variables they share, the most first (an equal branch
/// shares all of them), and then the rest in order; returns (older, newer) places.
fn pair_branches(old: &[crate::ladder::Branch], new: &[crate::ladder::Branch]) -> Vec<(usize, usize)> {
    let shared = |a: &crate::ladder::Branch, b: &crate::ladder::Branch| {
        let mut left: Vec<&str> = a.contacts.iter().map(|c| c.variable.as_str()).collect();
        let mut count = 0;
        for c in &b.contacts {
            if let Some(i) = left.iter().position(|v| *v == c.variable) {
                left.swap_remove(i);
                count += 1;
            }
        }
        (a == b, count)
    };
    let mut candidates = Vec::new();
    for (i, a) in old.iter().enumerate() {
        for (j, b) in new.iter().enumerate() {
            let (equal, count) = shared(a, b);
            if equal || count > 0 {
                candidates.push((std::cmp::Reverse((equal, count)), i.abs_diff(j), i, j));
            }
        }
    }
    candidates.sort();
    let (mut used_old, mut used_new) = (vec![false; old.len()], vec![false; new.len()]);
    let mut pairs = Vec::new();
    for (_, _, i, j) in candidates {
        if !used_old[i] && !used_new[j] {
            used_old[i] = true;
            used_new[j] = true;
            pairs.push((i, j));
        }
    }
    let rest_old: Vec<_> = (0..old.len()).filter(|i| !used_old[*i]).collect();
    let rest_new: Vec<_> = (0..new.len()).filter(|j| !used_new[*j]).collect();
    pairs.extend(rest_old.into_iter().zip(rest_new));
    pairs
}
fn ld_keys(before: Option<&Diagram>, after: Option<&Diagram>) -> LdKeys {
    fn rung(d: Option<&Diagram>) -> Option<&crate::ladder::Rung> {
        match d {
            Some(Diagram::Ld(r)) => Some(r),
            _ => None,
        }
    }
    let (older, newer) = (rung(before), rung(after));
    let mut keys = LdKeys::default();
    let own = |r: &crate::ladder::Rung| -> (Vec<usize>, Vec<Vec<usize>>) {
        (
            (1..=r.branches.len()).collect(),
            r.branches.iter().map(|b| (1..=b.contacts.len()).collect()).collect(),
        )
    };
    if let Some(r) = older {
        (keys.branches[0], keys.contacts[0]) = own(r);
    }
    if let Some(r) = newer {
        (keys.branches[1], keys.contacts[1]) = own(r);
        let old: &[crate::ladder::Branch] = older.map_or(&[], |o| &o.branches);
        let pairs = pair_branches(old, &r.branches);
        let mut fresh = old.len();
        for (index, branch) in r.branches.iter().enumerate() {
            let Some(&(before, _)) = pairs.iter().find(|p| p.1 == index) else {
                fresh += 1;
                keys.branches[1][index] = fresh;
                continue;
            };
            keys.branches[1][index] = before + 1;
            let previous = &old[before].contacts;
            let contacts = matching::pair(previous, &branch.contacts, |c| c.variable.as_str());
            let mut next = previous.len();
            for place in 0..branch.contacts.len() {
                keys.contacts[1][index][place] = match contacts.iter().find(|p| p.after == place) {
                    Some(p) => p.before + 1,
                    None => {
                        next += 1;
                        next
                    }
                };
            }
        }
    }
    keys
}
/// `branches[N]` and the optional `.contacts[M]` at the start of a path, and the rest.
fn ld_parts(path: &str) -> Option<(usize, Option<usize>, &str)> {
    let (number, rest) = path.strip_prefix("branches[")?.split_once(']')?;
    let branch = number.parse::<usize>().ok()?;
    if let Some((contact, rest)) = rest.strip_prefix(".contacts[").and_then(|r| r.split_once(']')) {
        if let Ok(contact) = contact.parse::<usize>() {
            return Some((branch, Some(contact), rest));
        }
    }
    Some((branch, None, rest))
}
impl LdKeys {
    /// The key of the branch (and contact) at this place (from 0) in version `side` (0 older, 1 newer).
    fn key(&self, side: usize, branch: usize, contact: Option<usize>) -> String {
        let b = self.branches[side].get(branch).copied().unwrap_or(branch + 1);
        match contact {
            None => format!("branches[{b}]"),
            Some(c) => format!(
                "branches[{b}].contacts[{}]",
                self.contacts[side].get(branch).and_then(|v| v.get(c)).copied().unwrap_or(c + 1)
            ),
        }
    }
    /// A path of version `side` (places from 1) written with keys.
    fn path(&self, side: usize, path: &str) -> String {
        match ld_parts(path) {
            Some((b, c, rest)) if b > 0 && c != Some(0) => {
                format!("{}{rest}", self.key(side, b - 1, c.map(|c| c - 1)))
            }
            _ => path.to_owned(),
        }
    }
    /// The place (from 0) in version `side` of a branch or contact key, when that version has it.
    fn place(&self, side: usize, key: &str) -> Option<(usize, Option<usize>)> {
        let (b, c, _) = ld_parts(key)?;
        let branch = self.branches[side].iter().position(|k| *k == b)?;
        match c {
            None => Some((branch, None)),
            Some(c) => Some((branch, Some(self.contacts[side].get(branch)?.iter().position(|k| *k == c)?))),
        }
    }
    /// A key written as the places of version `side` (`branches[2].contacts[1]`), or the key itself
    /// when it is not about a branch; None when this version does not have the branch or contact.
    fn placed(&self, side: usize, key: &str) -> Option<String> {
        if ld_parts(key).is_none() {
            return Some(key.to_owned());
        }
        let (b, c) = self.place(side, key)?;
        Some(match c {
            None => format!("branches[{}]", b + 1),
            Some(c) => format!("branches[{}].contacts[{}]", b + 1, c + 1),
        })
    }
}
/// A property path as the user sees it: an LD branch or contact at its place in the newer
/// version, or in the older one when it was removed.
fn shown_path(change: &Change, path: &str) -> String {
    let Some((_, _, rest)) = ld_parts(path) else {
        return path.to_owned();
    };
    let key = &path[..path.len() - rest.len()];
    let keys = ld_keys(change.before.as_ref(), change.after.as_ref());
    let placed = keys.placed(1, key).filter(|_| change.after.is_some()).or_else(|| keys.placed(0, key));
    placed.map_or_else(|| path.to_owned(), |placed| format!("{placed}{rest}"))
}
/// The properties of a version with LD branches and contacts written as keys.
fn keyed_properties(d: &Diagram, side: usize, keys: &LdKeys) -> BTreeMap<String, String> {
    let properties = properties(d);
    if !matches!(d, Diagram::Ld(_)) {
        return properties;
    }
    properties.into_iter().map(|(path, value)| (keys.path(side, &path), value)).collect()
}
fn detail_changes(before: Option<&Diagram>, after: Option<&Diagram>) -> Vec<Detail> {
    let added_or_removed = before.is_none() || after.is_none();
    let keys = ld_keys(before, after);
    let b = before.map(|d| keyed_properties(d, 0, &keys)).unwrap_or_default();
    let a = after.map(|d| keyed_properties(d, 1, &keys)).unwrap_or_default();
    let keys: BTreeSet<_> = b.keys().chain(a.keys()).collect();
    keys.into_iter()
        .filter_map(|k| {
            let before = b.get(k).cloned();
            let after = a.get(k).cloned();
            if before == after {
                None
            } else {
                Some(Detail {
                    path: k.clone(),
                    category: if added_or_removed {
                        Category::Structure
                    } else {
                        classify(k, &before, &after)
                    },
                    before,
                    after,
                })
            }
        })
        .collect()
}
type Key = (Option<u64>, String, Lang, u64);
fn extract(text: Option<&str>) -> Result<BTreeMap<Key, Snapshot>, String> {
    let Some(text) = text else {
        return Ok(BTreeMap::new());
    };
    if text.len() as u64 > plc_studio::visu_project::MAX_PROJECT_BYTES {
        return Err("Diagram snapshots exceed 64 MiB.".into());
    }
    let p: Project = toml::from_str(text).map_err(|e| format!("Cannot read diagrams: {e}"))?;
    if !(1..=plc_studio::visu_project::PROJECT_SCHEMA).contains(&p.schema_version) || p.objects.len() > 2048 || p.devices.len() > 2048 {
        return Err("Unsupported project schema or object count.".into());
    }
    let mut devices = BTreeMap::new();
    for device in p.devices {
        if device.id == 0
            || device.name.trim().is_empty()
            || device.name.chars().count() > 512
            || devices.insert(device.id, device.name).is_some()
        {
            return Err("Duplicate or invalid controller identity in diagram comparison.".into());
        }
    }
    let mut result = BTreeMap::new();
    for o in p.objects {
        if o.name.chars().count() > 512 {
            return Err("Diagram object names exceed 512 characters.".into());
        }
        let scope = match o.owner {
            None => "Project".to_owned(),
            Some(id) => format!(
                "{} (#{id})",
                devices
                    .get(&id)
                    .ok_or("Diagram refers to a missing controller.")?
            ),
        };
        // The place of an SFC chart level among the levels of its object (top first).
        let sfc_level = std::cell::Cell::new(0usize);
        let sfc_path = std::cell::RefCell::new(Vec::new());
        let mut insert = |fbd, id, title: String, d: Diagram| -> Result<(), String> {
            if result.len() >= 4096 {
                return Err("Diagram comparison supports at most 4096 networks.".into());
            }
            if result
                .insert(
                    (o.owner, o.name.to_lowercase(), fbd, id),
                    Snapshot {
                        location: Location {
                            owner: o.owner,
                            network_id: id,
                            scope: scope.clone(),
                            pou: o.name.clone(),
                            network: title,
                            order: match &d {
                                Diagram::Fbd(i, _) => *i,
                                Diagram::Ld(_) => id as usize,
                                Diagram::Sfc(_) => sfc_level.get(),
                            },
                            macro_path: if matches!(d, Diagram::Sfc(_)) { sfc_path.borrow().clone() } else { Vec::new() },
                        },
                        diagram: d,
                    },
                )
                .is_some()
            {
                return Err("Ambiguous diagram identity.".into());
            }
            Ok(())
        };
        match o.language {
            crate::objects::Language::Fbd => {
                let doc = o.fbd.ok_or("Missing FBD document")?;
                doc.validate()?;
                if doc
                    .networks
                    .iter()
                    .flat_map(|n| &n.graph.blocks)
                    .any(|b| b.x.abs() > 100000. || b.y.abs() > 100000.)
                {
                    return Err("Diagram coordinates exceed the preview limit. Use Raw file for this snapshot.".into());
                }
                for (i, mut n) in doc.networks.into_iter().enumerate() {
                    n.uid.clear();
                    if n.name.chars().count() > 512 {
                        return Err("Diagram network names exceed 512 characters.".into());
                    }
                    insert(
                        Lang::Fbd,
                        n.id,
                        format!("Network {}: {}", i + 1, n.name),
                        Diagram::Fbd(i, n),
                    )?;
                }
            }
            crate::objects::Language::Ld => {
                let doc = o.ladder.ok_or("Missing LD document")?;
                doc.validate()?;
                for (i, mut r) in doc.rungs.into_iter().enumerate() {
                    r.uid.clear();
                    if r.name.chars().count() > 512 {
                        return Err("Diagram network names exceed 512 characters.".into());
                    }
                    insert(
                        Lang::Ld,
                        i as u64,
                        format!("Network {}: {}", i + 1, r.name),
                        Diagram::Ld(r),
                    )?;
                }
            }
            crate::objects::Language::Sfc => {
                let mut chart = o.sfc.ok_or("Missing SFC chart")?;
                chart.uid.clear();
                // The chart and each macro step's own chart are compared and drawn on their own
                // (Studio 0.999.281), so a change inside a macro step shows where it is.
                for (index, (id, title, level, path)) in sfc_levels(&chart).into_iter().enumerate() {
                    sfc_level.set(index);
                    *sfc_path.borrow_mut() = path;
                    insert(Lang::Sfc, id, title, Diagram::Sfc(level))?;
                }
            }
            _ => {}
        }
    }
    Ok(result)
}
pub(super) fn compare(before: Option<&str>, after: Option<&str>) -> Result<Vec<Change>, String> {
    let b = extract(before)?;
    let (a, mut moved) = pair_ladder_networks(&b, extract(after)?);
    moved.extend(moved_fbd_networks(&b, &a));
    let scopes: BTreeMap<_, _> = b
        .values()
        .chain(a.values())
        .map(|s| (s.location.owner, s.location.scope.clone()))
        .collect();
    let keys: BTreeSet<_> = b.keys().chain(a.keys()).cloned().collect();
    let mut changes: Vec<_> = keys
        .into_iter()
        .filter_map(|key| {
            let old = b.get(&key);
            let new = a.get(&key);
            let was_moved = moved.contains(&key);
            if same_diagram(old.map(|s| &s.diagram), new.map(|s| &s.diagram)) && !was_moved {
                return None;
            }
            let mut location = new.or(old).unwrap().location.clone();
            location.scope = scopes
                .get(&location.owner)
                .cloned()
                .unwrap_or(location.scope);
            let label = format!(
                "{} / {} / {}",
                location.scope, location.pou, location.network
            );
            let before = old.map(|s| s.diagram.clone());
            let after = new.map(|s| s.diagram.clone());
            let mut details = detail_changes(before.as_ref(), after.as_ref());
            if let (true, Some(old), Some(new)) = (was_moved, old, new) {
                details.insert(0, Detail {
                    path: "network_order".into(),
                    before: Some((old.location.order + 1).to_string()),
                    after: Some((new.location.order + 1).to_string()),
                    category: Category::Order,
                });
            }
            let mut search = label.to_lowercase();
            for snapshot in [old, new].into_iter().flatten() {
                search.push(' ');
                search.push_str(&snapshot.label().to_lowercase());
            }
            for version in [&before, &after].into_iter().flatten() {
                for (path, value) in properties(version) {
                    search.push(' ');
                    search.push_str(&path.to_lowercase());
                    search.push(' ');
                    search.push_str(&value.to_lowercase());
                }
            }
            Some(Change {
                label,
                location,
                before,
                after,
                details,
                search,
            })
        })
        .collect();
    changes.sort_by(|a, b| {
        a.location
            .owner
            .cmp(&b.location.owner)
            .then_with(|| {
                a.location
                    .pou
                    .to_lowercase()
                    .cmp(&b.location.pou.to_lowercase())
            })
            .then(a.location.order.cmp(&b.location.order))
    });
    Ok(changes)
}

/// Gives each LD network of the newer version the key of the network it is in the older one
/// (see `diagram_match`), or a key of its own when it is new; and which keys moved.
fn pair_ladder_networks(before: &BTreeMap<Key, Snapshot>, after: BTreeMap<Key, Snapshot>) -> (BTreeMap<Key, Snapshot>, BTreeSet<Key>) {
    type Group = (Option<u64>, String);
    let mut old: BTreeMap<Group, Vec<(&Key, &Snapshot)>> = BTreeMap::new();
    for (key, snapshot) in before.iter().filter(|(k, _)| k.2 == Lang::Ld) {
        old.entry((key.0, key.1.clone())).or_default().push((key, snapshot));
    }
    let mut result = BTreeMap::new();
    let mut new: BTreeMap<Group, Vec<(Key, Snapshot)>> = BTreeMap::new();
    for (key, snapshot) in after {
        if key.2 == Lang::Ld {
            new.entry((key.0, key.1.clone())).or_default().push((key, snapshot));
        } else {
            result.insert(key, snapshot);
        }
    }
    let mut moved = BTreeSet::new();
    for (group, mut networks) in new {
        networks.sort_by_key(|(key, _)| key.3);
        let older = old.remove(&group).unwrap_or_default();
        let rung = |s: &Snapshot| match &s.diagram {
            Diagram::Ld(r) => Some(r.clone()),
            _ => None,
        };
        let older_rungs: Vec<_> = older.iter().map(|(_, s)| rung(s)).collect();
        let newer_rungs: Vec<_> = networks.iter().map(|(_, s)| rung(s)).collect();
        let pairs = matching::pair(&older_rungs, &newer_rungs, |r| r.as_ref().map_or("", |r| r.name.as_str()));
        for (index, (key, snapshot)) in networks.into_iter().enumerate() {
            let key = match pairs.iter().find(|p| p.after == index) {
                Some(p) => {
                    let paired = older[p.before].0.clone();
                    if p.moved {
                        moved.insert(paired.clone());
                    }
                    paired
                }
                // Above every index of the older version: a network of its own.
                None => (key.0, key.1, Lang::Ld, 1_000_000 + key.3),
            };
            result.insert(key, snapshot);
        }
    }
    (result, moved)
}
/// FBD networks keep their id, so a network is moved only when it changed place among the
/// networks both versions have, not when one was inserted or removed above it (Studio 0.999.282).
fn moved_fbd_networks(before: &BTreeMap<Key, Snapshot>, after: &BTreeMap<Key, Snapshot>) -> BTreeSet<Key> {
    let order = |map: &BTreeMap<Key, Snapshot>| {
        type Group = (Option<u64>, String);
        let mut groups: BTreeMap<Group, Vec<(usize, u64)>> = BTreeMap::new();
        for (key, snapshot) in map.iter().filter(|(k, _)| k.2 == Lang::Fbd) {
            groups.entry((key.0, key.1.clone())).or_default().push((snapshot.location.order, key.3));
        }
        groups
            .into_iter()
            .map(|(group, mut networks)| {
                networks.sort();
                (group, networks.into_iter().map(|(_, id)| id).collect::<Vec<_>>())
            })
            .collect::<BTreeMap<_, _>>()
    };
    let (old, new) = (order(before), order(after));
    let mut moved = BTreeSet::new();
    for (group, older) in old {
        let Some(newer) = new.get(&group) else { continue };
        let kept: Vec<u64> = older.iter().copied().filter(|id| newer.contains(id)).collect();
        let kept_new: Vec<u64> = newer.iter().copied().filter(|id| kept.contains(id)).collect();
        for pair in matching::pair(&kept, &kept_new, |_| "") {
            if pair.moved {
                moved.insert((group.0, group.1.clone(), Lang::Fbd, kept[pair.before]));
            }
        }
    }
    moved
}
/// Two versions of a network are the same when their content is; the place of an FBD network is
/// compared on its own by [moved_fbd_networks].
fn same_diagram(a: Option<&Diagram>, b: Option<&Diagram>) -> bool {
    match (a, b) {
        (Some(Diagram::Fbd(_, x)), Some(Diagram::Fbd(_, y))) => x == y,
        _ => a == b,
    }
}
fn text(d: &Diagram) -> String {
    match d {
        Diagram::Fbd(_, n) => toml::to_string_pretty(n),
        Diagram::Ld(r) => toml::to_string_pretty(r),
        Diagram::Sfc(c) => toml::to_string_pretty(c),
    }
    .unwrap_or_default()
}
fn color(changed: bool, after: bool) -> Color32 {
    if !changed {
        crate::theme::wire()
    } else if after {
        crate::theme::success()
    } else {
        crate::theme::error()
    }
}
fn label(p: &egui::Painter, pos: Pos2, s: &str, c: Color32) {
    p.text(
        pos,
        egui::Align2::CENTER_CENTER,
        s.chars().take(32).collect::<String>(),
        egui::FontId::monospace(12.),
        c,
    );
}
fn pick_element(ui: &egui::Ui, rect: Rect, key: &str) -> egui::Response {
    let enabled = ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<BTreeSet<String>>(ui.scope_id().with("pick-allowed"))
            .contains(key)
    });
    #[cfg(test)]
    if enabled {
        let rect = ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default()
            * rect;
        ui.ctx().data_mut(|d| {
            let id = egui::Id::unique(("diagram-pick-test", key));
            let mut targets = d.get_temp::<Vec<Rect>>(id).unwrap_or_default();
            targets.push(rect);
            d.insert_temp(id, targets);
        });
    }
    let response = ui.interact(
        rect,
        ui.scope_id().with(("pick-element", key)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled {
        if response.clicked() {
            ui.ctx()
                .data_mut(|d| d.insert_temp(ui.scope_id().with("picked-element"), key.to_owned()));
            ui.ctx().request_repaint();
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}
fn near_segment(a: Pos2, b: Pos2, pointer: Pos2, radius: f32) -> bool {
    let delta = b - a;
    let length = delta.length_sq();
    if !length.is_finite() || !pointer.x.is_finite() || !pointer.y.is_finite() {
        return false;
    }
    let t = if length > 0. {
        ((pointer - a).dot(delta) / length).clamp(0., 1.)
    } else {
        0.
    };
    pointer.distance_sq(a + delta * t) <= radius * radius
}
/// A wire is picked anywhere along its course (a list of points, as the editor routes it).
fn pick_wire(ui: &egui::Ui, points: &[Pos2], key: &str) {
    let transform = ui
        .ctx()
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    let enabled = ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<BTreeSet<String>>(ui.scope_id().with("pick-allowed"))
            .contains(key)
    });
    if !enabled {
        return;
    }
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        let id = egui::Id::unique(("diagram-pick-test", key));
        let mut targets = d.get_temp::<Vec<Rect>>(id).unwrap_or_default();
        let (a, b) = longest_segment(points);
        targets.push(Rect::from_center_size(
            transform * a.lerp(b, 0.5),
            Vec2::splat(2.),
        ));
        d.insert_temp(id, targets);
    });
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let near = pointer.and_then(|p| {
        points
            .windows(2)
            .find(|pair| near_segment(transform * pair[0], transform * pair[1], p, 6.))
    });
    if let Some(pair) = near {
        let tolerance = 6. / transform.scaling.abs().max(0.01);
        pick_element(ui, Rect::from_two_pos(pair[0], pair[1]).expand(tolerance), key)
            .on_hover_text(crate::i18n::tr("Click to inspect this connection's changes."));
    }
}
#[cfg(test)]
fn longest_segment(points: &[Pos2]) -> (Pos2, Pos2) {
    points
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .max_by(|a, b| a.0.distance_sq(a.1).total_cmp(&b.0.distance_sq(b.1)))
        .unwrap_or((Pos2::ZERO, Pos2::ZERO))
}
fn selection_frame(p: &egui::Painter, rect: Rect) {
    p.rect_stroke(
        rect,
        4.,
        Stroke::new(2.5_f32, crate::theme::accent()),
        egui::StrokeKind::Outside,
    );
}
/// A block where the FBD editor draws it (Studio 0.999.282): same place, width and height.
pub(super) fn fbd_rect(b: &crate::fbd::Block) -> Rect {
    Rect::from_min_size(egui::pos2(b.x, b.y), Vec2::new(180., b.height()))
}
/// The course of a wire as the FBD editor draws it, from the source pin to the input pin.
pub(super) fn fbd_wire(n: &crate::networks::Network, w: &crate::fbd::Wire) -> Option<Vec<Pos2>> {
    let source = n.graph.blocks.iter().find(|b| b.id == w.from)?;
    let target = n.graph.blocks.iter().find(|b| b.id == w.to)?;
    let from = crate::fbd_ui::output_port(fbd_rect(source), source, w.from_pin);
    let to = crate::fbd_ui::port(fbd_rect(target), true, w.pin);
    Some(if w.feedback {
        let route_y = from.y.min(to.y) - 68.;
        vec![
            from,
            from + Vec2::new(18., 0.),
            egui::pos2(from.x + 18., route_y),
            egui::pos2(to.x - 18., route_y),
            to - Vec2::new(18., 0.),
            to,
        ]
    } else {
        let mid = (from.x + to.x) / 2.;
        vec![from, egui::pos2(mid, from.y), egui::pos2(mid, to.y), to]
    })
}
fn fbd(
    ui: &mut egui::Ui,
    n: &crate::networks::Network,
    other: Option<&Diagram>,
    after: bool,
    size: Vec2,
    selected: &str,
) {
    let o = match other {
        Some(Diagram::Fbd(_, n)) => Some(n),
        _ => None,
    };
    let (canvas, _) = ui.allocate_exact_size(size, Sense::hover());
    let origin = canvas.min.to_vec2();
    let p = ui.painter_at(canvas);
    // The editor's dot grid, so the blocks sit on the same raster as when they were placed.
    let clipped = canvas.intersect(ui.clip_rect());
    if clipped.is_positive() {
        let cell = |v: f32, from: f32| ((v - from) / 24.) as i32;
        let (left, right) = (cell(clipped.left(), canvas.left()), cell(clipped.right(), canvas.left()) + 1);
        let (top, bottom) = (cell(clipped.top(), canvas.top()), cell(clipped.bottom(), canvas.top()) + 1);
        if (right - left) as i64 * (bottom - top) as i64 <= 40_000 {
            for x in left..=right {
                for y in top..=bottom {
                    p.circle_filled(
                        canvas.min + Vec2::new(x as f32 * 24., y as f32 * 24.),
                        0.8,
                        crate::theme::border().gamma_multiply(0.5),
                    );
                }
            }
        }
    }
    let unchanged = crate::theme::wire();
    for w in &n.graph.wires {
        let Some(points) = fbd_wire(n, w) else { continue };
        let points: Vec<Pos2> = points.into_iter().map(|q| q + origin).collect();
        let changed = !o.is_some_and(|n| n.graph.wires.contains(w));
        let c = if changed { color(true, after) } else { unchanged };
        let key = format!("wires[{}:{} -> {}:{}]", w.from, w.from_pin, w.to, w.pin);
        pick_wire(ui, &points, &key);
        if selected == key {
            p.add(egui::Shape::line(points.clone(), Stroke::new(5_f32, crate::theme::accent())));
        }
        p.add(egui::Shape::line(
            points.clone(),
            Stroke::new(if changed { 3_f32 } else { 2_f32 }, c),
        ));
        let to = *points.last().unwrap();
        if w.inverted {
            let bubble = to - Vec2::new(10., 0.);
            p.circle_filled(bubble, 4., crate::theme::editor());
            p.circle_stroke(bubble, 4., Stroke::new(1.5_f32, c));
        }
        if w.feedback {
            p.text(
                egui::pos2((points[2].x + points[3].x) / 2., points[2].y - 2.),
                egui::Align2::CENTER_BOTTOM,
                "1 scan",
                egui::FontId::monospace(10.),
                c,
            );
        }
    }
    for b in &n.graph.blocks {
        let r = fbd_rect(b).translate(origin);
        let changed = !o.is_some_and(|n| n.graph.blocks.iter().any(|v| v == b));
        let c = if changed { color(true, after) } else { crate::theme::border() };
        let header = Rect::from_min_size(r.min, Vec2::new(r.width(), 26.));
        p.rect_filled(r, 4., crate::theme::panel());
        p.rect_filled(header, 4., crate::theme::toolbar());
        p.rect_stroke(
            r,
            4.,
            Stroke::new(if changed { 2.5_f32 } else { 1_f32 }, c),
            egui::StrokeKind::Inside,
        );
        p.with_clip_rect(header.shrink(2.)).text(
            header.center(),
            egui::Align2::CENTER_CENTER,
            format!("{} · {}", b.id, b.label()),
            egui::FontId::proportional(13.),
            crate::theme::text(),
        );
        if b.kind != crate::fbd::BlockKind::UserFb {
            crate::block_symbols::paint_inputs(
                &p,
                Rect::from_center_size(r.center() + Vec2::new(0., -8.), Vec2::new(58., 29.)),
                b.kind,
                b.inputs(),
                crate::theme::wire(),
            );
        }
        for pin in 0..b.pin_inputs() {
            let q = crate::fbd_ui::port(r, true, pin);
            p.circle_filled(q, 5., egui::Color32::from_rgb(125, 183, 190));
            p.text(
                q + Vec2::new(9., 0.),
                egui::Align2::LEFT_CENTER,
                b.input_name(pin),
                egui::FontId::monospace(10.),
                crate::theme::muted(),
            );
            if let Some(text) = b.input_value(pin) {
                p.line_segment([q - Vec2::new(14., 0.), q], Stroke::new(1.3_f32, crate::theme::info()));
                p.text(
                    q - Vec2::new(17., 0.),
                    egui::Align2::RIGHT_CENTER,
                    text,
                    egui::FontId::monospace(11.),
                    crate::theme::info(),
                );
            }
        }
        for pin in 0..b.pin_outputs() {
            let q = crate::fbd_ui::output_port(r, b, pin);
            p.circle_filled(q, 5., crate::theme::accent());
            p.text(
                q - Vec2::new(9., 0.),
                egui::Align2::RIGHT_CENTER,
                b.output_name_at(pin),
                egui::FontId::monospace(10.),
                crate::theme::muted(),
            );
        }
        p.with_clip_rect(r.shrink(5.)).text(
            egui::pos2(r.left() + 12., r.bottom() - 12.),
            egui::Align2::LEFT_CENTER,
            if b.kind == crate::fbd::BlockKind::Jump {
                format!("→ {}", b.target.trim())
            } else if b.binding.is_empty() {
                b.name.clone()
            } else {
                b.binding.clone()
            },
            egui::FontId::monospace(12.),
            crate::theme::muted(),
        );
        if selected == format!("blocks[#{}]", b.id) {
            selection_frame(&p, r.expand(4.));
        }
        pick_element(ui, r, &format!("blocks[#{}]", b.id)).on_hover_text(super::display_line(
            &toml::to_string_pretty(b).unwrap_or_default(),
        ));
    }
}
fn ld(
    ui: &mut egui::Ui,
    r: &crate::ladder::Rung,
    other: Option<&Diagram>,
    after: bool,
    scene: viewport::Scene,
    selected: &str,
) {
    let o = match other {
        Some(Diagram::Ld(r)) => Some(r),
        _ => None,
    };
    let operators = scene.operators;
    // Contacts are compared with the contact they are paired with, not the one at the same place.
    let this = Diagram::Ld(r.clone());
    let side = usize::from(after);
    let keys = if after { ld_keys(other, Some(&this)) } else { ld_keys(Some(&this), other) };
    let (rect, _) = ui.allocate_exact_size(scene.size, Sense::hover());
    let p = ui.painter_at(rect);
    let wire = crate::theme::wire();
    let left = rect.left() + 12.;
    let right = rect.right() - 12.;
    let merge = right - 80. - operators as f32 * 140.;
    let top = rect.top() + 60.;
    for x in [left, right] {
        p.line_segment(
            [
                Pos2::new(x, rect.top() + 10.),
                Pos2::new(x, rect.bottom() - 10.),
            ],
            Stroke::new(2_f32, wire),
        );
    }
    for (bi, b) in r.branches.iter().enumerate() {
        let y = top + bi as f32 * 95.;
        p.line_segment(
            [Pos2::new(left, y), Pos2::new(merge, y)],
            Stroke::new(1_f32, wire),
        );
        for (ci, c) in b.contacts.iter().enumerate() {
            let x = left + 30. + ci as f32 * (merge - left - 50.) / b.contacts.len().max(1) as f32;
            let pos = Pos2::new(x, y);
            let key = keys.key(side, bi, Some(ci));
            let paired = keys.place(1 - side, &key).and_then(|(b, c)| o?.branches.get(b)?.contacts.get(c?));
            let col = color(paired != Some(c), after);
            p.rect_filled(
                Rect::from_center_size(pos, Vec2::new(28., 40.)),
                0.,
                crate::theme::editor(),
            );
            if c.is_box() {
                p.rect_stroke(Rect::from_center_size(pos, Vec2::new(28., 30.)), 2., Stroke::new(2_f32, col), egui::StrokeKind::Inside);
            }
            for dx in [-7., 7.].into_iter().filter(|_| !c.is_box()) {
                p.line_segment(
                    [pos + Vec2::new(dx, -16.), pos + Vec2::new(dx, 16.)],
                    Stroke::new(2_f32, col),
                );
            }
            if c.normally_closed {
                p.line_segment(
                    [pos + Vec2::new(-12., 18.), pos + Vec2::new(12., -18.)],
                    Stroke::new(2_f32, col),
                );
            }
            if selected == key {
                selection_frame(
                    &p,
                    Rect::from_center_size(pos - Vec2::new(0., 8.), Vec2::new(70., 65.)),
                );
            }
            pick_element(
                ui,
                Rect::from_center_size(pos - Vec2::new(0., 8.), Vec2::new(70., 65.)),
                &key,
            )
            .on_hover_text(crate::i18n::tr("Click a changed contact to inspect its properties."));
            label(&p, pos - Vec2::new(0., 30.), &c.caption(), col);
            label(
                &p,
                pos,
                match c.edge {
                    crate::ladder::Edge::Level => "",
                    crate::ladder::Edge::Rising => "P",
                    crate::ladder::Edge::Falling => "N",
                    crate::ladder::Edge::FallingInitialPulse => "N*",
                },
                col,
            );
        }
        p.line_segment(
            [Pos2::new(merge, top), Pos2::new(merge, y)],
            Stroke::new(1_f32, wire),
        );
    }
    p.line_segment(
        [Pos2::new(merge, top), Pos2::new(right, top)],
        Stroke::new(1_f32, wire),
    );
    let mut blocks: Vec<(String, String, bool)> = Vec::new();
    if let Some(v) = &r.comparison {
        blocks.push((
            "Compare".into(),
            format!("{:?}", v),
            o.is_none_or(|o| o.comparison != r.comparison),
        ));
    }
    if let Some(v) = &r.counter {
        blocks.push((
            format!("{:?}", v.kind).to_uppercase(),
            format!("PV {} / {}", v.preset, v.value),
            o.is_none_or(|o| o.counter != r.counter),
        ));
    }
    if let Some(v) = &r.timer {
        blocks.push((
            format!("{:?}", v.kind).to_uppercase(),
            format!("PT {} ms / {}", v.preset_ms, v.elapsed),
            o.is_none_or(|o| o.timer != r.timer),
        ));
    }
    let boxes_changed = o.is_none_or(|o| o.block != r.block || o.more_blocks != r.more_blocks);
    for block in r.boxes() {
        let instance = if block.instance.trim().is_empty() { "own instance".to_owned() } else { block.instance.trim().to_owned() };
        blocks.push((block.type_name.trim().to_owned(), instance, boxes_changed));
    }
    for (i, (title, detail, changed)) in blocks.iter().enumerate() {
        let center = Pos2::new(merge + 70. + i as f32 * 140., top);
        let rect = Rect::from_center_size(center, Vec2::new(125., 65.));
        let c = color(*changed, after);
        p.rect(
            rect,
            3.,
            crate::theme::panel(),
            Stroke::new(2_f32, c),
            egui::StrokeKind::Inside,
        );
        let key = match title.as_str() {
            "Compare" => "Comparison",
            "CTU" | "CTD" | "CTUD" => "Counter",
            "TON" | "TOF" | "TP" => "Timer",
            _ => "Function block",
        };
        if selected == key {
            selection_frame(&p, rect.expand(4.));
        }
        label(&p, center - Vec2::new(0., 12.), title, c);
        label(&p, center + Vec2::new(0., 12.), detail, c);
        pick_element(ui, rect, key).on_hover_text(detail);
    }
    let pos = Pos2::new(right - 35., top);
    let c = color(
        !o.is_some_and(|o| o.output == r.output && o.coil == r.coil && o.coils == r.coils),
        after,
    );
    p.rect_filled(
        Rect::from_center_size(pos, Vec2::new(42., 38.)),
        0.,
        crate::theme::editor(),
    );
    label(
        &p,
        pos,
        match r.coil {
            crate::ladder::Coil::Normal => "( )",
            crate::ladder::Coil::Negated => "(/)",
            crate::ladder::Coil::Set => "(S)",
            crate::ladder::Coil::Reset => "(R)",
            crate::ladder::Coil::Rising => "(P)",
            crate::ladder::Coil::Falling => "(N)",
            crate::ladder::Coil::Jump => ">>",
            crate::ladder::Coil::Return => "RET",
        },
        c,
    );
    if selected == "Output coil" {
        selection_frame(
            &p,
            Rect::from_center_size(pos - Vec2::new(0., 8.), Vec2::new(75., 65.)),
        );
    }
    pick_element(
        ui,
        Rect::from_center_size(pos - Vec2::new(0., 8.), Vec2::new(75., 65.)),
        "Output coil",
    )
    .on_hover_text(crate::i18n::tr("Click a changed coil to inspect its properties."));
    label(&p, pos - Vec2::new(0., 30.), &r.output, c);
    // Non-contact logic remains explicit rather than being silently omitted by this simplified preview.
    if !r.coils.is_empty() {
        ui.colored_label(
            color(o.is_none_or(|o| o.coils != r.coils), after),
            format!("Parallel coils: {}", r.coils.iter().map(|c| format!("{} {}", c.coil.mark(), c.output).trim().to_owned()).collect::<Vec<_>>().join(", ")),
        );
    }
    if r.comparison.is_some() {
        ui.colored_label(
            color(o.is_none_or(|o| o.comparison != r.comparison), after),
            format!("Comparison: {:?}", r.comparison),
        );
    }
    if r.counter.is_some() {
        ui.colored_label(
            color(o.is_none_or(|o| o.counter != r.counter), after),
            format!("Counter: {:?}", r.counter),
        );
    }
    if r.timer.is_some() {
        ui.colored_label(
            color(o.is_none_or(|o| o.timer != r.timer), after),
            format!("Timer: {:?}", r.timer),
        );
    }
    let boxes_changed = o.is_none_or(|o| o.block != r.block || o.more_blocks != r.more_blocks);
    for (position, block) in r.boxes().enumerate() {
        ui.colored_label(color(boxes_changed, after), crate::i18n::format("Funksjonsblokk {}: {}", &[&(position + 1).to_string(), &block.summary()]));
    }
}
/// Where a transition's bar sits in a chart laid out as the SFC editor lays it out: under its
/// source steps (lower for each further transition from the same step), and the rectangle to
/// click, with room for the condition beside it.
/// A transition's condition as the comparison writes it beside the bar.
fn sfc_condition(t: &crate::sfc::Transition) -> String {
    let condition = t.condition.trim();
    if condition.chars().count() > SFC_CONDITION {
        format!("{}…", condition.chars().take(SFC_CONDITION - 1).collect::<String>())
    } else {
        condition.to_string()
    }
}
const SFC_CONDITION: usize = 40;
/// Where a transition's bar is, as the SFC editor places it, and the area that picks it.
fn sfc_bar(c: &crate::sfc::Chart, boxes: &BTreeMap<u32, Rect>, t: &crate::sfc::Transition) -> Option<(Pos2, Rect)> {
    let route = crate::sfc_ui::chart_routes(c, boxes).into_iter().find(|r| r.id == t.id)?;
    Some((route.bar, sfc_bar_area(route.bar, sfc_condition(t).chars().count() as f32 * 7.5)))
}
fn sfc_bar_area(bar: Pos2, text_width: f32) -> Rect {
    Rect::from_min_max(bar - Vec2::new(30., 9.), bar + Vec2::new(30. + text_width, 9.))
}
fn sfc(ui: &mut egui::Ui, c: &crate::sfc::Chart, other: Option<&Diagram>, after: bool, size: Vec2, selected: &str) {
    let o = match other {
        Some(Diagram::Sfc(c)) => Some(c),
        _ => None,
    };
    let (canvas, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(canvas);
    let inner: BTreeMap<u32, usize> = ui.ctx().data(|d| d.get_temp(egui::Id::unique(MACRO_CHANGES))).unwrap_or_default();
    let (mut boxes, _) = crate::sfc_ui::step_boxes(c);
    for r in boxes.values_mut() {
        *r = r.translate(canvas.min.to_vec2());
    }
    let small = egui::FontId::proportional(11.5);
    let font = egui::FontId::proportional(13.);
    for route in crate::sfc_ui::chart_routes(c, &boxes) {
        let Some(t) = c.transitions.iter().find(|t| t.id == route.id) else { continue };
        let key = format!("transitions[#{}]", t.id);
        let col = color(!o.is_some_and(|o| o.transitions.iter().any(|v| v == t)), after);
        crate::sfc_ui::paint_route(&p, c, &route, Stroke::new(1.5_f32, col), &small);
        let bar = route.bar;
        p.rect_filled(Rect::from_center_size(bar, Vec2::new(40., 4.)), 0., col);
        let galley = p.layout_no_wrap(sfc_condition(t), font.clone(), col);
        let area = sfc_bar_area(bar, galley.size().x);
        p.galley(Pos2::new(bar.x + 26., bar.y - galley.size().y / 2.), galley, col);
        if let Some(branch) = route.branch {
            p.text(Pos2::new(bar.x - 24., bar.y), egui::Align2::RIGHT_CENTER, format!("{}.", branch + 1), small.clone(), crate::theme::muted());
        }
        if selected == key {
            selection_frame(&p, area);
        }
        pick_element(ui, area, &key).on_hover_text(super::display_line(&t.condition));
    }
    for step in &c.steps {
        let Some(r) = boxes.get(&step.id).copied() else { continue };
        let key = format!("steps[#{}]", step.id);
        let col = color(!o.is_some_and(|o| o.steps.iter().any(|v| v == step)), after);
        p.rect(r, 2., crate::theme::panel(), Stroke::new(2_f32, col), egui::StrokeKind::Inside);
        if step.initial {
            p.rect_stroke(r.shrink(4.), 1., Stroke::new(1_f32, col), egui::StrokeKind::Inside);
        }
        if step.body.is_some() {
            for y in [r.top() + 5., r.bottom() - 5.] {
                p.line_segment([Pos2::new(r.left() + 4., y), Pos2::new(r.right() - 4., y)], Stroke::new(1_f32, col));
            }
        }
        label(&p, r.center(), &step.name, col);
        let area = crate::sfc_ui::paint_actions(&p, step, r, col, crate::theme::text(), &small);
        if selected == key {
            selection_frame(&p, area.expand(2.));
        }
        pick_element(ui, area, &key).on_hover_text(super::display_line(&toml::to_string_pretty(step).unwrap_or_default()));
        // Changed inside: a mark on the macro step that opens the comparison of its own chart.
        if let Some(&target) = inner.get(&step.id).filter(|_| step.body.is_some()) {
            let mark = Rect::from_center_size(r.right_top() + Vec2::new(-2., 2.), Vec2::splat(16.));
            p.circle_filled(mark.center(), 8., crate::theme::warning());
            p.text(mark.center(), egui::Align2::CENTER_CENTER, "›", egui::FontId::proportional(14.), crate::theme::panel());
            let response = ui
                .interact(mark, ui.scope_id().with(("macro-mark", step.id)), Sense::click())
                .on_hover_text(crate::i18n::tr("Endret inne i makrotrinnet. Klikk for å åpne sammenligningen av det."))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(MACRO_JUMP), target));
                ui.ctx().request_repaint();
            }
        }
    }
}
fn fields<T: Serialize>(value: &T) -> BTreeMap<String, String> {
    fn walk(path: String, v: &toml::Value, out: &mut BTreeMap<String, String>) {
        match v {
            toml::Value::Table(t) => {
                for (k, v) in t {
                    walk(
                        if path.is_empty() {
                            k.clone()
                        } else {
                            format!("{path}.{k}")
                        },
                        v,
                        out,
                    )
                }
            }
            toml::Value::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    walk(format!("{path}[{}]", i + 1), v, out)
                }
            }
            _ => {
                out.insert(path, v.to_string());
            }
        }
    }
    let mut out = BTreeMap::new();
    if let Ok(v) = toml::Value::try_from(value) {
        walk(String::new(), &v, &mut out);
    }
    out
}
fn properties(d: &Diagram) -> BTreeMap<String, String> {
    match d {
        Diagram::Fbd(_, n) => {
            let mut result = BTreeMap::new();
            result.insert("name".into(), n.name.clone());
            result.insert("comment".into(), n.comment.clone());
            result.insert("enabled".into(), n.enabled.to_string());
            result.insert("schema_version".into(), n.graph.schema_version.to_string());
            result.insert(
                "block_order".into(),
                n.graph
                    .blocks
                    .iter()
                    .map(|b| b.id.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            result.insert(
                "wire_order".into(),
                n.graph
                    .wires
                    .iter()
                    .map(|w| format!("{}:{} -> {}:{}", w.from, w.from_pin, w.to, w.pin))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            for b in &n.graph.blocks {
                for (k, v) in fields(b) {
                    result.insert(format!("blocks[#{}].{k}", b.id), v);
                }
            }
            for w in &n.graph.wires {
                for (k, v) in fields(w) {
                    result.insert(
                        format!("wires[{}:{} -> {}:{}].{k}", w.from, w.from_pin, w.to, w.pin),
                        v,
                    );
                }
            }
            result
        }
        Diagram::Ld(r) => fields(r),
        Diagram::Sfc(c) => sfc_properties(c),
    }
}
/// An SFC chart and the charts of its macro steps, at any depth: for each, a key from the ids of
/// the macro steps leading to it (0 for the top), a title, and the chart with each macro step's
/// own chart left empty, so a change inside a macro step is a change of that level only.
const MACRO_CHANGES: &str = "diagram-compare-macro-changes";
const MACRO_JUMP: &str = "diagram-compare-macro-jump";
/// The macro steps of an SFC chart level with changes in their own chart (at any depth), each
/// with the change to open: the one nearest the level.
fn macro_changes(current: &Change, list: &[(usize, &Change)]) -> BTreeMap<u32, usize> {
    let mut found: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    if current.lang() != Some(Lang::Sfc) {
        return BTreeMap::new();
    }
    let here = &current.location;
    for (index, change) in list {
        let there = &change.location;
        if change.lang() != Some(Lang::Sfc)
            || there.owner != here.owner
            || !there.pou.eq_ignore_ascii_case(&here.pou)
            || there.macro_path.len() <= here.macro_path.len()
            || !there.macro_path.starts_with(&here.macro_path)
        {
            continue;
        }
        let step = there.macro_path[here.macro_path.len()];
        let depth = there.macro_path.len();
        if found.get(&step).is_none_or(|(d, _)| depth < *d) {
            found.insert(step, (depth, *index));
        }
    }
    found.into_iter().map(|(step, (_, index))| (step, index)).collect()
}
type SfcLevel = (u64, String, crate::sfc::Chart, Vec<u32>);
fn sfc_levels(chart: &crate::sfc::Chart) -> Vec<SfcLevel> {
    fn walk(chart: &crate::sfc::Chart, path: &[u32], names: &[&str], out: &mut Vec<SfcLevel>) {
        // FNV-1a over the ids: stays when steps are renamed or other macro steps come and go.
        let key = if path.is_empty() {
            0
        } else {
            path.iter().flat_map(|id| id.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)).max(1)
        };
        let title = if names.is_empty() { "Chart".to_owned() } else { format!("Macro step {}", names.join(" / ")) };
        let mut level = chart.clone();
        for step in &mut level.steps {
            if let Some(body) = &mut step.body {
                *body = crate::sfc::Chart { uid: String::new(), schema_version: body.schema_version, reset: String::new(), steps: Vec::new(), transitions: Vec::new() };
            }
        }
        out.push((key, title, level, path.to_vec()));
        for step in &chart.steps {
            if let Some(body) = &step.body {
                let mut path = path.to_vec();
                path.push(step.id);
                let mut names = names.to_vec();
                names.push(&step.name);
                walk(body, &path, &names, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(chart, &[], &[], &mut out);
    out
}
/// Steps and transitions by their ids, which stay when a step is renamed. The step order and a
/// transition's steps are ids too, so renaming a step changes only its name (the element list
/// shows the names); a transition's priority is its place among those from the same step.
fn sfc_properties(c: &crate::sfc::Chart) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    let names = |ids: &[u32]| ids.iter().map(|id| format!("#{id}")).collect::<Vec<_>>().join(", ");
    result.insert("reset".into(), c.reset.clone());
    result.insert("step_order".into(), names(&c.steps.iter().map(|s| s.id).collect::<Vec<_>>()));
    for step in &c.steps {
        for (k, v) in fields(step) {
            // A macro step's own chart is a level of its own.
            if k != "id" && !k.starts_with("body") {
                result.insert(format!("steps[#{}].{k}", step.id), v);
            }
        }
        if step.body.is_some() {
            result.insert(format!("steps[#{}].macro_step", step.id), "true".into());
        }
    }
    for t in &c.transitions {
        let path = format!("transitions[#{}]", t.id);
        let priority = t.from.first().and_then(|&from| c.outgoing(from).position(|o| o.id == t.id)).unwrap_or(0);
        result.insert(format!("{path}.priority"), (priority + 1).to_string());
        result.insert(format!("{path}.from"), names(&t.from));
        result.insert(format!("{path}.to"), names(&t.to));
        result.insert(format!("{path}.condition"), t.condition.clone());
        if !t.comment.is_empty() {
            result.insert(format!("{path}.comment"), t.comment.clone());
        }
    }
    result
}
fn element_path(path: &str) -> &str {
    if path.starts_with("blocks[") || path.starts_with("wires[") || path.starts_with("steps[") || path.starts_with("transitions[") {
        return path.find(']').map_or(path, |i| &path[..=i]);
    }
    if path.starts_with("branches[") {
        let end = path.find(']').map_or(path.len(), |i| i + 1);
        if path[end..].starts_with(".contacts[") {
            return path[end..].find(']').map_or(path, |i| &path[..=end + i]);
        }
        return &path[..end];
    }
    match path.split(['.', '[']).next().unwrap_or(path) {
        "output" | "coil" => "Output coil",
        "counter" => "Counter",
        "timer" => "Timer",
        "block" | "more_blocks" => "Function block",
        "comparison" => "Comparison",
        _ => "Network settings",
    }
}
#[cfg(test)]
fn element_label(key: &str, version: &Diagram) -> String {
    element_label_in(key, version, false)
}
/// A fixed word of an element caption, in the UI language when the caption is shown.
/// The UI text is looked up by its Norwegian key, since several English words have rows of another meaning.
fn word(shown: bool, text: &'static str) -> &'static str {
    if !shown {
        return text;
    }
    crate::i18n::tr(match text {
        "Block" => "Blokk",
        "Connection" => "Kobling",
        "Initial step" => "Initialtrinn",
        "Macro step" => "Makrotrinn",
        "Step" => "Trinn",
        "Transition" => "Overgang",
        "Output coil" => "Utgangsspole",
        "Branch" => "Gren",
        "Contact" => "Kontakt",
        other => other,
    })
}
fn element_label_in(key: &str, version: &Diagram, shown: bool) -> String {
    let w = |text| word(shown, text);
    match version {
        Diagram::Fbd(_, n) => {
            if let Some(id) = key
                .strip_prefix("blocks[#")
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<u64>().ok())
            {
                if let Some(b) = n.graph.blocks.iter().find(|b| b.id == id) {
                    let binding = if b.binding.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", b.binding)
                    };
                    return format!("{} #{id} · {}{binding}", w("Block"), b.label());
                }
            }
            if let Some(wire) = key.strip_prefix("wires[").and_then(|s| s.strip_suffix(']')) {
                return format!("{} {wire}", w("Connection"));
            }
        }
        Diagram::Sfc(c) => {
            let id = |prefix: &str| key.strip_prefix(prefix).and_then(|s| s.strip_suffix(']')).and_then(|s| s.parse::<u32>().ok());
            if let Some(step) = id("steps[#").and_then(|id| c.step(id)) {
                let kind = w(if step.initial {
                    "Initial step"
                } else if step.body.is_some() {
                    "Macro step"
                } else {
                    "Step"
                });
                return format!("{kind} {}", step.name);
            }
            if let Some(t) = id("transitions[#").and_then(|id| c.transitions.iter().find(|t| t.id == id)) {
                let names = |ids: &[u32]| ids.iter().map(|&id| c.step(id).map_or("?", |s| s.name.as_str())).collect::<Vec<_>>().join(", ");
                return format!("{} {} → {}", w("Transition"), names(&t.from), names(&t.to));
            }
        }
        Diagram::Ld(r) => {
            if key == "Output coil" {
                return format!("{} · {}", w("Output coil"), r.output);
            }
            if let Some(branch) = key.strip_prefix("branches[") {
                if let Some((number, rest)) = branch.split_once(']') {
                    if let Ok(bi) = number.parse::<usize>() {
                        if let Some(ci) = rest
                            .strip_prefix(".contacts[")
                            .and_then(|s| s.strip_suffix(']'))
                            .and_then(|s| s.parse::<usize>().ok())
                        {
                            if let Some(c) = bi
                                .checked_sub(1)
                                .and_then(|i| r.branches.get(i))
                                .and_then(|b| ci.checked_sub(1).and_then(|i| b.contacts.get(i)))
                            {
                                return format!("{} {bi} · {} {ci} · {}", w("Branch"), w("Contact"), c.variable);
                            }
                        }
                        return format!("{} {bi}", w("Branch"));
                    }
                }
            }
        }
    }
    if shown {
        crate::i18n::tr(key).to_owned()
    } else {
        key.to_owned()
    }
}
fn element_caption(key: &str, change: &Change) -> String {
    element_caption_in(key, change, false)
}
/// The caption of an element; `shown` gives it in the UI language (the copied summary stays English).
fn element_caption_in(key: &str, change: &Change, shown: bool) -> String {
    // An LD branch or contact is named after its place in each version.
    let keys = ld_keys(change.before.as_ref(), change.after.as_ref());
    let label = |v: &Diagram, side: usize| match keys.placed(side, key) {
        Some(placed) if matches!(v, Diagram::Ld(_)) => (
            element_label_in(&placed, v, false),
            element_label_in(&placed, v, shown),
        ),
        None if matches!(v, Diagram::Ld(_)) => (key.to_owned(), key.to_owned()),
        _ => (element_label_in(key, v, false), element_label_in(key, v, shown)),
    };
    let before = change.before.as_ref().map(|v| label(v, 0));
    let after = change.after.as_ref().map(|v| label(v, 1));
    match (before, after) {
        (Some(a), Some(b)) if a.0 == key => b.1,
        (Some(a), Some(b)) if b.0 == key => a.1,
        (Some(a), Some(b)) if a.0 != b.0 => format!("{} → {}", a.1, b.1),
        (_, Some(b)) => b.1,
        (Some(a), _) => a.1,
        _ if shown => crate::i18n::tr(key).to_owned(),
        _ => key.to_owned(),
    }
}
fn ordered_element_keys(change: &Change, wanted: &BTreeSet<String>) -> Vec<String> {
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    let mut add = |key: String| {
        if wanted.contains(&key) && seen.insert(key.clone()) {
            ordered.push(key);
        }
    };
    add("Network settings".into());
    let keys = ld_keys(change.before.as_ref(), change.after.as_ref());
    for (side, version) in [(1, &change.after), (0, &change.before)] {
        let Some(version) = version else { continue };
        match version {
            Diagram::Fbd(_, n) => {
                for b in &n.graph.blocks {
                    add(format!("blocks[#{}]", b.id));
                }
                for w in &n.graph.wires {
                    add(format!(
                        "wires[{}:{} -> {}:{}]",
                        w.from, w.from_pin, w.to, w.pin
                    ));
                }
            }
            Diagram::Sfc(c) => {
                for step in &c.steps {
                    add(format!("steps[#{}]", step.id));
                }
                for t in &c.transitions {
                    add(format!("transitions[#{}]", t.id));
                }
            }
            Diagram::Ld(r) => {
                for (bi, branch) in r.branches.iter().enumerate() {
                    add(keys.key(side, bi, None));
                    for ci in 0..branch.contacts.len() {
                        add(keys.key(side, bi, Some(ci)));
                    }
                }
                for (key, present) in [
                    ("Comparison", r.comparison.is_some()),
                    ("Counter", r.counter.is_some()),
                    ("Timer", r.timer.is_some()),
                    ("Function block", r.block.is_some()),
                    ("Output coil", true),
                ] {
                    if present {
                        add(key.into());
                    }
                }
            }
        }
    }
    for key in wanted {
        add(key.clone());
    }
    ordered
}
fn change_summary(change: &Change, element: &str) -> String {
    let selected: Vec<_> = change
        .details
        .iter()
        .filter(|d| element.is_empty() || element_path(&d.path) == element)
        .collect();
    let scope = if element.is_empty() {
        "Entire network".to_owned()
    } else {
        element_caption(element, change)
    };
    let mut summary = format!("Project diagram comparison\nNetwork: {}\nScope: {}\n{} changed properties\nCaptured saved versions; no live runtime values.\n", change.label, scope, selected.len());
    for detail in selected {
        summary.push_str(&format!(
            "\nProperty: {}\nChange: {}\nBefore:\n{}\nAfter:\n{}\n",
            detail.path,
            detail.category.label(),
            detail.before.as_deref().unwrap_or("(not present)"),
            detail.after.as_deref().unwrap_or("(not present)")
        ));
    }
    summary
}
pub(super) fn review_entries(changes: &[Change], lang: Lang) -> Vec<String> {
    changes
        .iter()
        .filter(|change| change.lang() == Some(lang))
        .map(|change| format!("{} · {:?}", change.summary(), change.label))
        .collect()
}
pub(super) fn language_count(changes: &[Change], lang: Lang) -> usize {
    changes.iter().filter(|change| change.lang() == Some(lang)).count()
}
pub(super) fn show(ui: &mut egui::Ui, changes: &[Change], view: Lang) {
    ui.weak(crate::i18n::tr("Captured saved versions. Red: previous/removed; green: current/added. Exact differences below. No live values."));
    match view {
        Lang::Ld => {
            ui.weak(crate::i18n::tr("LD pairs networks, branches and contacts by content and name, so what is inserted, removed or moved leaves the rest as it was."));
        }
        Lang::Sfc => {
            ui.weak(crate::i18n::tr("SFC pairs steps and transitions by their ids, which stay when a step is renamed. Each macro step's own chart is compared and drawn on its own."));
        }
        Lang::Fbd => {}
    }
    let state_id = super::comparison_scope(ui.ctx(), ui.scope_id().with(("diagram-outline", view)));
    let mut query = ui.ctx().data_mut(|d| {
        d.get_temp::<String>(state_id.with("query"))
            .unwrap_or_default()
    });
    let mut filter = ui.ctx().data_mut(|d| {
        d.get_temp::<Filter>(state_id.with("filter"))
            .unwrap_or_default()
    });
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::theme::field(&mut query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Search networks, blocks or changed values…")))
                .char_limit(256)
                .desired_width(352.),
        );
        egui::ComboBox::from_id_salt(state_id.with("filter"))
            .selected_text(filter.shown())
            .show_ui(ui, |ui| {
                for option in [
                    Filter::All,
                    Filter::Logic,
                    Filter::LayoutOnly,
                    Filter::MetadataOnly,
                    Filter::OrderStructure,
                ] {
                    ui.selectable_value(&mut filter, option, option.shown());
                }
            });
        if ui
            .add_enabled(
                !query.is_empty() || filter != Filter::All,
                egui::Button::new(crate::i18n::tr("Clear filters")),
            )
            .clicked()
        {
            query.clear();
            filter = Filter::All;
        }
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(state_id.with("query"), query.clone());
        d.insert_temp(state_id.with("filter"), filter);
    });
    let is_language = |c: &&Change| c.lang() == Some(view);
    let total = changes.iter().filter(is_language).count();
    let list: Vec<_> = changes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_language(c) && c.accepts(filter, &query))
        .collect();
    ui.label(crate::i18n::format("Showing {} of {} changed networks", &[&(list.len()).to_string(), &total.to_string()]));
    if list.is_empty() {
        ui.label(if total == 0 {
            "No diagram differences in this comparison."
        } else {
            "No changes match these filters. Clear filters to see all changes."
        });
        return;
    }
    // A click on the mark of a macro step goes to the comparison of its own chart.
    if let Some(target) = ui.ctx().data_mut(|d| d.remove_temp::<usize>(egui::Id::unique(MACRO_JUMP))) {
        if let Some((_, change)) = list.iter().find(|(index, _)| *index == target) {
            outline::reveal(ui.ctx(), state_id, &change.location);
            ui.ctx().data_mut(|d| d.insert_temp(state_id.with("selection"), target));
        }
    }
    let mut selected = ui.ctx().data_mut(|d| {
        d.get_temp::<usize>(state_id.with("selection"))
            .unwrap_or(list[0].0)
    });
    if !list.iter().any(|(index, _)| *index == selected) {
        selected = list[0].0;
    }
    egui::CollapsingHeader::new(crate::i18n::format("Browse changed networks ({})", &[&(list.len()).to_string()]))
        .id_salt(state_id.with("network-browser"))
        .default_open(false)
        .show(ui, |ui| {
            outline::show(
                ui,
                &list,
                &mut selected,
                state_id,
                &format!("{}\0{}", query, filter.label()),
            );
        });
    let mut position = list
        .iter()
        .position(|(index, _)| *index == selected)
        .unwrap_or(0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(position > 0, egui::Button::new(crate::i18n::tr("Previous change")))
            .clicked()
        {
            position -= 1;
        }
        ui.label(format!("{} / {}", position + 1, list.len()));
        if ui
            .add_enabled(position + 1 < list.len(), egui::Button::new(crate::i18n::tr("Next change")))
            .clicked()
        {
            position += 1;
        }
    });
    let (index, c) = list[position];
    if index != selected {
        outline::reveal(ui.ctx(), state_id, &c.location);
        ui.ctx().request_repaint();
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(state_id.with("selection"), index));
    let inner = macro_changes(c, &list);
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(MACRO_CHANGES), inner));
    ui.strong(super::display_line(&shown_location(&c.location)))
        .on_hover_text(super::display_line(&c.label));
    ui.label(c.shown_summary());
    let id = state_id;
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for detail in &c.details {
        *counts.entry(element_path(&detail.path)).or_default() += 1;
    }
    let keys = ld_keys(c.before.as_ref(), c.after.as_ref());
    let presence = |version: Option<&Diagram>, side: usize| -> BTreeSet<String> {
        version
            .map(|d| keyed_properties(d, side, &keys))
            .unwrap_or_default()
            .keys()
            .map(|path| element_path(path).to_owned())
            .collect()
    };
    let before_elements = presence(c.before.as_ref(), 0);
    let after_elements = presence(c.after.as_ref(), 1);
    let wanted = counts.keys().map(|key| (*key).to_owned()).collect();
    let entries: Vec<_> = ordered_element_keys(c, &wanted)
        .into_iter()
        .map(|key| elements::Entry {
            caption: element_caption_in(&key, c, true),
            status: elements::Status::from_presence(
                before_elements.contains(&key),
                after_elements.contains(&key),
            ),
            count: counts[key.as_str()],
            key,
        })
        .collect();
    let element_id = state_id.with(("property-element", &c.label));
    let mut element = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(element_id))
        .unwrap_or_default();
    if !entries.iter().any(|e| e.key == element) {
        element.clear();
    }
    elements::show(ui, &entries, &mut element, element_id);
    ui.ctx()
        .data_mut(|d| d.insert_temp(element_id, element.clone()));
    ui.horizontal_wrapped(|ui| {
        let label = if element.is_empty() { "Kopier nettverkssammendrag" } else { "Kopier elementsammendrag" };
        if ui.button(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr("Copy exact changed properties and complete before/after values from the captured comparison.")).clicked() {
            super::copy_comparison(ui.ctx(),change_summary(c,&element),"Diagram summary copied");
        }
    });
    viewport::show(ui, c, state_id);
    element = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(element_id))
        .unwrap_or_default();
    ui.weak(crate::i18n::tr("Accent outline: selected element. Red/green: changed values. Network settings have no individual diagram symbol."));
    ui.separator();
    ui.strong(crate::i18n::tr("Changed properties"));
    let details: Vec<_> = c
        .details
        .iter()
        .filter(|d| element.is_empty() || element_path(&d.path) == element)
        .collect();
    ui.label(crate::i18n::format("{} of {} changed properties", &[&(details.len()).to_string(), &(c.details.len()).to_string()]));
    let row_height = ui.text_style_height(&egui::TextStyle::Body) + 8.;
    let draw_row = |ui: &mut egui::Ui, values: [(&str, Color32); 4], heading: bool| {
        let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x).max(100.);
        ui.horizontal(|ui| {
            for (column, (value, color)) in values.into_iter().enumerate() {
                let fraction = [0.36, 0.18, 0.23, 0.23][column];
                let text = super::display_line(value).replace(['\r', '\n'], " ");
                let mut rich = egui::RichText::new(text).color(color);
                if heading {
                    rich = rich.strong();
                }
                let response = ui.add_sized(
                    [width * fraction, row_height - 4.],
                    egui::Label::new(rich).truncate().sense(Sense::click()),
                );
                response.clone().on_hover_text(super::display_line(value));
                procerion_ui::menu::context(&response, |ui| {
                    if ui.button(crate::i18n::tr("Copy complete value")).clicked() {
                        super::copy_comparison(ui.ctx(), value.to_owned(), "Value copied");
                        procerion_ui::menu::close(ui);
                    }
                });
            }
        });
    };
    let normal = crate::theme::text();
    draw_row(
        ui,
        [
            (crate::i18n::tr("Property"), normal),
            (crate::i18n::tr("Endring"), normal),
            (crate::i18n::tr("Before"), normal),
            (crate::i18n::tr("After"), normal),
        ],
        true,
    );
    egui::ScrollArea::vertical()
        .id_salt(id.with("properties"))
        .max_height(230.)
        .show_rows(ui, row_height, details.len(), |ui, range| {
            for detail in &details[range] {
                draw_row(
                    ui,
                    [
                        (&shown_path(c, &detail.path), normal),
                        (detail.category.shown(), normal),
                        (
                            detail.before.as_deref().unwrap_or(crate::i18n::tr("Ikke til stede")),
                            crate::theme::error(),
                        ),
                        (
                            detail.after.as_deref().unwrap_or(crate::i18n::tr("Ikke til stede")),
                            crate::theme::success(),
                        ),
                    ],
                    false,
                );
            }
        });
}
#[cfg(test)]
mod tests {
    #[test] fn cnc_schema_nine_is_supported_by_git_comparison(){assert!(compare(None,Some("schema_version=9\nmain='PROGRAM Main END_PROGRAM'\n")).is_ok());}

    use super::*;
    #[test]
    fn element_order_follows_saved_diagram_and_keeps_removed_and_unknown_entries() {
        let doc = crate::networks::Document::demo();
        let before = doc.networks[0].clone();
        let mut after = before.clone();
        let removed = after.graph.blocks.remove(0);
        after.graph.blocks.reverse();
        let mut c = Change {
            label: "Test".into(),
            location: Location {
                owner: None,
                scope: "Project".into(),
                pou: "Main".into(),
                network: "Network 1".into(),
                order: 0,
                network_id: 1,
                macro_path: Vec::new(),
            },
            before: Some(Diagram::Fbd(0, before)),
            after: Some(Diagram::Fbd(0, after.clone())),
            details: vec![],
            search: String::new(),
        };
        let key = |id| format!("blocks[#{id}]");
        let wanted: BTreeSet<_> = after
            .graph
            .blocks
            .iter()
            .map(|b| key(b.id))
            .chain([
                key(removed.id),
                "Network settings".into(),
                "future field".into(),
            ])
            .collect();
        let mut expected = vec!["Network settings".to_owned()];
        expected.extend(after.graph.blocks.iter().map(|b| key(b.id)));
        expected.extend([key(removed.id), "future field".into()]);
        assert_eq!(ordered_element_keys(&c, &wanted), expected);
        assert!(!element_caption(&key(removed.id), &c).contains('→'));
        let mut rung = crate::ladder::Rung::default();
        let contact = rung.branches[0].contacts[0].clone();
        rung.branches[0].contacts = vec![contact; 12];
        c.before = None;
        c.after = Some(Diagram::Ld(rung));
        let keys = [
            "branches[1].contacts[1]",
            "branches[1].contacts[2]",
            "branches[1].contacts[10]",
            "branches[1].contacts[12]",
            "Output coil",
        ];
        let wanted = keys.iter().map(|s| s.to_string()).collect();
        assert_eq!(ordered_element_keys(&c, &wanted), keys);
    }
    #[test]
    fn copied_summary_scopes_exact_values_and_preserves_unicode_multiline_and_removals() {
        let source = "før\n".to_owned() + &"lang verdi ø".repeat(1000);
        let c = Change {
            label: "Controller (#7) / Pump / Network 2".into(),
            location: Location {
                owner: Some(7),
                scope: "Controller (#7)".into(),
                pou: "Pump".into(),
                network: "Network 2".into(),
                order: 1,
                network_id: 2,
                macro_path: Vec::new(),
            },
            before: None,
            after: None,
            search: String::new(),
            details: vec![
                Detail {
                    path: "blocks[#42].binding".into(),
                    before: Some(source.clone()),
                    after: Some("Etter".into()),
                    category: Category::Logic,
                },
                Detail {
                    path: "blocks[#99].binding".into(),
                    before: Some("RemovedSignal".into()),
                    after: None,
                    category: Category::Structure,
                },
            ],
        };
        let summary = change_summary(&c, "blocks[#42]");
        assert!(summary.contains(&source));
        assert!(summary.contains("After:\nEtter"));
        assert!(summary.contains("1 changed properties"));
        assert!(!summary.contains("RemovedSignal"));
        let summary = change_summary(&c, "");
        assert!(summary.contains("Entire network"));
        assert!(summary.contains("Controller (#7) / Pump / Network 2"));
        assert!(summary.contains("RemovedSignal\nAfter:\n(not present)"));
        assert!(summary.contains("2 changed properties"));
    }
    #[test]
    fn wire_hit_testing_follows_segment_instead_of_bounding_rectangle() {
        let a = Pos2::new(20., 20.);
        let b = Pos2::new(120., 120.);
        assert!(near_segment(a, b, Pos2::new(70., 73.), 6.));
        assert!(!near_segment(a, b, Pos2::new(25., 115.), 6.));
        assert!(!near_segment(a, b, Pos2::new(145., 145.), 6.));
        assert!(near_segment(a, a, Pos2::new(23., 24.), 6.));
        assert!(!near_segment(a, a, Pos2::new(30., 20.), 6.));
        for zoom in [0.05, 0.5, 1., 2.] {
            let a = Pos2::new(a.x * zoom, a.y * zoom);
            let b = Pos2::new(b.x * zoom, b.y * zoom);
            assert!(near_segment(a, b, a.lerp(b, 0.5) + Vec2::new(0., 4.), 6.));
        }
    }
    #[test]
    fn selection_adds_visual_outline_without_changing_saved_diagrams() {
        let doc = crate::networks::Document::demo();
        let n = &doc.networks[0];
        let original = toml::to_string(n).unwrap();
        let render = |selected: &str| {
            let ctx = egui::Context::default();
            procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    fbd(ui, n, None, true, Vec2::new(2000., 1000.), selected);
                });
            })
            .shapes
            .len()
        };
        let baseline = render("");
        assert_eq!(
            render(&format!("blocks[#{}]", n.graph.blocks[0].id)),
            baseline + 1
        );
        assert_eq!(render("blocks[#999999]"), baseline);
        assert_eq!(toml::to_string(n).unwrap(), original);
        let rung = crate::ladder::Rung::default();
        let original = toml::to_string(&rung).unwrap();
        let render = |selected: &str| {
            let ctx = egui::Context::default();
            procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ld(
                        ui,
                        &rung,
                        None,
                        true,
                        viewport::Scene {
                            size: Vec2::new(600., 200.),
                            operators: 0,
                        },
                        selected,
                    );
                });
            })
            .shapes
            .len()
        };
        assert_eq!(render("Output coil"), render("") + 1);
        assert_eq!(render("branches[1].contacts[1]"), render("") + 1);
        assert_eq!(toml::to_string(&rung).unwrap(), original);
    }
    #[test]
    fn element_captions_show_bindings_and_preserve_renamed_values() {
        let mut doc = crate::networks::Document::demo();
        let network = &mut doc.networks[0];
        network.graph.blocks[0].binding = "PreviousSignal".into();
        let id = network.graph.blocks[0].id;
        let before = Diagram::Fbd(0, network.clone());
        network.graph.blocks[0].binding = "CurrentSignal".into();
        let after = Diagram::Fbd(0, network.clone());
        let key = format!("blocks[#{id}]");
        assert!(element_label(&key, &before).contains("PreviousSignal"));
        assert!(element_label(&key, &after).contains("CurrentSignal"));
        assert_eq!(
            element_label("wires[1:0 -> 2:1]", &after),
            "Connection 1:0 -> 2:1"
        );
    }
    #[test]
    fn element_groups_keep_stable_block_wire_and_contact_identities() {
        assert_eq!(element_path("blocks[#42].x"), "blocks[#42]");
        assert_eq!(
            element_path("wires[1:OUT -> 2:IN].feedback"),
            "wires[1:OUT -> 2:IN]"
        );
        assert_eq!(
            element_path("branches[2].contacts[3].variable"),
            "branches[2].contacts[3]"
        );
        assert_eq!(element_path("branches[2].enabled"), "branches[2]");
        assert_eq!(element_path("coil"), element_path("output"));
        assert_eq!(element_path("timer.preset_ms"), "Timer");
        assert_eq!(element_path("block.inputs.Step"), "Function block");
        assert_eq!(element_path("more_blocks[1].instance"), "Function block");
        assert_eq!(element_path("name"), "Network settings");
    }
    fn project(f: &crate::networks::Document, l: &crate::ladder::Document) -> String {
        toml::to_string(&Project {
            schema_version: 8,
            devices: vec![],
            objects: vec![
                Object {
                    owner: None,
                    name: "Diagram".into(),
                    language: crate::objects::Language::Fbd,
                    fbd: Some(f.clone()),
                    ladder: None,
                    sfc: None,
                },
                Object {
                    owner: None,
                    name: "Ladder".into(),
                    language: crate::objects::Language::Ld,
                    fbd: None,
                    ladder: Some(l.clone()),
                    sfc: None,
                },
            ],
        })
        .unwrap()
    }
    #[test]
    fn an_inserted_contact_or_branch_is_the_only_change_in_its_rung() {
        let mut before = crate::ladder::Rung::default();
        let contact = |name: &str| crate::ladder::Contact { variable: name.into(), ..before.branches[0].contacts[0].clone() };
        let (a, b, c) = (contact("A"), contact("B"), contact("C"));
        before.branches[0].contacts = vec![a.clone(), b.clone()];
        let mut after = before.clone();
        after.branches[0].contacts.insert(0, c.clone());
        let mut branch = before.branches[0].clone();
        branch.contacts = vec![c];
        after.branches.insert(0, branch);
        let (old, new) = (Diagram::Ld(before), Diagram::Ld(after));
        let details = detail_changes(Some(&old), Some(&new));
        let elements: BTreeSet<_> = details.iter().map(|d| element_path(&d.path).to_owned()).collect();
        // The new branch and the new contact; A and B keep their keys.
        assert_eq!(elements, BTreeSet::from(["branches[2].contacts[1]".to_owned(), "branches[1].contacts[3]".to_owned()]), "{details:?}");
        assert!(details.iter().all(|d| d.before.is_none()), "{details:?}");
        let change = Change {
            label: "LD".into(),
            location: Location { owner: None, network_id: 0, scope: "Project".into(), pou: "Ladder".into(), network: "Network 1: Start".into(), order: 0, macro_path: Vec::new() },
            before: Some(old),
            after: Some(new),
            details,
            search: String::new(),
        };
        // Named after their places in the newer version: the inserted contact is first in the second branch.
        assert_eq!(element_caption("branches[1].contacts[3]", &change), "Branch 2 · Contact 1 · C");
        assert_eq!(element_caption("branches[2].contacts[1]", &change), "Branch 1 · Contact 1 · C");
        assert_eq!(element_caption("branches[1].contacts[1]", &change), "Branch 1 · Contact 1 · A → Branch 2 · Contact 2 · A");
    }
    #[test]
    fn an_inserted_fbd_network_is_the_only_change_and_a_moved_one_is_an_order_change() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let before = project(&f, &l);
        let mut inserted = f.clone();
        let mut extra = f.networks[0].clone();
        extra.id = f.networks.iter().map(|n| n.id).max().unwrap() + 1;
        extra.name = "Inserted".into();
        inserted.networks.insert(0, extra);
        let c = compare(Some(&before), Some(&project(&inserted, &l))).unwrap();
        assert_eq!(c.len(), 1, "{:?}", c.iter().map(|c| &c.label).collect::<Vec<_>>());
        assert!(c[0].before.is_none());
        assert!(c.iter().all(|c| c.details.iter().all(|d| d.path != "network_order")));
        let mut moved = inserted.clone();
        let last = moved.networks.pop().unwrap();
        moved.networks.insert(0, last);
        let c = compare(Some(&project(&inserted, &l)), Some(&project(&moved, &l))).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].details[0].path, "network_order");
        assert!(c[0].details.iter().all(|d| d.category == Category::Order));
    }
    #[test]
    fn compares_changes_additions_deletions_and_order_without_mutation() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let a = project(&f, &l);
        let mut f2 = f.clone();
        f2.networks.swap(0, 1);
        let mut l2 = l.clone();
        l2.rungs[0].branches[0].contacts[0].variable = "Changed".into();
        let b = project(&f2, &l2);
        let c = compare(Some(&a), Some(&b)).unwrap();
        // Two FBD networks trade places: one of them moved (Studio 0.999.282), and the changed rung.
        assert_eq!(c.len(), 2);
        assert!(compare(Some(&a), Some(&a)).unwrap().is_empty());
        assert_eq!(compare(None, Some(&a)).unwrap().len(), 3);
        assert_eq!(compare(Some(&a), None).unwrap().len(), 3);
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, &c, Lang::Fbd);
                show(ui, &c, Lang::Ld);
            });
        });
        assert_eq!(a, project(&f, &l));
    }
    #[test]
    fn wire_and_block_settings_are_compared_even_when_positions_match() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let mut changed = f.clone();
        changed.networks[0].graph.wires[0].inverted = true;
        changed.networks[0].graph.blocks[0].comment = "Changed description".into();
        let changes = compare(Some(&project(&f, &l)), Some(&project(&changed, &l))).unwrap();
        assert_eq!(changes.len(), 1);
        let before = properties(changes[0].before.as_ref().unwrap());
        let after = properties(changes[0].after.as_ref().unwrap());
        assert_ne!(
            before.get("wires[1:0 -> 2:0].inverted"),
            after.get("wires[1:0 -> 2:0].inverted")
        );
        assert_ne!(
            before.get("blocks[#1].comment"),
            after.get("blocks[#1].comment")
        );
    }
    #[test]
    #[ignore = "writes a visual QA fixture to an explicitly supplied empty directory"]
    fn write_visual_fixture() {
        let directory = std::path::PathBuf::from(
            std::env::var("PROCERION_GIT_FIXTURE")
                .expect("Set PROCERION_GIT_FIXTURE to a new directory"),
        );
        assert!(!directory.exists());
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("DiagramReview.procerion");
        let mut studio = crate::Studio::new();
        for (name, language) in [
            ("ControlFBD", crate::objects::Language::Fbd),
            ("ControlLD", crate::objects::Language::Ld),
            ("Z_AuxiliaryFBD", crate::objects::Language::Fbd),
        ] {
            studio
                .add_object(crate::objects::Request {
                    owner: None,
                    name: name.into(),
                    kind: crate::objects::Kind::Program,
                    language,
                    return_type: "BOOL".into(),
                })
                .unwrap();
        }
        studio.objects[0].fbd.document = crate::networks::Document::demo();
        studio.objects[2].fbd.document = crate::networks::Document::demo();
        std::fs::write(&path, studio.project_text().unwrap()).unwrap();
        let git = |args: &[&str]| {
            let mut c = super::super::git(&directory);
            c.args(args);
            super::super::checked(
                super::super::run(
                    c,
                    std::time::Instant::now() + std::time::Duration::from_secs(10),
                )
                .unwrap(),
            )
            .unwrap();
        };
        git(&["init", "--initial-branch=main"]);
        git(&["add", "--", "DiagramReview.procerion"]);
        git(&[
            "-c",
            "user.name=Visual QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "core.hooksPath=",
            "commit",
            "-m",
            "Baseline diagrams",
        ]);
        studio.objects[0].fbd.document.networks[0].graph.blocks[1].kind =
            crate::fbd::BlockKind::And;
        studio.objects[0].fbd.document.networks[0].graph.blocks[1].name = "Permit".into();
        studio.objects[1].ladder.rungs[0].branches[0].contacts[0].normally_closed = true;
        studio.objects[1].ladder.rungs[0].output = "Alarm".into();
        studio.objects[0].fbd.document.networks[1].graph.blocks[1].x += 40.;
        studio.objects[2].fbd.document.networks[0].comment = "Review operating description".into();
        studio.objects[2].fbd.document.networks[1].enabled = false;
        std::fs::write(path, studio.project_text().unwrap()).unwrap();
    }
    #[test]
    fn filters_distinguish_layout_descriptions_logic_and_order_and_search_both_versions() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let base = project(&f, &l);
        let mut moved = f.clone();
        moved.networks[0].graph.blocks[1].x += 20.;
        let changes = compare(Some(&base), Some(&project(&moved, &l))).unwrap();
        let c = &changes[0];
        assert_eq!(c.summary(), "Layout");
        assert!(c.accepts(Filter::LayoutOnly, ""));
        assert!(!c.accepts(Filter::Logic, ""));
        assert!(c.accepts(
            Filter::All,
            &f.networks[0].graph.blocks[1].name.to_uppercase()
        ));
        moved.networks[0].graph.blocks[1].binding = "NewSignal".into();
        let mixed = compare(Some(&base), Some(&project(&moved, &l))).unwrap();
        assert!(!mixed[0].accepts(Filter::LayoutOnly, ""));
        assert!(mixed[0].accepts(Filter::Logic, "newsignal"));
        assert!(!mixed[0].accepts(Filter::All, "not-present"));
        let mut described = f.clone();
        described.networks[0].comment = "Read this note".into();
        described.networks[0].graph.blocks[1].comment = "Description".into();
        let descriptions = compare(Some(&base), Some(&project(&described, &l))).unwrap();
        assert!(descriptions[0].accepts(Filter::MetadataOnly, "read description"));
        assert!(!descriptions[0].accepts(Filter::Logic, ""));
        let mut order = f.clone();
        order.networks[0].graph.blocks.swap(0, 1);
        let reordered = compare(Some(&base), Some(&project(&order, &l))).unwrap();
        assert_eq!(reordered[0].details.len(), 1);
        assert_eq!(reordered[0].details[0].path, "block_order");
        assert!(reordered[0].accepts(Filter::OrderStructure, ""));
        assert!(!reordered[0].accepts(Filter::LayoutOnly, ""));
        let added = compare(None, Some(&base)).unwrap();
        assert!(added
            .iter()
            .all(|c| c.accepts(Filter::OrderStructure, "") && !c.accepts(Filter::LayoutOnly, "")));
        let removed = compare(Some(&base), None).unwrap();
        assert!(removed.iter().any(|c| c.accepts(Filter::All, "lamp")));
    }
    #[test]
    fn ld_contact_changes_are_logic_and_network_comments_are_descriptions() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let base = project(&f, &l);
        let mut changed = l.clone();
        changed.rungs[0].branches[0].contacts[0].normally_closed = true;
        let changes = compare(Some(&base), Some(&project(&f, &changed))).unwrap();
        assert!(changes[0].accepts(Filter::Logic, "Enable"));
        assert!(!changes[0].accepts(Filter::MetadataOnly, ""));
        let mut comment = l.clone();
        comment.rungs[0].comment = "Maintenance note".into();
        let changes = compare(Some(&base), Some(&project(&f, &comment))).unwrap();
        assert!(changes[0].accepts(Filter::MetadataOnly, "maintenance"));
    }
    #[test]
    fn filtering_drops_hidden_selection_and_reports_empty_results_without_mutating_snapshots() {
        fn contains(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| contains(s, needle)),
                _ => false,
            }
        }
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let base = project(&f, &l);
        let mut changed = f.clone();
        changed.networks[0].comment = "UniqueReviewNote".into();
        let changes = compare(Some(&base), Some(&project(&changed, &l))).unwrap();
        let ctx = egui::Context::default();
        let output = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.scope_id().with(("diagram-outline", Lang::Fbd));
                ui.data_mut(|d| {
                    d.insert_temp(id.with("query"), "no such content".to_owned());
                    d.insert_temp(id.with("selection"), usize::MAX);
                });
                show(ui, &changes, Lang::Fbd);
            });
        });
        assert!(output
            .shapes
            .iter()
            .any(|s| contains(&s.shape, "No changes match")));
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.scope_id().with(("diagram-outline", Lang::Fbd));
                ui.data_mut(|d| {
                    d.insert_temp(id.with("query"), String::new());
                    d.insert_temp(id.with("selection"), usize::MAX);
                });
                show(ui, &changes, Lang::Fbd);
                assert_eq!(
                    ui.data_mut(|d| d.get_temp::<usize>(id.with("selection"))),
                    Some(0)
                );
            });
        });
        assert_eq!(base, project(&f, &l));
    }
    #[test]
    fn controller_identity_and_friendly_names_survive_duplicate_names_and_renaming() {
        let f = crate::networks::Document::demo();
        let l = crate::ladder::Document::default();
        let mut p: Project = toml::from_str(&project(&f, &l)).unwrap();
        p.devices = vec![
            Device {
                id: 1,
                name: "Same name".into(),
            },
            Device {
                id: 2,
                name: "Same name".into(),
            },
        ];
        p.objects[0].owner = Some(1);
        p.objects[1].owner = Some(2);
        p.objects.push(Object {
            owner: Some(2),
            name: "Diagram".into(),
            language: crate::objects::Language::Fbd,
            fbd: Some(f.clone()),
            ladder: None,
            sfc: None,
        });
        let before = toml::to_string(&p).unwrap();
        p.devices[0].name = "Renamed controller".into();
        let renamed = toml::to_string(&p).unwrap();
        assert!(compare(Some(&before), Some(&renamed)).unwrap().is_empty());
        p.objects[0].fbd.as_mut().unwrap().networks[0].comment = "First change".into();
        p.objects[2].fbd.as_mut().unwrap().networks[0].comment = "Second change".into();
        let changes = compare(Some(&before), Some(&toml::to_string(&p).unwrap())).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].location.owner, Some(1));
        assert_eq!(changes[1].location.owner, Some(2));
        assert_eq!(changes[0].location.scope, "Renamed controller (#1)");
        assert_eq!(changes[1].location.scope, "Same name (#2)");
        assert!(changes[0].accepts(Filter::All, "same name"));
        assert!(changes[0].accepts(Filter::All, "renamed controller"));
        assert!(!changes[1].accepts(Filter::All, "renamed controller"));
        p.objects[0].owner = Some(999);
        assert!(compare(Some(&toml::to_string(&p).unwrap()), None)
            .unwrap_err()
            .contains("missing controller"));
        p.objects[0].owner = Some(1);
        p.devices[1].id = 1;
        assert!(compare(Some(&toml::to_string(&p).unwrap()), None)
            .unwrap_err()
            .contains("controller identity"));
    }
    #[test]
    fn invalid_snapshots_fail_explicitly() {
        assert!(compare(Some("schema_version=99"), None).is_err());
        assert!(compare(Some("not toml"), None).is_err());
    }
    fn ladder_with(names: &[&str]) -> crate::ladder::Document {
        let mut l = crate::ladder::Document::default();
        let template = l.rungs.first().cloned().unwrap_or_default();
        l.rungs = names
            .iter()
            .map(|name| {
                let mut rung = template.clone();
                rung.name = (*name).into();
                rung.output = format!("{name}_Out");
                rung
            })
            .collect();
        l
    }
    #[test]
    fn an_inserted_ld_network_is_the_only_change_and_a_moved_one_is_an_order_change() {
        let f = crate::networks::Document::demo();
        let base = project(&f, &ladder_with(&["Start", "Run", "Stop"]));
        let changes = compare(Some(&base), Some(&project(&f, &ladder_with(&["Start", "Alarm", "Run", "Stop"])))).unwrap();
        assert_eq!(changes.len(), 1, "{:?}", changes.iter().map(|c| &c.label).collect::<Vec<_>>());
        assert_eq!(changes[0].summary(), "Added network");
        assert!(changes[0].label.contains("Alarm"));
        let removed = compare(Some(&base), Some(&project(&f, &ladder_with(&["Start", "Stop"])))).unwrap();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].summary(), "Removed network");
        let moved = compare(Some(&base), Some(&project(&f, &ladder_with(&["Stop", "Start", "Run"])))).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(moved[0].label.contains("Stop"));
        assert_eq!(moved[0].details.len(), 1);
        assert_eq!(moved[0].details[0].path, "network_order");
        assert_eq!((moved[0].details[0].before.as_deref(), moved[0].details[0].after.as_deref()), (Some("3"), Some("1")));
        assert_eq!(moved[0].details[0].category, Category::Order);
    }
    fn sfc_project(chart: &crate::sfc::Chart) -> String {
        toml::to_string(&Project {
            schema_version: 16,
            devices: vec![],
            objects: vec![Object {
                owner: None,
                name: "Sequence".into(),
                language: crate::objects::Language::Sfc,
                fbd: None,
                ladder: None,
                sfc: Some(chart.clone()),
            }],
        })
        .unwrap()
    }
    #[test]
    fn an_sfc_chart_is_compared_step_by_step_and_drawn_in_both_versions() {
        let before = crate::sfc_ui::sample_chart();
        let mut after = before.clone();
        let renamed = after.steps[1].id;
        after.steps[1].name = "Filling".into();
        let transition = after.transitions[0].id;
        after.transitions[0].condition = "Level > 80.0".into();
        let changes = compare(Some(&sfc_project(&before)), Some(&sfc_project(&after))).unwrap();
        assert_eq!(changes.len(), 1);
        let c = &changes[0];
        assert_eq!(c.lang(), Some(Lang::Sfc));
        assert!(c.details.iter().any(|d| d.path == format!("steps[#{renamed}].name") && d.after.as_deref().is_some_and(|v| v.contains("Filling"))));
        assert!(c.details.iter().any(|d| d.path == format!("transitions[#{transition}].condition")));
        let label = element_caption(&format!("steps[#{renamed}]"), c);
        assert!(label.ends_with("Filling"), "{label}");
        // A step dragged elsewhere is a layout change.
        let mut dragged = before.clone();
        dragged.steps[0].offset = Some([40, 0]);
        let layout = compare(Some(&sfc_project(&before)), Some(&sfc_project(&dragged))).unwrap();
        assert!(layout[0].details.iter().all(|d| d.category == Category::Layout), "{:?}", layout[0].details);
        // Both versions are drawn with their steps.
        fn texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.job.text.clone()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut found = Vec::new();
        for _ in 0..2 {
            let output = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &changes, Lang::Sfc));
            });
            found.clear();
            output.shapes.iter().for_each(|s| texts(&s.shape, &mut found));
        }
        assert!(found.iter().any(|t| t == "Filling"), "{found:?}");
        assert!(found.iter().any(|t| t == &before.steps[1].name), "{found:?}");
        assert!(found.iter().any(|t| t.starts_with("Level > 80")), "{found:?}");
    }
    #[test]
    fn a_change_inside_a_macro_step_is_a_change_of_that_macro_step_only() {
        let before = crate::sfc::tests::with_macro();
        let mut after = before.clone();
        let body = after.steps[1].body.as_mut().unwrap();
        body.steps[1].name = "Heating".into();
        body.transitions[1].condition = "Heating.T >= T#2s".into();
        let changes = compare(Some(&sfc_project(&before)), Some(&sfc_project(&after))).unwrap();
        assert_eq!(changes.len(), 1, "{:?}", changes.iter().map(|c| &c.label).collect::<Vec<_>>());
        let c = &changes[0];
        assert!(c.label.ends_with("Macro step Work"), "{}", c.label);
        assert!(c.details.iter().any(|d| d.path == "steps[#2].name"), "{:?}", c.details);
        assert!(c.details.iter().any(|d| d.path == "transitions[#2].condition"));
        // Renaming the macro step keeps its level paired; the top chart has the rename.
        let mut renamed = after.clone();
        renamed.steps[1].name = "Process".into();
        let changes = compare(Some(&sfc_project(&after)), Some(&sfc_project(&renamed))).unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].label.ends_with("Chart"), "{}", changes[0].label);
        // A macro step inside a macro step is a level of its own too.
        let mut nested = before.clone();
        let inner = crate::sfc::tests::with_macro();
        nested.steps[1].body.as_mut().unwrap().steps[1].body = Some(inner.clone());
        let mut deeper = nested.clone();
        deeper.steps[1].body.as_mut().unwrap().steps[1].body.as_mut().unwrap().transitions[0].condition = "Go".into();
        let changes = compare(Some(&sfc_project(&nested)), Some(&sfc_project(&deeper))).unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].label.ends_with("Macro step Work / Heat"), "{}", changes[0].label);
        // With the chart changed too, the chart marks the macro step and leads to the nearest level inside it.
        let mut both = deeper.clone();
        both.steps[0].name = "Begin".into();
        both.steps[1].body.as_mut().unwrap().transitions[0].condition = "Now".into();
        let changes = compare(Some(&sfc_project(&nested)), Some(&sfc_project(&both))).unwrap();
        assert_eq!(changes.len(), 3, "{:?}", changes.iter().map(|c| &c.label).collect::<Vec<_>>());
        let list: Vec<_> = changes.iter().enumerate().collect();
        let top = changes.iter().position(|c| c.label.ends_with("Chart")).unwrap();
        let work = changes.iter().position(|c| c.label.ends_with("Macro step Work")).unwrap();
        let macro_step = both.steps[1].id;
        assert_eq!(macro_changes(&changes[top], &list), BTreeMap::from([(macro_step, work)]));
        let heat = both.steps[1].body.as_ref().unwrap().steps[1].id;
        let inside = changes.iter().position(|c| c.label.ends_with("Work / Heat")).unwrap();
        assert_eq!(macro_changes(&changes[work], &list), BTreeMap::from([(heat, inside)]));
    }
    #[test]
    fn the_mark_on_a_macro_step_opens_the_comparison_of_its_chart() {
        let before = crate::sfc::tests::with_macro();
        let mut after = before.clone();
        after.steps[0].name = "Begin".into();
        after.steps[1].body.as_mut().unwrap().transitions[0].condition = "Now".into();
        let changes = compare(Some(&sfc_project(&before)), Some(&sfc_project(&after))).unwrap();
        let work = changes.iter().position(|c| c.label.ends_with("Macro step Work")).unwrap();
        let ctx = egui::Context::default();
        let frame = |ctx: &egui::Context| {
            let _ = procerion_ui::preview::run(ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &changes, Lang::Sfc));
            });
            ctx.data(|d| d.get_temp::<BTreeMap<u32, usize>>(egui::Id::unique(MACRO_CHANGES))).unwrap_or_default()
        };
        // The chart is shown first and marks the macro step.
        assert_eq!(frame(&ctx), BTreeMap::from([(after.steps[1].id, work)]));
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(MACRO_JUMP), work));
        // Now the macro step's own chart is shown; it has no macro steps of its own to mark.
        assert!(frame(&ctx).is_empty());
        assert!(ctx.data(|d| d.get_temp::<usize>(egui::Id::unique(MACRO_JUMP))).is_none());
    }
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_sfc_and_ld_comparison() {
        // The catalog of Studio first: a lookup from another crate would install only its own.
        let _ = crate::i18n::tr("Chart");
        let folder = crate::ui_preview::folder().expect("PROCERION_UI_PREVIEW");
        let before = crate::sfc_ui::sample_chart();
        let mut after = before.clone();
        after.steps[1].name = "Filling".into();
        after.transitions[0].condition = "Level > 80.0".into();
        after.steps[2].actions.push(crate::sfc::Action { qualifier: crate::sfc::Qualifier::N, target: crate::sfc::Target::Code("Speed := LIMIT(0.0, Setpoint * Gain + Offset, 100.0);".into()), time_ms: 0 });
        let sfc = compare(Some(&sfc_project(&before)), Some(&sfc_project(&after))).unwrap();
        let f = crate::networks::Document::demo();
        let ld = compare(Some(&project(&f, &ladder_with(&["Start", "Run", "Stop"]))), Some(&project(&f, &ladder_with(&["Stop", "Start", "Alarm", "Run"])))).unwrap();
        let outer = crate::sfc::tests::with_macro();
        let mut inner = outer.clone();
        let body = inner.steps[1].body.as_mut().unwrap();
        body.steps[1].name = "Heating".into();
        body.transitions[1].condition = "Heating.T >= T#2s".into();
        let macro_step = compare(Some(&sfc_project(&outer)), Some(&sfc_project(&inner))).unwrap();
        let mut marked = inner.clone();
        marked.steps[0].name = "Begin".into();
        let mark = compare(Some(&sfc_project(&outer)), Some(&sfc_project(&marked))).unwrap();
        let mut moved = f.clone();
        moved.networks[0].graph.blocks[0].x += 48.;
        moved.networks[0].graph.blocks[1].name = "Changed".into();
        let plain = ladder_with(&["Start"]);
        let mut wider = plain.clone();
        let first = wider.rungs[0].branches[0].contacts[0].clone();
        wider.rungs[0].branches[0].contacts = vec![first.clone(), crate::ladder::Contact { variable: "Ready".into(), ..first.clone() }];
        let mut inserted = wider.clone();
        inserted.rungs[0].branches[0].contacts.insert(0, crate::ladder::Contact { variable: "Guard".into(), ..first });
        let contact = compare(Some(&project(&f, &wider)), Some(&project(&f, &inserted))).unwrap();
        let fbd = compare(Some(&project(&f, &ladder_with(&["Start"]))), Some(&project(&moved, &ladder_with(&["Start"])))).unwrap();
        for language in crate::ui_preview::languages() {
            assert!(procerion_i18n::set_code(&language));
            for (name, changes, lang) in [("compare-fbd", &fbd, Lang::Fbd), ("compare-sfc", &sfc, Lang::Sfc), ("compare-sfc-macro", &macro_step, Lang::Sfc), ("compare-sfc-mark", &mark, Lang::Sfc), ("compare-ld", &ld, Lang::Ld), ("compare-ld-contact", &contact, Lang::Ld)] {
                let ctx = egui::Context::default();
                let svg = crate::ui_preview::render(&ctx, egui::vec2(1100., 900.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, changes, lang));
                });
                std::fs::write(folder.join(format!("{name}-{language}.svg")), svg).unwrap();
            }
        }
        procerion_i18n::set_code("en");
    }
}
