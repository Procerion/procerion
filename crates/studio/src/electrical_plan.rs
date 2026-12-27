//! What the import of an electrical design (`plc_runtime_client::electrical::Design`) changes:
//! the modules of the PLC and its couplers, and the variables on their channels
//! (Studio 0.999.349). Nothing here touches the project; `electrical_import` shows the plan
//! and carries it out.
//!
//! The design owns the hardware, the channels and the function texts; the program owns the
//! variable names once a variable exists. Addresses are Procerion's: they follow from the
//! module list, so a variable moves with its module when cards come in before it, whether the
//! design knows the variable or not.
use crate::device_view::{self, bit_offset, Item, MapType, Station};
use crate::i18n::{format, tr};
use crate::io_addresses::{self, Direction, Overrides};
use crate::io_topology::{Coupler, Module};
use plc_runtime_client::electrical::{Card, Channel, Design};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a PLC remembers of its last import, so that the next one shows only what changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// The design tool and the design's name.
    pub source: String,
    #[serde(default)]
    pub project: String,
    /// The design's file seen from the project's folder, with `/` (Studio 0.999.351).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// The design that was taken (`electrical_files::fingerprint`): another one there is news.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub taken: String,
    /// Where the file is on this computer, as long as Studio runs.
    #[serde(skip)]
    pub located: std::path::PathBuf,
    /// Card IDs the user keeps out of the device view.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stations: Vec<LinkedStation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<LinkedCard>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signals: Vec<LinkedSignal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedStation {
    pub id: String,
    /// `local`, `skip` or the coupler's ID.
    pub place: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedCard {
    pub id: String,
    /// The coupler's ID, 0 for the PLC's own modules.
    pub station: u64,
    pub slot: u16,
    pub model: String,
    /// The order number the design had; another one there means another module.
    #[serde(default)]
    pub order: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedSignal {
    pub id: String,
    pub name: String,
    /// The design's text for it that was taken: only another one changes the comment, so a
    /// comment the user wrote stays.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// Where a station of the design goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Skip,
    Local,
    Coupler(u64),
    /// A coupler to add: the label of its offer in the device view's menu.
    New(String),
}

/// One text with variables on fixed addresses: Main or a global variable list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub name: String,
    pub source: String,
}

/// The PLC as it is now.
#[derive(Clone, Debug, Default)]
pub struct Now {
    /// The address of the PLC, to know its own station in a design with several.
    pub host: String,
    pub local: Option<device_view::LocalRack>,
    pub couplers: Vec<Coupler>,
    pub sizes: HashMap<u64, Overrides>,
    /// Main first, then the global variable lists.
    pub texts: Vec<Text>,
    /// Names no new variable may have: the PLC's other objects.
    pub names: Vec<String>,
    pub link: Link,
}

/// What the user chose in the preview.
#[derive(Clone, Debug, Default)]
pub struct Choices {
    /// Per station of the design.
    pub stations: Vec<Option<Destination>>,
    /// Card ID → module; empty leaves the card out.
    pub models: BTreeMap<String, String>,
    /// Card ID → bytes in and out, of a module Studio does not know the size of.
    pub sizes: BTreeMap<String, (u16, u16)>,
    /// Channel ID → the name of a new variable.
    pub names: BTreeMap<String, String>,
    /// Channels whose change is not wanted.
    pub off: BTreeSet<String>,
    /// Modules that came from the design and are gone from it, to take out: (station, slot).
    pub remove: BTreeSet<(u64, u16)>,
}

/// The new list of a rack and where each module comes from.
#[derive(Clone, Debug)]
pub struct Rack {
    pub station: Station,
    /// Shown name: "PLS · 750-8212" or the coupler's.
    pub title: String,
    pub head: String,
    /// A coupler that does not exist yet, with its address area.
    pub added: Option<Coupler>,
    /// The new address of an existing coupler.
    pub endpoint: Option<(String, String)>,
    pub modules: Vec<Module>,
    pub sizes: Overrides,
    /// Per module: its place in the old list, and the card.
    pub rows: Vec<RackRow>,
    /// Modules of the design's last import whose cards are gone: (slot, model, taken out).
    pub gone: Vec<(u16, String, bool)>,
    /// Slots whose module has no known size.
    pub unknown: Vec<u16>,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RackRow {
    pub origin: Option<usize>,
    /// The model before, when the design has another one now.
    pub was: Option<String>,
    pub card: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    New,
    Same,
    /// The variable moves with its channel, from this address.
    Moved(String),
    /// The function text changed, from this comment.
    Comment(String),
    /// Nothing can be done with the channel, and why.
    Problem(String),
}

#[derive(Clone, Debug)]
pub struct Signal {
    pub id: String,
    pub card: String,
    pub description: String,
    /// The address in the design.
    pub design: String,
    pub address: String,
    pub name: String,
    pub kind: &'static str,
    pub comment: String,
    pub state: State,
    /// The design's own name, when the program calls the variable something else.
    pub called: Option<String>,
    /// The existing declaration: (text, line).
    place: Option<(usize, usize)>,
}

impl Signal {
    pub fn changes(&self) -> bool {
        matches!(self.state, State::New | State::Moved(_) | State::Comment(_))
    }
}

/// A variable that gets a new address because its module moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follower {
    pub name: String,
    pub from: String,
    pub to: String,
}

/// A card and the module it becomes.
#[derive(Clone, Debug)]
pub struct CardRow {
    pub id: String,
    pub tag: String,
    pub order: String,
    pub description: String,
    pub channels: usize,
    /// Empty: not in the device view.
    pub model: String,
    /// The design's station.
    pub station: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub destinations: Vec<Destination>,
    pub cards: Vec<CardRow>,
    pub racks: Vec<Rack>,
    pub signals: Vec<Signal>,
    pub followers: Vec<Follower>,
    /// What stops the import.
    pub problems: Vec<String>,
    /// What the user should look at.
    pub warnings: Vec<String>,
    /// Per text: line → (new address, new comment).
    edits: Vec<BTreeMap<usize, Edit>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Edit {
    address: Option<String>,
    comment: Option<String>,
}

/// A variable on a fixed address.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Located {
    text: usize,
    line: usize,
    name: String,
    address: String,
    comment: Option<String>,
}

/// The parts of a line that declares a variable on a fixed address: name, the address with
/// its place in the line, and the comment's place.
struct Parts<'a> {
    name: &'a str,
    address: &'a str,
    at: usize,
    comment: Option<(usize, usize)>,
}

fn parts(line: &str) -> Option<Parts<'_>> {
    let end = [line.find("(*"), line.find("//")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(line.len());
    let code = &line[..end];
    let mut words = code.split_whitespace();
    let name = words.next()?.trim_end_matches(',');
    if !words.next()?.eq_ignore_ascii_case("AT") {
        return None;
    }
    let address = words.next()?;
    let address = address.split([':', ';']).next()?;
    if !address.starts_with('%') || address.contains('*') {
        return None;
    }
    let comment = line.find("(*").and_then(|start| {
        let close = line[start..].find("*)")? + start + 2;
        Some((start, close))
    });
    Some(Parts {
        name,
        address,
        at: code.find(address)?,
        comment,
    })
}

fn located(texts: &[Text]) -> Vec<Located> {
    texts
        .iter()
        .enumerate()
        .flat_map(|(text, t)| {
            t.source
                .lines()
                .enumerate()
                .filter_map(move |(line, code)| {
                    let p = parts(code)?;
                    Some(Located {
                        text,
                        line,
                        name: p.name.to_owned(),
                        address: p.address.to_ascii_uppercase(),
                        comment: p.comment.map(|(a, b)| code[a + 2..b - 2].trim().to_owned()),
                    })
                })
        })
        .collect()
}

