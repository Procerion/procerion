// SPDX-License-Identifier: MIT
//! An example engineering extension (`plc_runtime_client::engineering`), small enough to read
//! whole. It knows one made-up protection relay and shows both things such an extension does:
//!
//! 1. A device's settings: [`read`] turns the maker's file into settings with ranges, choices
//!    and descriptions, [`check`] looks at the logic equations, [`write`] makes the file again.
//! 2. Working on the project: when a relay's settings change, the extension proposes the global
//!    variable list with its pickups as constants, so the PLC program and the relay say the
//!    same. The user takes the proposal in, or has chosen that it goes in at once.
//!
//! For a real relay, replace [`TABLE`], [`read`] and [`write`] with the maker's own format.
use plc_runtime_client::device_settings::{Choice, DeviceSettings, Kind, Section, Setting};
use plc_runtime_client::engineering::{
    receive, send, Body, Change, Checked, FromExtension, Outcome, Overview, Problem, Proposal,
    ToExtension, FORMAT,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};

/// What the relay's manual would say: section, name, kind, default, unit, description.
struct Row(
    &'static str,
    &'static str,
    What,
    &'static str,
    &'static str,
    &'static str,
);
enum What {
    Text,
    Fixed,
    Number(f64, f64),
    Choice(&'static [(&'static str, &'static str)]),
    Logic,
}
use What::*;

const YES_NO: &[(&str, &str)] = &[("Y", "Yes"), ("N", "No")];
const TABLE: &[Row] = &[
    Row("RELAY", "MODEL", Fixed, "", "", "Relay type"),
    Row("RELAY", "RID", Text, "RELAY", "", "Relay identifier"),
    Row(
        "RELAY",
        "CTR",
        Number(1., 6000.),
        "120",
        "",
        "Current transformer ratio, phases",
    ),
    Row(
        "GROUP1",
        "E50P",
        Choice(YES_NO),
        "N",
        "",
        "Phase instantaneous overcurrent",
    ),
    Row(
        "GROUP1",
        "50P1P",
        Number(0.25, 100.),
        "10.00",
        "A",
        "Phase instantaneous pickup, secondary",
    ),
    Row(
        "GROUP1",
        "50P1D",
        Number(0., 400.),
        "0",
        "cycles",
        "Phase instantaneous delay",
    ),
    Row(
        "GROUP1",
        "E51P",
        Choice(YES_NO),
        "N",
        "",
        "Phase time overcurrent",
    ),
    Row(
        "GROUP1",
        "51P1P",
        Number(0.1, 16.),
        "1.00",
        "A",
        "Phase time overcurrent pickup, secondary",
    ),
    Row(
        "GROUP1",
        "51P1C",
        Choice(&[
            ("U1", "Moderately inverse"),
            ("U2", "Inverse"),
            ("U3", "Very inverse"),
        ]),
        "U3",
        "",
        "Curve",
    ),
    Row("GROUP1", "51P1TD", Number(0.5, 15.), "3.0", "", "Time dial"),
    Row("GROUP1", "TR", Logic, "", "", "Trips the breaker"),
    Row("GROUP1", "CL", Logic, "", "", "Closes the breaker"),
];
const SECTIONS: [(&str, &str, &str); 2] = [
    ("RELAY", "Relay", ""),
    ("GROUP1", "Overcurrent", "Settings group 1"),
];
/// What the logic equations may name, and the setting that must be `Y` for it to work.
const WORDS: &[(&str, &str)] = &[
    ("50P1", "E50P"),
    ("50P1T", "E50P"),
    ("51P1", "E51P"),
    ("51P1T", "E51P"),
    ("IN101", ""),
    ("IN102", ""),
    ("52A", ""),
];

pub fn read(text: &str) -> Result<DeviceSettings, String> {
    let mut values: BTreeMap<(String, String), String> = BTreeMap::new();
    let (mut section, mut keep) = (String::new(), String::new());
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_owned();
        } else if line.starts_with(';') {
            keep.push_str(line);
            keep.push('\n');
        } else if !line.is_empty() {
            let (name, value) = line
                .split_once('=')
                .ok_or_else(|| format!("Line {} is not a setting", number + 1))?;
            if !TABLE.iter().any(|row| row.0 == section && row.1 == name) {
                return Err(format!(
                    "Line {}: this relay has no setting {name}",
                    number + 1
                ));
            }
            values.insert(
                (section.clone(), name.to_owned()),
                value.replace("\\n", "\n"),
            );
        }
    }
    let mut value =
        |section: &str, name: &str| values.remove(&(section.to_owned(), name.to_owned()));
    let mut settings = DeviceSettings {
        keep,
        ..Default::default()
    };
    for (id, name, group) in SECTIONS {
        let rows = TABLE.iter().filter(|row| row.0 == id);
        let settings_here = rows.map(|Row(_, name, what, default, unit, description)| Setting {
            id: (*name).into(),
            value: value(id, name).unwrap_or_else(|| (*default).into()),
            default: (*default).into(),
            description: (*description).into(),
            unit: (*unit).into(),
            kind: match what {
                Text | Fixed => Kind::Text,
                Number(..) => Kind::Number,
                What::Choice(_) => Kind::Choice,
                Logic => Kind::Logic,
            },
            min: if let Number(min, _) = what {
                Some(*min)
            } else {
                None
            },
            max: if let Number(_, max) = what {
                Some(*max)
            } else {
                None
            },
            read_only: matches!(what, Fixed),
            choices: match what {
                What::Choice(all) => all
                    .iter()
                    .map(|(value, text)| self::choice(value, text))
                    .collect(),
                _ => Vec::new(),
            },
        });
        settings.sections.push(Section {
            id: id.into(),
            name: name.into(),
            group: group.into(),
            settings: settings_here.collect(),
        });
    }
    let of = |path: &str| {
        settings
            .setting(path)
            .map(|s| s.value.clone())
            .unwrap_or_default()
    };
    (settings.model, settings.name) = (of("RELAY/MODEL"), of("RELAY/RID"));
    if settings.model.is_empty() {
        return Err("This is not a settings file of the example relay".into());
    }
    Ok(settings)
}