fn edited(source: &str, edits: &BTreeMap<usize, Edit>) -> String {
    let mut out = String::with_capacity(source.len() + 64);
    for (number, line) in source.split_inclusive('\n').enumerate() {
        let (Some(edit), Some(p)) = (edits.get(&number), parts(line)) else {
            out.push_str(line);
            continue;
        };
        let mut line_out = line.to_owned();
        // From the back, so the first place stays right.
        if let Some(comment) = &edit.comment {
            let text = if comment.is_empty() {
                String::new()
            } else {
                format!("(* {comment} *)")
            };
            match p.comment {
                Some((start, end)) => line_out.replace_range(start..end, &text),
                None => {
                    let end = line.trim_end_matches(['\r', '\n']).len();
                    line_out.insert_str(end, &format!(" {text}"));
                }
            }
        }
        if let Some(address) = &edit.address {
            line_out.replace_range(p.at..p.at + p.address.len(), address);
        }
        out.push_str(&line_out);
    }
    out
}

/// The number Studio knows a coupler or the PLC's own rack by in a [`Link`].
fn station_id(station: Station) -> u64 {
    match station {
        Station::Local => 0,
        Station::Coupler(id) => id,
    }
}

/// The part of an order or part number that names the module: `WAG.750-430` and
/// `750-430/000-001` are `750-430`, `BEC.EL1008` is `EL1008`. A WAGO module Studio does not
/// know the size of still takes its slot: left out, every address after it would be wrong.
/// None when the part names no module.
pub fn resolve(order: &str) -> Option<String> {
    let order = order.trim();
    if order.is_empty() {
        return None;
    }
    if let Some(article) = io_addresses::article(order) {
        return Some(article);
    }
    let own = order.split_once('.').map_or(order, |(_, rest)| rest);
    [order, own].into_iter().find_map(|text| {
        let catalog = crate::device_catalog::active()?;
        catalog.find(text).map(|e| e.article.clone())
    })
}

/// Whether a coupler of the "+ Enhet …" menu is the station's head.
fn offer_for(order: &str) -> Option<String> {
    let article = resolve(order)?;
    offers()
        .into_iter()
        .find(|(_, coupler)| coupler.description().map_or("750-362", |(_, a)| a) == article)
        .map(|(label, _)| label)
}

/// The couplers with a module bus that can be added: (label, coupler).
pub fn offers() -> Vec<(String, Coupler)> {
    device_view::coupler_offers(0)
        .into_iter()
        .flat_map(|(_, offers)| offers)
        .filter(|o| !o.coupler.bus.is_empty())
        .map(|o| (o.label, o.coupler))
        .collect()
}

fn host(endpoint: &str) -> &str {
    let endpoint = device_view::endpoint_host(endpoint.trim());
    endpoint.rsplit_once(':').map_or(endpoint, |(host, _)| host)
}

fn default_destination(design: &Design, index: usize, now: &Now) -> Destination {
    let station = &design.stations[index];
    if let Some(linked) = now.link.stations.iter().find(|s| s.id == station.id) {
        match linked.place.as_str() {
            "local" => return Destination::Local,
            "skip" => return Destination::Skip,
            id => {
                if let Some(id) = id
                    .parse()
                    .ok()
                    .filter(|id| now.couplers.iter().any(|c| c.id == *id))
                {
                    return Destination::Coupler(id);
                }
            }
        }
    }
    // The PLC's own station: the one with its address, else the first controller.
    let controllers = || {
        design
            .stations
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.remote && !s.name.is_empty())
    };
    let own = controllers()
        .find(|(_, s)| !s.address.is_empty() && host(&s.address) == now.host)
        .or_else(|| controllers().next())
        .map(|(i, _)| i);
    if own == Some(index) || (own.is_none() && station.name.is_empty()) {
        return Destination::Local;
    }
    if !station.remote
        || own.is_some_and(|own| {
            !station.controller.is_empty() && station.controller != design.stations[own].name
        })
    {
        return Destination::Skip;
    }
    if !station.address.is_empty() {
        if let Some(coupler) = now
            .couplers
            .iter()
            .find(|c| host(&c.endpoint) == host(&station.address))
        {
            return Destination::Coupler(coupler.id);
        }
    }
    offer_for(&station.order_number).map_or(Destination::Skip, Destination::New)
}

/// Pairs cards with the modules they already are: `(old place, card)` in rising order.
/// `score` is 2 for a card and module linked by the last import, 1 for a card and a module
/// that could be the same, 0 when they cannot.
fn pair(old: usize, new: usize, score: impl Fn(usize, usize) -> u32) -> Vec<(usize, usize)> {
    let mut best = vec![vec![0u32; new + 1]; old + 1];
    for i in (0..old).rev() {
        for j in (0..new).rev() {
            let s = score(i, j);
            let with = if s > 0 { best[i + 1][j + 1] + s } else { 0 };
            best[i][j] = with.max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let (mut i, mut j, mut pairs) = (0, 0, Vec::new());
    while i < old && j < new {
        let s = score(i, j);
        if s > 0 && best[i][j] == best[i + 1][j + 1] + s {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if best[i][j] == best[i + 1][j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// One module of the new list: from the old one, from a card, or both.
struct Entry<'a> {
    origin: Option<usize>,
    card: Option<&'a CardRow>,
}

/// The new list: the cards in the design's order, and modules the design does not have after
/// the one they stood after.
fn merge<'a>(old: &[Module], cards: &[&'a CardRow], station: u64, link: &Link) -> Vec<Entry<'a>> {
    let linked = |card: &CardRow| {
        link.cards
            .iter()
            .find(|l| l.id == card.id && l.station == station)
            .and_then(|l| {
                old.iter()
                    .position(|m| m.slot == l.slot && same_module(&m.model, &l.model))
            })
    };
    let of_card: Vec<Option<usize>> = cards.iter().map(|c| linked(c)).collect();
    let pairs = pair(old.len(), cards.len(), |i, j| match of_card[j] {
        Some(at) => 2 * u32::from(at == i),
        None => {
            u32::from(!of_card.contains(&Some(i)) && same_module(&old[i].model, &cards[j].model))
        }
    });
    // A card that changed place still is its module.
    let mut origin: Vec<Option<usize>> = vec![None; cards.len()];
    for (i, j) in &pairs {
        origin[*j] = Some(*i);
    }
    for (j, at) in of_card.iter().enumerate() {
        if origin[j].is_none() {
            origin[j] = *at;
        }
    }
    let keep = |range: std::ops::Range<usize>| {
        range
            .filter(|i| !origin.contains(&Some(*i)))
            .map(|i| Entry {
                origin: Some(i),
                card: None,
            })
            .collect::<Vec<_>>()
    };
    let mut out = keep(0..pairs.first().map_or(old.len(), |(i, _)| *i));
    for (j, card) in cards.iter().enumerate() {
        out.push(Entry {
            origin: origin[j],
            card: Some(card),
        });
        if let Some(at) = pairs.iter().position(|(_, c)| *c == j) {
            let end = pairs.get(at + 1).map_or(old.len(), |(i, _)| *i);
            out.extend(keep(pairs[at].0 + 1..end));
        }
    }
    out
}

/// Whether two module texts name the same module: "750-430" and "WAGO 750-430/000-000".
fn same_model(a: &str, b: &str) -> bool {
    a == b || io_addresses::article(a).is_some_and(|a| io_addresses::article(b) == Some(a))
}

/// Whether the card's article can be the module that stands there: the same article, or a
/// digital module read from the bus, which tells its channels but not its article.
fn same_module(there: &str, article: &str) -> bool {
    same_model(there, article) || io_addresses::reported_as(there, article)
}

/// A slot's channels of one direction and kind, in order.
fn channel_items(items: &[Item], slot: u16, input: bool, analog: bool) -> Vec<&Item> {
    let direction = if input {
        Direction::Input
    } else {
        Direction::Output
    };
    items
        .iter()
        .filter(|i| {
            i.slot == slot
                && slot != 0
                && i.direction == direction
                && !i.channel.starts_with("Diag")
        })
        .filter(|i| match i.types.first() {
            Some(MapType::Bool) => !analog,
            Some(MapType::Bytes | MapType::Block) | None => false,
            Some(_) => analog,
        })
        .collect()
}

/// `%IB12` → `%IW6`, when the word starts there.
fn as_word(address: &str) -> Option<String> {
    let area = address.get(1..2)?;
    let byte: usize = address.strip_prefix(&format!("%{area}B"))?.parse().ok()?;
    byte.is_multiple_of(2)
        .then(|| format!("%{area}W{}", byte / 2))
}

/// Old address → new address of everything on the modules that stay.
fn address_map(old: &[Item], new: &[Item], rows: &[RackRow]) -> HashMap<String, String> {
    let slot_of: HashMap<u16, u16> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((r.origin? as u16 + 1, i as u16 + 1)))
        .collect();
    let new_rows: HashMap<(u16, &str, bool), &Item> = new
        .iter()
        .map(|i| {
            (
                (i.slot, i.channel.as_str(), i.direction == Direction::Input),
                i,
            )
        })
        .collect();
    // A module read from the bus calls its channels by number only: what its article calls
    // diagnosis is just another input there.
    let nth = |item: &Item, slot: u16| {
        let same = |a: &Item, slot: u16| a.slot == slot && a.direction == item.direction;
        let at = old
            .iter()
            .filter(|i| same(i, item.slot))
            .position(|i| i.channel == item.channel)?;
        rows[slot as usize - 1]
            .was
            .as_deref()
            .filter(|was| io_addresses::is_reported(was))?;
        new.iter().filter(|i| same(i, slot)).nth(at)
    };
    let mut map = HashMap::new();
    for item in old.iter().filter(|i| i.slot != 0) {
        let target = slot_of
            .get(&item.slot)
            .and_then(|slot| {
                new_rows
                    .get(&(
                        *slot,
                        item.channel.as_str(),
                        item.direction == Direction::Input,
                    ))
                    .copied()
                    .or_else(|| nth(item, *slot))
            })
            .filter(|n| n.bytes == item.bytes);
        if let (Some(from), Some(to)) = (&item.address, target.and_then(|t| t.address.as_ref())) {
            map.insert(from.clone(), to.clone());
            if let (Some(from), Some(to)) = (as_word(from), as_word(to)) {
                map.insert(from, to);
            }
        }
    }
    // A byte of the digital area moves when all its channels move together.
    let mut bytes: BTreeMap<(char, usize), Option<usize>> = BTreeMap::new();
    for (from, to) in old.iter().filter(|i| i.slot != 0).filter_map(|i| {
        let from = i.address.as_ref().filter(|a| a.get(2..3) == Some("X"))?;
        Some((from, map.get(from)))
    }) {
        let (Some(area), Some(bit)) = (from.chars().nth(1), bit_offset(from)) else {
            continue;
        };
        let to = to
            .and_then(|t| bit_offset(t))
            .filter(|t| t % 8 == bit % 8)
            .map(|t| t / 8);
        bytes
            .entry((area, bit / 8))
            .and_modify(|now| {
                if *now != to {
                    *now = None;
                }
            })
            .or_insert(to);
    }
    for ((area, from), to) in &bytes {
        let Some(to) = to else { continue };
        map.entry(format!("%{area}B{from}"))
            .or_insert(format!("%{area}B{to}"));
        let second = bytes.get(&(*area, from + 1));
        if from.is_multiple_of(2)
            && to.is_multiple_of(2)
            && second.is_none_or(|s| *s == Some(to + 1))
        {
            map.entry(format!("%{area}W{}", from / 2))
                .or_insert(format!("%{area}W{}", to / 2));
        }
    }
    map
}

fn comment_for(channel: &Channel, card: &Card) -> String {
    let text = format!("{} ({})", channel.description, card.tag);
    text.trim().replace("*)", "* )").replace("(*", "( *")
}

/// A variable name for a channel: the design's own, else its function text, else the module
/// and channel.
fn name_for(channel: &Channel, fallback: &str) -> String {
    [&channel.name, &channel.description]
        .into_iter()
        .map(|text| crate::recipes::identifier(text))
        .find(|name| !name.is_empty())
        .map(|name| {
            if name.starts_with(|c: char| c.is_ascii_digit()) {
                format!("IO_{name}")
            } else {
                name
            }
        })
        .unwrap_or_else(|| fallback.to_owned())
}

type Span = (String, (u32, u32), (usize, usize), bool);

fn is_keyword(name: &str) -> bool {
    st_language::KEYWORDS
        .iter()
        .chain(st_language::TYPES)
        .any(|k| k.eq_ignore_ascii_case(name))
}

/// The change the design brings with the user's choices.
pub fn plan(design: &Design, now: &Now, choices: &Choices) -> Plan {
    let mut plan = Plan {
        edits: vec![BTreeMap::new(); now.texts.len()],
        ..Default::default()
    };
    plan.destinations = (0..design.stations.len())
        .map(|i| {
            choices
                .stations
                .get(i)
                .cloned()
                .flatten()
                .unwrap_or_else(|| default_destination(design, i, now))
        })
        .collect();
    for (station, s) in design.stations.iter().enumerate() {
        for card in &s.cards {
            let linked = now
                .link
                .cards
                .iter()
                .find(|l| l.id == card.id && l.order == card.order_number);
            let model = choices.models.get(&card.id).cloned().unwrap_or_else(|| {
                if now.link.skipped.contains(&card.id) {
                    String::new()
                } else {
                    linked
                        .map(|l| l.model.clone())
                        .or_else(|| resolve(&card.order_number))
                        .unwrap_or_default()
                }
            });
            plan.cards.push(CardRow {
                id: card.id.clone(),
                tag: card.tag.clone(),
                order: card.order_number.clone(),
                description: card.description.clone(),
                channels: card.channels.len(),
                model,
                station,
            });
        }
    }

    // The racks: several stations of the design may go to the same one.
    let mut targets: Vec<Destination> = Vec::new();
    for destination in &plan.destinations {
        if *destination != Destination::Skip && !targets.contains(destination) {
            targets.push(destination.clone());
        }
    }
    let mut couplers = now.couplers.clone();
    // Per rack: the rows before and after, and the old address area.
    let mut moves: HashMap<String, String> = HashMap::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut slots: HashMap<String, (usize, u16)> = HashMap::new();
    let mut rack_items: Vec<Vec<Item>> = Vec::new();
    for target in targets {
        let members: Vec<usize> = (0..design.stations.len())
            .filter(|i| plan.destinations[*i] == target)
            .collect();
        let first = &design.stations[members[0]];
        let (station, coupler, added) = match &target {
            Destination::Local => (Station::Local, None, None),
            Destination::Coupler(id) => match now.couplers.iter().find(|c| c.id == *id) {
                Some(c) => (Station::Coupler(*id), Some(c.clone()), None),
                None => continue,
            },
            Destination::New(label) => {
                let Some((_, mut coupler)) = offers().into_iter().find(|(l, _)| l == label) else {
                    continue;
                };
                if let Some(name) = coupler_name(&first.name, &couplers) {
                    coupler.name = name;
                }
                let named = coupler.name.clone();
                coupler.endpoint = endpoint(&first.address, &coupler);
                let id = device_view::add_described(&mut couplers, coupler, true);
                let coupler = couplers.last_mut().expect("just added");
                if named.ends_with("_0") {
                    coupler.name = format!("{}{id}", &named[..named.len() - 1]);
                }
                let coupler = coupler.clone();
                (Station::Coupler(id), Some(coupler.clone()), Some(coupler))
            }
            Destination::Skip => continue,
        };
        let id = station_id(station);
        let (mut old, sizes) = match (&coupler, &added) {
            (_, Some(_)) => Default::default(),
            (Some(c), None) => (
                c.modules.clone(),
                now.sizes.get(&id).cloned().unwrap_or_default(),
            ),
            (None, _) => now
                .local
                .as_ref()
                .map(|r| (r.modules.clone(), r.overrides()))
                .unwrap_or_default(),
        };
        old.sort_by_key(|m| m.slot);
        let offsets = coupler
            .as_ref()
            .map_or((0, 0), |c| (c.input_offset, c.output_offset));
        let head = match (&coupler, &now.local) {
            (Some(c), _) => c.description().map_or("750-362", |(_, a)| a).to_owned(),
            (None, Some(rack)) => rack.head.clone(),
            (None, None) => {
                let order = first.order_number.as_str();
                resolve(order)
                    .or_else(|| io_addresses::article(order))
                    .unwrap_or_else(|| "750-8212".into())
            }
        };
        let title = coupler.as_ref().map_or_else(
            || format!("{} · {head}", tr("PLS")),
            |c| format!("{} · {}", c.name, c.product()),
        );
        if coupler.is_some() && added.is_none() && (offsets.0 == 0 || offsets.1 == 0) {
            plan.problems.push(format(
                "{}: give the coupler its own address area in the device view first; it shares the PLC's now.",
                &[&title],
            ));
        }

        let cards: Vec<&CardRow> = members
            .iter()
            .flat_map(|s| plan.cards.iter().filter(move |c| c.station == *s))
            .filter(|c| !c.model.is_empty())
            .collect();
        let mut entries = merge(&old, &cards, id, &now.link);
        let mut gone = Vec::new();
        entries.retain(|e| {
            let (Some(i), None) = (e.origin, e.card) else {
                return true;
            };
            let from_design = now.link.cards.iter().any(|l| {
                l.station == id && l.slot == old[i].slot && same_module(&old[i].model, &l.model)
            });
            let take = from_design && choices.remove.contains(&(id, old[i].slot));
            if from_design {
                gone.push((old[i].slot, old[i].model.clone(), take));
            }
            !take
        });
        let mut modules = Vec::new();
        let mut rows = Vec::new();
        let mut new_sizes = Overrides::new();
        for (index, entry) in entries.iter().enumerate() {
            let slot = index as u16 + 1;
            let before = entry.origin.map(|i| &old[i]);
            let was = before
                .filter(|m| entry.card.is_some_and(|c| !same_model(&m.model, &c.model)))
                .map(|m| m.model.clone());
            let model = entry.card.map(|c| c.model.clone()).unwrap_or_default();
            let mut module = match before.filter(|_| was.is_none()) {
                Some(same) => same.clone(),
                None => device_view::module(slot, &model),
            };
            module.slot = slot;
            if let Some(size) = before
                .filter(|_| was.is_none())
                .and_then(|m| sizes.get(&m.slot))
            {
                new_sizes.insert(slot, *size);
            }
            if let Some(size) = entry.card.and_then(|c| choices.sizes.get(&c.id)) {
                new_sizes.insert(slot, *size);
            }
            modules.push(module);
            rows.push(RackRow {
                origin: entry.origin,
                was,
                card: entry.card.map(|c| c.tag.clone()),
            });
        }
        if modules.len() > 250 {
            plan.problems
                .push(format("{}: a rack has at most 250 modules.", &[&title]));
            modules.truncate(250);
            rows.truncate(250);
        }
        for (index, entry) in entries.iter().enumerate() {
            if let Some(card) = entry.card {
                slots.insert(card.id.clone(), (plan.racks.len(), index as u16 + 1));
            }
        }
        let packing = device_view::packing(coupler.as_ref());
        // The rows before, with the slots counted from 1 as `origin` is.
        let mut numbered = old.clone();
        device_view::renumber(&mut numbered);
        let old_sizes: Overrides = old
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((i as u16 + 1, *sizes.get(&m.slot)?)))
            .collect();
        let (old_layout, old_items) = device_view::items_at_packed(
            packing.as_deref(),
            &numbered,
            &old_sizes,
            offsets.0,
            offsets.1,
        );
        let (layout, items) = device_view::items_at_packed(
            packing.as_deref(),
            &modules,
            &new_sizes,
            offsets.0,
            offsets.1,
        );
        for (slot, model) in &layout.unknown {
            plan.warnings.push(format(
                "{}: Studio does not know the size of {} in slot {}, so channels after it get no address. Enter its bytes in the list of cards.",
                &[&title, model, &slot.to_string()],
            ));
        }
        let out: Vec<&str> = members
            .iter()
            .flat_map(|s| plan.cards.iter().filter(move |c| c.station == *s))
            .filter(|c| c.model.is_empty())
            .map(|c| c.tag.as_str())
            .collect();
        if !out.is_empty() && !modules.is_empty() {
            plan.warnings.push(format(
                "{}: left out: {}. If they are on the bus, the addresses of the channels are wrong: choose their modules.",
                &[&title, &out.join(", ")],
            ));
        }
        let changed =
            modules != old || added.is_some() || (now.local.is_none() && station == Station::Local);
        moves.extend(address_map(&old_items, &items, &rows));
        spans.push((
            title.clone(),
            offsets,
            device_view::image_bytes(&old_layout),
            modules != old,
        ));
        let endpoint = coupler.as_ref().filter(|_| added.is_none()).and_then(|c| {
            let wanted = endpoint(&first.address, c);
            (!wanted.is_empty() && host(&wanted) != host(&c.endpoint))
                .then(|| (c.endpoint.clone(), wanted))
        });
        rack_items.push(items);
        plan.racks.push(Rack {
            station,
            title,
            head,
            added,
            endpoint,
            modules,
            sizes: new_sizes,
            rows,
            gone,
            unknown: layout.unknown.iter().map(|(slot, _)| *slot).collect(),
            changed,
        });
    }

    // The variables: first where the ones there are go with their modules.
    let mut declared = located(&now.texts);
    let mut stranded: Vec<String> = Vec::new();
    for variable in &mut declared {
        if let Some(to) = moves.get(&variable.address) {
            if *to != variable.address {
                plan.edits[variable.text]
                    .entry(variable.line)
                    .or_default()
                    .address = Some(to.clone());
                plan.followers.push(Follower {
                    name: variable.name.clone(),
                    from: variable.address.clone(),
                    to: to.clone(),
                });
                variable.address = to.clone();
            }
            continue;
        }
        let Some(byte) = bit_offset(&variable.address).map(|b| b / 8) else {
            continue;
        };
        let input = variable.address.starts_with("%I");
        if !input && !variable.address.starts_with("%Q") {
            continue;
        }
        for (_, offsets, span, changed) in &spans {
            let (offset, size) = if input {
                (offsets.0, span.0)
            } else {
                (offsets.1, span.1)
            };
            if *changed && byte >= offset as usize && byte < offset as usize + size {
                stranded.push(format!("{} ({})", variable.name, variable.address));
            }
        }
    }
    if !stranded.is_empty() {
        plan.problems.push(format(
            "These variables lose their channel, because its module goes out, changes or splits their byte: {}. Move or remove them first.",
            &[&stranded.join(", ")],
        ));
    }

    let mut taken: Vec<String> = now.names.clone();
    for text in &now.texts {
        taken.extend(crate::knx_setup::declared_names(&text.source));
    }
    let mut used: HashMap<String, String> = HashMap::new();
    let mut signals: Vec<Signal> = Vec::new();
    for (row, card) in plan
        .cards
        .iter()
        .zip(design.stations.iter().flat_map(|s| &s.cards))
    {
        let Some((rack, slot)) = slots.get(&row.id).copied() else {
            continue;
        };
        for channel in &card.channels {
            let rows = channel_items(&rack_items[rack], slot, channel.input, channel.analog);
            let item = channel.index.and_then(|i| rows.get(i as usize).copied());
            let kind = item.map_or("", |item| {
                let wanted = match channel.data_type.to_ascii_uppercase().as_str() {
                    "WORD" => MapType::Word,
                    "UINT" => MapType::Uint,
                    _ => MapType::Int,
                };
                item.types
                    .iter()
                    .find(|t| **t == wanted)
                    .or(item.types.first())
                    .map_or("", |t| t.label())
            });
            let mut signal = Signal {
                id: channel.id.clone(),
                card: card.tag.clone(),
                description: channel.description.clone(),
                design: channel.address.clone(),
                address: item.and_then(|i| i.address.clone()).unwrap_or_default(),
                name: String::new(),
                kind,
                comment: comment_for(channel, card),
                state: State::New,
                called: None,
                place: None,
            };
            let problem = if channel.index.is_none() {
                Some(tr("The design does not say which channel of the card this is.").to_owned())
            } else if item.is_none() {
                Some(format("{} has no such channel.", &[&row.model]))
            } else if signal.address.is_empty() {
                Some(tr("No address: a module of unknown size comes first.").to_owned())
            } else {
                used.get(&signal.address)
                    .map(|other| format("The design has the same channel twice: {}.", &[other]))
            };
            if let Some(problem) = problem {
                signal.state = State::Problem(problem);
            } else {
                used.insert(
                    signal.address.clone(),
                    format!("{} {}", card.tag, channel.description),
                );
            }
            signals.push(signal);
        }
    }
    let linked = |id: &str| now.link.signals.iter().find(|s| s.id == id);
    let new_text = |signal: &Signal, variable: &Located| {
        variable.comment.as_deref() != Some(signal.comment.as_str())
            && linked(&signal.id).map_or(variable.comment.is_none(), |l| l.text != signal.comment)
    };
    let designed: BTreeMap<&str, &Channel> = design
        .stations
        .iter()
        .flat_map(|s| &s.cards)
        .flat_map(|c| &c.channels)
        .map(|c| (c.id.as_str(), c))
        .collect();
    // Which variable each channel is: the one of the last import, else the one on its address.
    let mut owner: Vec<Option<usize>> = signals
        .iter()
        .map(|s| {
            let link = linked(&s.id).filter(|_| !matches!(s.state, State::Problem(_)))?;
            declared
                .iter()
                .position(|d| d.name.eq_ignore_ascii_case(&link.name))
        })
        .collect();
    for (index, signal) in signals.iter().enumerate() {
        if owner[index].is_none() && !matches!(signal.state, State::Problem(_)) {
            let at = declared.iter().position(|d| d.address == signal.address);
            owner[index] = at.filter(|at| !owner.contains(&Some(*at)));
        }
    }
    for (index, signal) in signals.iter_mut().enumerate() {
        if matches!(signal.state, State::Problem(_)) {
            continue;
        }
        let channel = designed[signal.id.as_str()];
        if let Some(at) = owner[index] {
            let variable = &declared[at];
            signal.name = variable.name.clone();
            signal.place = Some((variable.text, variable.line));
            let own = crate::recipes::identifier(&channel.name);
            signal.called =
                (!own.is_empty() && !own.eq_ignore_ascii_case(&signal.name)).then_some(own);
            signal.state = if variable.address != signal.address {
                // A channel that another variable of the user's own holds is not taken.
                match declared
                    .iter()
                    .enumerate()
                    .find(|(i, d)| d.address == signal.address && !owner.contains(&Some(*i)))
                {
                    Some((_, other)) => {
                        State::Problem(format("{} is on the address already.", &[&other.name]))
                    }
                    None => State::Moved(variable.address.clone()),
                }
            } else if new_text(signal, variable) {
                State::Comment(variable.comment.clone().unwrap_or_default())
            } else {
                State::Same
            };
            continue;
        }
        let name = match choices.names.get(&signal.id) {
            Some(name) => name.trim().to_owned(),
            None => {
                let fallback = format!(
                    "{}_{}",
                    if signal.kind == "BOOL" { "IO" } else { "AIO" },
                    signal.id.replace(':', "_")
                );
                let mut name = name_for(channel, &fallback);
                if is_keyword(&name) {
                    name.push_str("_IO");
                }
                crate::template_import::free_name(&name, &taken)
            }
        };
        let check = if is_keyword(&name) {
            Err(tr("The name is a word of the ST language."))
        } else {
            crate::add_device::valid_name(&name, &taken)
        };
        if !choices.off.contains(&signal.id) {
            if let Err(error) = check {
                plan.problems.push(format!("{name}: {error}"));
            }
            taken.push(name.clone());
        }
        signal.name = name;
    }
    for signal in signals
        .iter()
        .filter(|s| s.changes() && !choices.off.contains(&s.id))
    {
        let Some((text, line)) = signal.place else {
            continue;
        };
        let edit = plan.edits[text].entry(line).or_default();
        if matches!(signal.state, State::Moved(_)) {
            edit.address = Some(signal.address.clone());
        }
        let variable = declared.iter().find(|d| (d.text, d.line) == (text, line));
        edit.comment = variable
            .filter(|v| new_text(signal, v))
            .map(|_| signal.comment.clone());
    }
    let left: Vec<&str> = now
        .link
        .signals
        .iter()
        .filter(|s| {
            !designed.contains_key(s.id.as_str())
                && declared
                    .iter()
                    .any(|d| d.name.eq_ignore_ascii_case(&s.name))
        })
        .map(|s| s.name.as_str())
        .collect();
    if !left.is_empty() {
        plan.warnings.push(format(
            "No longer in the design: {}. The variables stay in the program.",
            &[&left.join(", ")],
        ));
    }
    plan.signals = signals;
    plan
}