fn choice(value: &str, text: &str) -> Choice {
    Choice {
        value: value.into(),
        text: text.into(),
    }
}

pub fn write(settings: &DeviceSettings) -> String {
    let mut out = settings.keep.clone();
    for section in &settings.sections {
        out.push_str(&format!("[{}]\n", section.id));
        for setting in &section.settings {
            out.push_str(&format!(
                "{}={}\n",
                setting.id,
                setting.value.replace('\n', "\\n")
            ));
        }
    }
    out
}

/// What only the relay's own rules can tell. Ranges and choices are checked by Studio.
pub fn check(id: u64, settings: &DeviceSettings) -> Checked {
    let on = |name: &str| {
        settings
            .setting(&format!("GROUP1/{name}"))
            .is_some_and(|s| s.value == "Y")
    };
    let mut checked = Checked {
        id,
        ..Default::default()
    };
    for (path, setting) in settings.all().filter(|(_, s)| s.kind == Kind::Logic) {
        for word in setting
            .value
            .split(|c: char| c.is_whitespace() || "()".contains(c))
            .filter(|w| !w.is_empty())
        {
            let problem = match WORDS.iter().find(|(name, _)| *name == word) {
                _ if ["AND", "OR", "NOT"].contains(&word) => continue,
                None => Problem {
                    setting: path.clone(),
                    text: format!("The relay has no {word}"),
                    warning: false,
                },
                Some((_, enable)) if !enable.is_empty() && !on(enable) => Problem {
                    setting: path.clone(),
                    text: format!("{word} never operates: {enable} is N"),
                    warning: true,
                },
                Some(_) => continue,
            };
            checked.problems.push(problem);
            break;
        }
    }
    for (enable, names) in [
        ("E50P", &["50P1P", "50P1D"][..]),
        ("E51P", &["51P1P", "51P1C", "51P1TD"]),
    ] {
        if !on(enable) {
            checked
                .unused
                .extend(names.iter().map(|n| format!("GROUP1/{n}")));
        }
    }
    checked
}

/// The relay's pickups in primary ampere as a global variable list for the PLC program.
pub fn constants(settings: &DeviceSettings) -> (String, String) {
    let name: String = settings
        .name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let mut text = format!(
        "(* {}: kept by the example relay extension *)\nVAR_GLOBAL CONSTANT\n",
        settings.name.replace("*)", "")
    );
    for (id, variable) in [("50P1P", "Pickup50P1"), ("51P1P", "Pickup51P1")] {
        let Some(setting) = settings.setting(&format!("GROUP1/{id}")) else {
            continue;
        };
        if setting.check(&setting.value).is_ok() {
            let number: f64 = setting.value.trim().parse().unwrap_or(0.);
            text.push_str(&format!(
                "    {name}_{variable} : REAL := {number:.2}; (* {} [{}] *)\n",
                setting.description, setting.unit
            ));
        }
    }
    (format!("GVL_{name}"), text + "END_VAR\n")
}