/// The coupler's name from the station's, when that is a free name.
fn coupler_name(station: &str, couplers: &[Coupler]) -> Option<String> {
    let name = crate::recipes::identifier(station);
    let name = if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("IO_{name}")
    } else {
        name
    };
    (!name.is_empty() && !couplers.iter().any(|c| c.name.eq_ignore_ascii_case(&name)))
        .then_some(name)
}

/// The coupler's endpoint from the design's address: an IP address, with the Modbus port
/// for a Modbus coupler. Empty when it is none, or the coupler is not reached by one.
fn endpoint(address: &str, coupler: &Coupler) -> String {
    let address = address.trim();
    let ip = address.split('/').next().unwrap_or_default();
    let with_port = ip.parse::<std::net::SocketAddr>().is_ok();
    if !coupler.is_ip_device() || !(with_port || ip.parse::<std::net::Ipv4Addr>().is_ok()) {
        return String::new();
    }
    if with_port || !coupler.is_modbus() {
        ip.to_owned()
    } else {
        format!("{ip}:502")
    }
}

/// How much the plan changes, for the button: modules and variables.
pub fn counts(plan: &Plan, choices: &Choices) -> (usize, usize) {
    let modules = plan
        .racks
        .iter()
        .map(|r| {
            r.rows
                .iter()
                .filter(|m| m.origin.is_none() || m.was.is_some())
                .count()
                + r.gone.iter().filter(|g| g.2).count()
        })
        .sum();
    let variables = plan
        .signals
        .iter()
        .filter(|s| s.changes() && !choices.off.contains(&s.id))
        .count();
    (modules, variables)
}

/// Whether there is something to import.
pub fn changes(plan: &Plan, choices: &Choices) -> bool {
    let (modules, variables) = counts(plan, choices);
    modules + variables > 0
        || !plan.followers.is_empty()
        || plan.racks.iter().any(|r| r.changed || r.endpoint.is_some())
}

/// The PLC after the import.
#[derive(Clone, Debug, Default)]
pub struct After {
    pub local: Option<device_view::LocalRack>,
    pub couplers: Vec<Coupler>,
    pub sizes: HashMap<u64, Overrides>,
    pub texts: Vec<Text>,
    pub link: Link,
}

/// Carries the plan out on a copy of the PLC. New variables go into the text named `target`
/// (Main, or a global variable list, made when it does not exist).
pub fn apply(
    design: &Design,
    now: &Now,
    choices: &Choices,
    plan: &Plan,
    target: &str,
) -> Result<After, String> {
    if let Some(problem) = plan.problems.first() {
        return Err(problem.clone());
    }
    let mut after = After {
        local: now.local.clone(),
        couplers: now.couplers.clone(),
        sizes: now.sizes.clone(),
        texts: now.texts.clone(),
        link: Link {
            source: design.source.clone(),
            project: design.project.clone(),
            ..Default::default()
        },
    };
    for rack in &plan.racks {
        match rack.station {
            Station::Local => {
                after.local = Some(device_view::LocalRack {
                    head: rack.head.clone(),
                    modules: rack.modules.clone(),
                    sizes: device_view::sizes_of(&rack.sizes),
                });
            }
            Station::Coupler(id) => {
                if let Some(added) = &rack.added {
                    after.couplers.push(added.clone());
                }
                if let Some(coupler) = after.couplers.iter_mut().find(|c| c.id == id) {
                    coupler.modules = rack.modules.clone();
                    if let Some((_, to)) = &rack.endpoint {
                        coupler.endpoint = to.clone();
                    }
                }
                if rack.sizes.is_empty() {
                    after.sizes.remove(&id);
                } else {
                    after.sizes.insert(id, rack.sizes.clone());
                }
            }
        }
    }
    for (text, edits) in after.texts.iter_mut().zip(&plan.edits) {
        if !edits.is_empty() {
            text.source = edited(&text.source, edits);
        }
    }
    let wanted = |s: &&Signal| !choices.off.contains(&s.id);
    let declarations: Vec<(String, String)> = plan
        .signals
        .iter()
        .filter(|s| s.state == State::New)
        .filter(wanted)
        .map(|s| {
            (
                s.name.clone(),
                format!(
                    "{} AT {} : {}; (* {} *)",
                    s.name, s.address, s.kind, s.comment
                ),
            )
        })
        .collect();
    if !declarations.is_empty() {
        let at = after
            .texts
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(target));
        match at {
            Some(0) => {
                if let Some((text, _)) =
                    crate::knx_setup::insert_into_main(&after.texts[0].source, &declarations)?
                {
                    after.texts[0].source = text;
                }
            }
            Some(at) => {
                if let Some(text) =
                    device_view::insert_into_gvl(&after.texts[at].source, &declarations)
                {
                    after.texts[at].source = text;
                }
            }
            None => {
                crate::add_device::valid_name(target, &now.names)
                    .map_err(|e| format!("{target}: {e}"))?;
                let source = device_view::insert_into_gvl("VAR_GLOBAL\nEND_VAR\n", &declarations)
                    .unwrap_or_default();
                after.texts.push(Text {
                    name: target.to_owned(),
                    source,
                });
            }
        }
    }
    // What the next import compares with.
    for (index, station) in design.stations.iter().enumerate() {
        let place = match &plan.destinations[index] {
            Destination::Skip => "skip".to_owned(),
            Destination::Local => "local".to_owned(),
            Destination::Coupler(id) => id.to_string(),
            Destination::New(_) => plan
                .racks
                .iter()
                .filter(|r| r.added.is_some())
                .find(|r| {
                    plan.cards.iter().any(|c| {
                        c.station == index && r.rows.iter().any(|m| m.card.as_ref() == Some(&c.tag))
                    })
                })
                .map_or_else(|| "skip".to_owned(), |r| station_id(r.station).to_string()),
        };
        after.link.stations.push(LinkedStation {
            id: station.id.clone(),
            place,
        });
    }
    for rack in &plan.racks {
        for (row, module) in rack.rows.iter().zip(&rack.modules) {
            let Some(card) = row
                .card
                .as_ref()
                .and_then(|tag| plan.cards.iter().find(|c| c.tag == *tag))
            else {
                continue;
            };
            after.link.cards.push(LinkedCard {
                id: card.id.clone(),
                station: station_id(rack.station),
                slot: module.slot,
                model: module.model.clone(),
                order: card.order.clone(),
            });
        }
        // A module left although its card is gone stays known, to be offered for removal again.
        for (row, module) in rack
            .rows
            .iter()
            .zip(&rack.modules)
            .filter(|(r, _)| r.card.is_none())
        {
            let known = row.origin.and_then(|_| {
                let (slot, ..) = rack
                    .gone
                    .iter()
                    .find(|(_, model, taken)| !taken && *model == module.model)?;
                now.link
                    .cards
                    .iter()
                    .find(|l| l.station == station_id(rack.station) && l.slot == *slot)
            });
            if let Some(known) = known.filter(|k| !after.link.cards.iter().any(|c| c.id == k.id)) {
                after.link.cards.push(LinkedCard {
                    slot: module.slot,
                    ..known.clone()
                });
            }
        }
    }
    after.link.skipped = plan
        .cards
        .iter()
        .filter(|c| c.model.is_empty() && plan.destinations[c.station] != Destination::Skip)
        .map(|c| c.id.clone())
        .collect();
    after.link.signals = plan
        .signals
        .iter()
        .filter_map(|s| {
            let known = now.link.signals.iter().find(|l| l.id == s.id);
            let off = choices.off.contains(&s.id);
            match s.state {
                // Its variable is still the channel's when the problem is solved.
                State::Problem(_) => known.cloned(),
                State::New if off => None,
                // Not taken: offered again next time.
                State::Moved(_) | State::Comment(_) if off => Some(LinkedSignal {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    text: known.map(|l| l.text.clone()).unwrap_or_default(),
                }),
                _ => Some(LinkedSignal {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    text: s.comment.clone(),
                }),
            }
        })
        .collect();
    Ok(after)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use plc_runtime_client::electrical::Station as Drawn;

    pub(crate) fn channel(
        id: &str,
        input: bool,
        analog: bool,
        index: u16,
        description: &str,
    ) -> Channel {
        Channel {
            id: id.into(),
            input,
            analog,
            index: Some(index),
            address: format!("{}{index}", if input { "I" } else { "Q" }),
            data_type: if analog { "Int" } else { "Bool" }.into(),
            description: description.into(),
            ..Default::default()
        }
    }

    pub(crate) fn card(tag: &str, order: &str, channels: Vec<Channel>) -> Card {
        Card {
            id: tag.into(),
            tag: tag.into(),
            order_number: order.into(),
            description: String::new(),
            channels,
        }
    }

    pub(crate) fn design() -> Design {
        Design {
            format: 1,
            source: "OpenECraft".into(),
            project: "Pumps".into(),
            notes: Vec::new(),
            stations: vec![Drawn {
                id: "PLC1".into(),
                name: "PLC1".into(),
                order_number: "WAG.750-8212".into(),
                cards: vec![
                    card(
                        "-A1",
                        "WAG.750-430",
                        vec![
                            channel("11", true, false, 0, "Pump 1 ready"),
                            channel("12", true, false, 3, "Pump 1 fault"),
                        ],
                    ),
                    card(
                        "-A2",
                        "750-530",
                        vec![channel("21", false, false, 1, "Pump 1 on")],
                    ),
                    card(
                        "-A3",
                        "750-455",
                        vec![channel("31", true, true, 2, "Line pressure")],
                    ),
                ],
                ..Default::default()
            }],
        }
    }

    pub(crate) fn empty() -> Now {
        Now {
            texts: vec![Text {
                name: "Main".into(),
                source: "PROGRAM Main\nVAR\n    Counter : INT;\nEND_VAR\nEND_PROGRAM\n".into(),
            }],
            ..Default::default()
        }
    }

    fn next(now: &Now, after: After) -> Now {
        Now {
            local: after.local,
            couplers: after.couplers,
            sizes: after.sizes,
            texts: after.texts,
            link: after.link,
            ..now.clone()
        }
    }

    fn import(design: &Design, now: &Now, choices: &Choices) -> Now {
        let made = plan(design, now, choices);
        assert_eq!(made.problems, Vec::<String>::new());
        next(now, apply(design, now, choices, &made, "Main").unwrap())
    }

    fn changed(plan: &Plan) -> Vec<(&str, &State)> {
        plan.signals
            .iter()
            .filter(|s| s.state != State::Same)
            .map(|s| (s.name.as_str(), &s.state))
            .collect()
    }

    #[test]
    fn a_design_becomes_modules_and_variables_and_the_same_design_changes_nothing() {
        let (design, now) = (design(), empty());
        let first = import(&design, &now, &Choices::default());
        let rack = first.local.as_ref().unwrap();
        assert_eq!(rack.head, "750-8212");
        assert_eq!(
            rack.modules
                .iter()
                .map(|m| (m.slot, m.model.as_str()))
                .collect::<Vec<_>>(),
            [(1, "750-430"), (2, "750-530"), (3, "750-455")]
        );
        // The analog words come first in the K-bus image: four channels, 8 bytes.
        let main = &first.texts[0].source;
        for line in [
            "Pump_1_ready AT %IX8.0 : BOOL; (* Pump 1 ready (-A1) *)",
            "Pump_1_fault AT %IX8.3 : BOOL; (* Pump 1 fault (-A1) *)",
            "Pump_1_on AT %QX0.1 : BOOL; (* Pump 1 on (-A2) *)",
            "Line_pressure AT %IW2 : INT; (* Line pressure (-A3) *)",
        ] {
            assert!(main.contains(line), "{main}");
        }
        let again = plan(&design, &first, &Choices::default());
        assert!(!changes(&again, &Choices::default()), "{again:?}");
        assert!(again.signals.iter().all(|s| s.state == State::Same));
    }

    #[test]
    fn a_new_card_moves_every_variable_behind_it_also_those_the_design_does_not_know() {
        let mut design = design();
        let mut now = import(&design, &empty(), &Choices::default());
        // The user's own variable on a free channel, and the output byte as a whole.
        now.texts[0].source = now.texts[0].source.replace(
            "    Counter : INT;\n",
            "    Counter : INT;\n    Mine AT %IX8.7 : BOOL; // spare\n    AllOut AT %QB0 : BYTE;\n",
        );
        design.stations[0].cards.insert(
            0,
            card("-A0", "750-466", vec![channel("1", true, true, 0, "Level")]),
        );
        design.stations[0].cards.insert(
            2,
            card(
                "-A1b",
                "750-430",
                vec![channel("2", true, false, 0, "Door")],
            ),
        );
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(made.problems, Vec::<String>::new());
        assert_eq!(
            made.racks[0]
                .rows
                .iter()
                .map(|r| r.origin)
                .collect::<Vec<_>>(),
            [None, Some(0), None, Some(1), Some(2)]
        );
        let after = next(
            &now,
            apply(&design, &now, &Choices::default(), &made, "Main").unwrap(),
        );
        let main = &after.texts[0].source;
        for line in [
            "Pump_1_ready AT %IX12.0 : BOOL;",
            "Mine AT %IX12.7 : BOOL; // spare",
            "Line_pressure AT %IW4 : INT;",
            "AllOut AT %QB0 : BYTE;",
            "Level AT %IW0 : INT;",
            "Door AT %IX13.0 : BOOL;",
        ] {
            assert!(main.contains(line), "{line}\n{main}");
        }
        assert_eq!(changed(&plan(&design, &after, &Choices::default())), []);
    }

    #[test]
    fn a_channel_moved_in_the_design_moves_its_variable_and_a_new_text_changes_the_comment() {
        let mut design = design();
        let mut now = import(&design, &empty(), &Choices::default());
        // The program has its own name for the variable: it stays.
        now.texts[0].source = now.texts[0].source.replace("Pump_1_fault AT", "P1Fault AT");
        now.link
            .signals
            .iter_mut()
            .find(|s| s.id == "12")
            .unwrap()
            .name = "P1Fault".into();
        design.stations[0].cards[0].channels[1].index = Some(5);
        design.stations[0].cards[1].channels[0].description = "Pump 1 run".into();
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(
            changed(&made),
            [
                ("P1Fault", &State::Moved("%IX8.3".into())),
                ("Pump_1_on", &State::Comment("Pump 1 on (-A2)".into()))
            ]
        );
        // Two channels that change place at the same time are no clash.
        let mut swapped = design.clone();
        swapped.stations[0].cards[0].channels[0].index = Some(3);
        swapped.stations[0].cards[0].channels[1].index = Some(0);
        assert_eq!(changed(&plan(&swapped, &now, &Choices::default())).len(), 3);
        let after = import(&design, &now, &Choices::default());
        let main = &after.texts[0].source;
        assert!(
            main.contains("P1Fault AT %IX8.5 : BOOL; (* Pump 1 fault (-A1) *)"),
            "{main}"
        );
        assert!(
            main.contains("Pump_1_on AT %QX0.1 : BOOL; (* Pump 1 run (-A2) *)"),
            "{main}"
        );
        // Left out: the next import offers it again.
        let off = Choices {
            off: ["12".to_owned()].into(),
            ..Default::default()
        };
        let left = import(&design, &now, &off);
        assert!(left.texts[0].source.contains("P1Fault AT %IX8.3"));
        assert_eq!(changed(&plan(&design, &left, &Choices::default())).len(), 1);
    }

    #[test]
    fn a_module_read_from_the_bus_becomes_the_article_of_its_card() {
        let design = design();
        let mut now = empty();
        now.local = Some(device_view::LocalRack {
            head: "750-8212".into(),
            modules: ["DI 8 (0x8801)", "DO 8 (0x8802)", "750-455"]
                .iter()
                .enumerate()
                .map(|(i, m)| device_view::module(i as u16 + 1, m))
                .collect(),
            sizes: Vec::new(),
        });
        now.texts.push(Text {
            name: "GVL_IO".into(),
            source: "VAR_GLOBAL\n    S1_DI1 AT %IX8.0 : BOOL;\nEND_VAR\n".into(),
        });
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(made.followers.len(), 0);
        let after = apply(&design, &now, &Choices::default(), &made, "GVL_IO").unwrap();
        let models: Vec<_> = after
            .local
            .as_ref()
            .unwrap()
            .modules
            .iter()
            .map(|m| m.model.as_str())
            .collect();
        assert_eq!(models, ["750-430", "750-530", "750-455"]);
        assert!(
            after.texts[1].source.contains("S1_DI1 AT %IX8.0 : BOOL;"),
            "{}",
            after.texts[1].source
        );

        // The diagnosis inputs of an output module keep their addresses.
        let old = [device_view::module(1, "DI/DO 2 (0x8203)")];
        let new = [device_view::module(1, "750-508")];
        let items = |m: &[Module]| device_view::items_at_packed(None, m, &Overrides::new(), 0, 0).1;
        let row = RackRow {
            origin: Some(0),
            was: Some(old[0].model.clone()),
            card: None,
        };
        assert!(same_module(&old[0].model, "750-508"));
        let map = address_map(&items(&old), &items(&new), &[row]);
        assert_eq!(
            map.get("%IX0.1").map(String::as_str),
            Some("%IX0.1"),
            "{map:?}"
        );
        assert!(!same_module("DI 4 (0x8401)", "750-430"));
    }

    #[test]
    fn variables_already_on_a_channel_are_taken_as_they_are() {
        let design = design();
        let mut now = empty();
        now.local = Some(device_view::LocalRack {
            head: "750-8212".into(),
            modules: ["750-430", "750-530", "750-455"]
                .iter()
                .enumerate()
                .map(|(i, m)| device_view::module(i as u16 + 1, m))
                .collect(),
            sizes: Vec::new(),
        });
        now.texts.push(Text {
            name: "GVL_IO".into(),
            source: "VAR_GLOBAL\n    Ready AT %IX8.0 : BOOL; (* mine *)\nEND_VAR\n".into(),
        });
        let made = plan(&design, &now, &Choices::default());
        assert!(!made.racks[0].changed);
        assert_eq!(
            (made.signals[0].name.as_str(), &made.signals[0].state),
            ("Ready", &State::Same)
        );
        let after = apply(&design, &now, &Choices::default(), &made, "GVL_IO").unwrap();
        assert!(after.texts[1]
            .source
            .contains("Ready AT %IX8.0 : BOOL; (* mine *)"));
        assert!(after.texts[1]
            .source
            .contains("Line_pressure AT %IW2 : INT;"));
        assert_eq!(after.texts[0], now.texts[0]);
        assert!(after.link.signals.iter().any(|s| s.name == "Ready"));
        // The user's comment stays until the design has another text.
        let after = next(&now, after);
        assert_eq!(changed(&plan(&design, &after, &Choices::default())), []);
        let mut other = design.clone();
        other.stations[0].cards[0].channels[0].description = "Pump 1 available".into();
        assert_eq!(
            changed(&plan(&other, &after, &Choices::default())),
            [("Ready", &State::Comment("mine".into()))]
        );
        // A variable without a comment gets the design's text.
        now.texts[1].source = now.texts[1].source.replace(" (* mine *)", "");
        assert_eq!(
            plan(&design, &now, &Choices::default()).signals[0].state,
            State::Comment(String::new())
        );
    }

    #[test]
    fn a_card_gone_from_the_design_goes_only_when_the_user_says_so_and_nothing_uses_it() {
        let mut design = design();
        let now = import(&design, &empty(), &Choices::default());
        design.stations[0].cards.remove(1);
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(made.racks[0].gone, [(2, "750-530".to_owned(), false)]);
        assert!(!changes(&made, &Choices::default()));
        assert!(made.warnings[0].contains("Pump_1_on"));
        let remove = Choices {
            remove: [(0, 2)].into(),
            ..Default::default()
        };
        let refused = plan(&design, &now, &remove);
        assert!(
            refused.problems[0].contains("Pump_1_on (%QX0.1)"),
            "{:?}",
            refused.problems
        );
        let mut without = now.clone();
        without.texts[0].source = without.texts[0]
            .source
            .lines()
            .filter(|l| !l.contains("Pump_1_on"))
            .map(|l| format!("{l}\n"))
            .collect();
        let after = import(&design, &without, &remove);
        assert_eq!(
            after
                .local
                .unwrap()
                .modules
                .iter()
                .map(|m| m.model.as_str())
                .collect::<Vec<_>>(),
            ["750-430", "750-455"]
        );
    }

    #[test]
    fn cards_studio_does_not_know_wait_for_the_users_choice() {
        let mut design = design();
        design.stations[0].cards[0].order_number = "GEN.PLC-DI16".into();
        design.stations[0].cards[1]
            .channels
            .push(channel("29", false, false, 12, "Too far"));
        design.stations[0].cards[1].channels.push(Channel {
            index: None,
            ..channel("28", false, false, 0, "Somewhere")
        });
        let now = empty();
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(made.cards[0].model, "");
        assert!(!made.signals.iter().any(|s| s.card == "-A1"));
        let problems: Vec<_> = made
            .signals
            .iter()
            .filter(|s| matches!(s.state, State::Problem(_)))
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(problems, ["29", "28"]);
        let choices = Choices {
            models: [("-A1".to_owned(), "750-1405".to_owned())].into(),
            ..Default::default()
        };
        let after = import(&design, &now, &choices);
        assert_eq!(after.local.as_ref().unwrap().modules[0].model, "750-1405");
        // The choice is remembered.
        assert_eq!(
            plan(&design, &after, &Choices::default()).cards[0].model,
            "750-1405"
        );
        let skipped = Choices {
            models: [("-A2".to_owned(), String::new())].into(),
            ..Default::default()
        };
        let after = import(&design, &now, &skipped);
        assert_eq!(after.link.skipped, ["-A1", "-A2"]);
        assert_eq!(
            plan(&design, &after, &Choices::default()).cards[1].model,
            ""
        );
    }

    /// A 750-650 has the size it is set to: it keeps its slot, and its bytes are asked for.
    #[test]
    fn a_module_of_unknown_size_keeps_its_slot_and_takes_its_bytes_from_the_user() {
        let mut design = design();
        design.stations[0]
            .cards
            .insert(2, card("-A24", "750-650/003-000", Vec::new()));
        let now = empty();
        let made = plan(&design, &now, &Choices::default());
        assert_eq!(made.racks[0].modules[2].model, "750-650");
        assert_eq!(made.racks[0].unknown, [3]);
        assert!(made.warnings.iter().any(|w| w.contains("750-650")));
        assert!(made
            .signals
            .iter()
            .all(|s| matches!(s.state, State::Problem(_))));
        let choices = Choices {
            sizes: [("-A24".to_owned(), (4, 4))].into(),
            ..Default::default()
        };
        let after = import(&design, &now, &choices);
        // Four bytes of the serial module, then the analog words, then the digital bits.
        assert!(after.texts[0]
            .source
            .contains("Line_pressure AT %IW4 : INT;"));
        assert!(after.texts[0]
            .source
            .contains("Pump_1_ready AT %IX12.0 : BOOL;"));
        // The size is the project's now.
        let again = plan(&design, &after, &Choices::default());
        assert!(again.racks[0].unknown.is_empty());
        assert!(!changes(&again, &Choices::default()));
        // Left out, the user is told what that does to the addresses.
        let left = Choices {
            models: [("-A24".to_owned(), String::new())].into(),
            ..Default::default()
        };
        let made = plan(&design, &now, &left);
        assert!(
            made.warnings.iter().any(|w| w.contains("-A24")),
            "{:?}",
            made.warnings
        );
    }

    #[test]
    fn a_remote_station_becomes_a_coupler_with_its_own_addresses() {
        let mut design = design();
        design.stations.push(Drawn {
            id: "IO1".into(),
            name: "IO1".into(),
            remote: true,
            controller: "PLC1".into(),
            order_number: "750-362".into(),
            address: "192.168.10.30".into(),
            cards: vec![card(
                "-B1",
                "750-430",
                vec![channel("41", true, false, 2, "Tank full")],
            )],
        });
        let now = empty();
        let first = import(&design, &now, &Choices::default());
        let coupler = &first.couplers[0];
        assert_eq!(
            (
                coupler.name.as_str(),
                coupler.endpoint.as_str(),
                coupler.input_offset
            ),
            ("IO1", "192.168.10.30:502", 1000)
        );
        assert!(first.texts[0]
            .source
            .contains("Tank_full AT %IX1000.2 : BOOL;"));
        assert!(!changes(
            &plan(&design, &first, &Choices::default()),
            &Choices::default()
        ));
        // A new address in the design reaches the coupler.
        design.stations[1].address = "192.168.10.31".into();
        let moved = import(&design, &first, &Choices::default());
        assert_eq!(moved.couplers.len(), 1);
        assert_eq!(moved.couplers[0].endpoint, "192.168.10.31:502");
        // A station of another controller stays out.
        design.stations[1].controller = "PLC2".into();
        design.stations[1].id = "IO2".into();
        assert_eq!(
            plan(&design, &now, &Choices::default()).destinations[1],
            Destination::Skip
        );
    }

    #[test]
    fn names_are_unique_st_names() {
        let mut design = design();
        design.stations[0].cards[0].channels = vec![
            channel("1", true, false, 0, "Counter"),
            channel("2", true, false, 1, "Counter"),
            channel("3", true, false, 2, "Exit"),
            channel("4", true, false, 3, "24V OK"),
            channel("5", true, false, 4, ""),
            Channel {
                name: "S1.Start".into(),
                ..channel("6", true, false, 5, "Start *) x")
            },
        ];
        let now = empty();
        let made = plan(&design, &now, &Choices::default());
        let names: Vec<_> = made
            .signals
            .iter()
            .take(6)
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Counter2",
                "Counter3",
                "Exit_IO",
                "IO_24V_OK",
                "IO_5",
                "S1_Start"
            ]
        );
        assert_eq!(made.signals[5].comment, "Start * ) x (-A1)");
        let taken = Choices {
            names: [("1".to_owned(), "Counter".to_owned())].into(),
            ..Default::default()
        };
        assert_eq!(plan(&design, &now, &taken).problems.len(), 1);
        let off = Choices {
            off: ["1".to_owned()].into(),
            ..taken
        };
        assert!(plan(&design, &now, &off).problems.is_empty());
    }

    #[test]
    fn a_line_keeps_everything_but_its_address_and_comment() {
        let source = "VAR\r\n  A  AT %IX0.0: BOOL := TRUE; (* a *) // b\r\n  B AT %IW2 : INT;\r\n  C : INT;\r\nEND_VAR";
        let edits = [
            (
                1,
                Edit {
                    address: Some("%IX12.7".into()),
                    comment: Some("new".into()),
                },
            ),
            (
                2,
                Edit {
                    address: None,
                    comment: Some("text".into()),
                },
            ),
        ]
        .into();
        assert_eq!(edited(source, &edits), "VAR\r\n  A  AT %IX12.7: BOOL := TRUE; (* new *) // b\r\n  B AT %IW2 : INT; (* text *)\r\n  C : INT;\r\nEND_VAR");
        assert_eq!(
            located(&[Text {
                name: String::new(),
                source: source.into()
            }])
            .len(),
            2
        );
    }
}