/// What the extension knows about the project.
#[derive(Default)]
struct Link {
    /// The PLC that gets the lists: the first one.
    device: Option<u64>,
    /// Hash and text of the global variable lists of that PLC, by name.
    lists: BTreeMap<String, (String, String)>,
    /// The relays, by item.
    relays: BTreeMap<String, DeviceSettings>,
    /// What the user said no to, so it is not asked again until it is another.
    refused: BTreeSet<(String, String)>,
    /// Proposals waiting, with the list and the text.
    waiting: BTreeMap<u64, (String, String)>,
    next: u64,
}

impl Link {
    /// Proposes the lists that are missing or say something else than the relays.
    fn propose(&mut self, out: &mut impl Write) -> std::io::Result<()> {
        let Some(device) = self.device else {
            return Ok(());
        };
        for relay in self.relays.values() {
            let (name, text) = constants(relay);
            let now = (name.clone(), text.clone());
            let have = self.lists.get(&name);
            if have.is_some_and(|(_, t)| *t == text)
                || self.refused.contains(&now)
                || self.waiting.values().any(|w| *w == now)
            {
                continue;
            }
            let change = match have {
                Some((hash, _)) => Change::SetText {
                    item: format!("object:{device}:{name}"),
                    hash: hash.clone(),
                    text,
                },
                None => Change::AddObject {
                    device,
                    kind: "gvl".into(),
                    name: name.clone(),
                    text,
                },
            };
            // A newer proposal about the same list takes the place of the one that waits.
            let old = self
                .waiting
                .iter()
                .find(|(_, (list, _))| *list == name)
                .map(|(id, _)| *id);
            let id = old.unwrap_or_else(|| {
                self.next += 1;
                self.next
            });
            self.waiting.insert(id, now);
            send(
                out,
                &FromExtension::Propose(Proposal {
                    id,
                    title: format!("Pickups of {}", relay.name),
                    changes: vec![change],
                }),
            )?;
        }
        Ok(())
    }

    /// The items worth reading: relays and the global variable lists of the PLC.
    fn wanted<'a>(
        &self,
        items: impl Iterator<Item = &'a plc_runtime_client::engineering::Item>,
    ) -> Vec<String> {
        let list = |i: &plc_runtime_client::engineering::Item| {
            i.kind == "gvl" && i.device == self.device && !i.read_only
        };
        items
            .filter(|i| i.kind == "settings" || list(i))
            .map(|i| i.id.clone())
            .collect()
    }
}

pub fn run(input: &mut impl BufRead, out: &mut impl Write) -> Result<(), String> {
    let mut link = Link::default();
    let sent = |e: std::io::Error| e.to_string();
    while let Some(message) = receive::<ToExtension>(input)? {
        match message {
            ToExtension::Hello(_) => {
                send(out, &FromExtension::Ready { format: FORMAT }).map_err(sent)?;
                send(out, &FromExtension::Project { id: 1 }).map_err(sent)?;
            }
            ToExtension::Project {
                project: Overview { devices, items, .. },
                ..
            } => {
                link.device = devices.first().map(|d| d.id);
                let items = link.wanted(items.iter());
                send(out, &FromExtension::Read { id: 2, items }).map_err(sent)?;
            }
            ToExtension::Changed(changed) => {
                for id in &changed.removed {
                    link.relays.remove(id);
                    link.lists
                        .retain(|name, _| !id.ends_with(&format!(":{name}")));
                }
                let items = link.wanted(changed.items.iter());
                if !items.is_empty() {
                    send(out, &FromExtension::Read { id: 2, items }).map_err(sent)?;
                }
            }
            ToExtension::Items { items, .. } => {
                for item in items {
                    match item.body {
                        Body::Settings(settings) => {
                            link.relays.insert(item.id, settings);
                        }
                        Body::Text(text) => {
                            let name = item.id.rsplit(':').next().unwrap_or_default().to_owned();
                            link.lists.insert(name, (item.hash, text));
                        }
                        Body::Io(_) => {}
                    }
                }
                let status = format!("{} relays", link.relays.len());
                send(out, &FromExtension::Status { text: status }).map_err(sent)?;
                link.propose(out).map_err(sent)?;
            }
            ToExtension::Decided(decided) => {
                if let Some(what) = link.waiting.remove(&decided.proposal) {
                    if decided.outcome == Outcome::Rejected {
                        link.refused.insert(what);
                    }
                }
            }
            ToExtension::Import { id, path, .. } => {
                let answer = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|t| read(&t));
                let answer = match answer {
                    Ok(settings) => FromExtension::Imported { id, settings },
                    Err(text) => FromExtension::Failed { id, text },
                };
                send(out, &answer).map_err(sent)?;
            }
            ToExtension::Export {
                id, path, settings, ..
            } => {
                let answer = match std::fs::write(&path, write(&settings)) {
                    Ok(()) => FromExtension::Exported { id },
                    Err(error) => FromExtension::Failed {
                        id,
                        text: error.to_string(),
                    },
                };
                send(out, &answer).map_err(sent)?;
            }
            ToExtension::Check { id, settings, .. } => {
                send(out, &FromExtension::Checked(check(id, &settings))).map_err(sent)?;
            }
            ToExtension::Refused { .. } => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::engineering::{Content, Decided, Device, Hello, Item};

    const FILE: &str = include_str!("../feeder.relay");

    #[test]
    fn a_file_comes_back_as_it_was() {
        let settings = read(FILE).unwrap();
        settings.check().unwrap();
        assert_eq!(
            (settings.name.as_str(), settings.model.as_str()),
            ("Feeder 1", "EX-50")
        );
        assert_eq!(write(&settings), FILE.replace("\r\n", "\n"));
        assert!(read("[GROUP1]\n99X=1\n").unwrap_err().contains("99X"));
        assert!(read("").is_err());
    }

    #[test]
    fn the_logic_is_checked_against_what_is_enabled() {
        let mut settings = read(FILE).unwrap();
        assert_eq!(
            check(1, &settings),
            Checked {
                id: 1,
                ..Default::default()
            }
        );
        settings.setting_mut("GROUP1/E51P").unwrap().value = "N".into();
        let checked = check(1, &settings);
        assert!(checked.problems[0].warning && checked.problems[0].setting == "GROUP1/TR");
        assert!(checked.unused.contains(&"GROUP1/51P1TD".to_owned()));
        settings.setting_mut("GROUP1/TR").unwrap().value = "50P9".into();
        assert!(!check(1, &settings).problems[0].warning);
    }

    #[test]
    fn the_relays_pickups_are_proposed_once_for_each_change() {
        let item = |id: &str, kind: &str| Item {
            id: id.into(),
            kind: kind.into(),
            device: (kind == "gvl").then_some(1),
            hash: "a".into(),
            ..Default::default()
        };
        let settings = read(FILE).unwrap();
        let relay = Content {
            id: "settings:1".into(),
            hash: "a".into(),
            body: Body::Settings(settings.clone()),
        };
        let project = Overview {
            devices: vec![Device {
                id: 1,
                name: "PLC".into(),
                model: String::new(),
            }],
            items: vec![
                item("settings:1", "settings"),
                item("object:1:GVL_Other", "gvl"),
                item("main:1", "program"),
            ],
            ..Default::default()
        };
        let mut input = Vec::new();
        for message in [
            ToExtension::Hello(Hello {
                format: FORMAT,
                ..Default::default()
            }),
            ToExtension::Project { id: 1, project },
            ToExtension::Items {
                id: 2,
                items: vec![relay.clone()],
            },
            ToExtension::Decided(Decided {
                proposal: 1,
                outcome: Outcome::Rejected,
                changes: vec![],
                text: String::new(),
            }),
            // The same again: the user has said no.
            ToExtension::Items {
                id: 2,
                items: vec![relay],
            },
        ] {
            send(&mut input, &message).unwrap();
        }
        let mut out = Vec::new();
        run(&mut input.as_slice(), &mut out).unwrap();
        let mut out = out.as_slice();
        let mut answers = Vec::new();
        while let Some(answer) = receive::<FromExtension>(&mut out).unwrap() {
            answers.push(answer);
        }
        assert!(
            matches!(&answers[2], FromExtension::Read { items, .. } if *items == ["settings:1", "object:1:GVL_Other"])
        );
        let proposals: Vec<_> = answers
            .iter()
            .filter_map(|a| {
                if let FromExtension::Propose(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(proposals.len(), 1);
        let Change::AddObject { name, text, .. } = &proposals[0].changes[0] else {
            panic!()
        };
        assert_eq!(name, "GVL_Feeder_1");
        assert!(text.contains("Feeder_1_Pickup50P1 : REAL := 5.00;"));
    }
}
