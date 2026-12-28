// SPDX-License-Identifier: MIT OR Apache-2.0
//! The engineering API (Studio 0.999.363): an extension that reads the open project, hears
//! when it changes, and proposes changes to it. `[[tools]]` with `scope = "engineering"`.
//!
//! Studio starts the program and talks to it over stdin and stdout, one JSON object per line
//! each way: [`ToExtension`] and [`FromExtension`]. The program may have a window of its own.
//! It ends when stdin ends.
//!
//! - After [`Hello`] and [`Ready`] the extension asks for the project ([`Overview`]) and the
//!   items it wants ([`Item`]). Each item has a hash; [`Changed`] names the items that are new,
//!   different or gone.
//! - The extension changes nothing itself: it sends a [`Proposal`]. The user sees each change
//!   and takes or leaves it, or has chosen to take this extension's proposals at once. A change
//!   names the hash of what it was made from; when the item is another by then, it is refused
//!   and never written over.
//! - An extension that knows a device's settings file ([`crate::device_settings`]) is asked to
//!   import, export and check it.
//!
//! Only the project in Studio changes. Nothing here reaches a PLC or a device, and the project
//! as given has no addresses of runtimes, user names, passwords or certificates.
use crate::device_settings::DeviceSettings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};

pub const FORMAT: u32 = 1;
pub const MAX_LINE_BYTES: usize = 64 * 1024 * 1024;
/// The most changes in one proposal, and proposals of one extension waiting for the user.
pub const MAX_CHANGES: usize = 1000;
pub const MAX_WAITING: usize = 16;

/// What Studio sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToExtension {
    Hello(Hello),
    /// The answer to [`FromExtension::Project`].
    Project {
        id: u64,
        project: Overview,
    },
    /// The answer to [`FromExtension::Read`]; items that are not there are left out.
    Items {
        id: u64,
        items: Vec<Content>,
    },
    Changed(Changed),
    Decided(Decided),
    /// Read the settings file at `path`, of the kind the package calls `kind`.
    Import {
        id: u64,
        kind: String,
        path: String,
    },
    /// Write the settings to a file at `path`.
    Export {
        id: u64,
        kind: String,
        path: String,
        settings: DeviceSettings,
    },
    /// Tell what is wrong with these settings.
    Check {
        id: u64,
        kind: String,
        item: String,
        settings: DeviceSettings,
    },
    /// The request could not be answered.
    Refused {
        id: u64,
        text: String,
    },
}

/// What the extension sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromExtension {
    /// The first line.
    Ready {
        format: u32,
    },
    Project {
        id: u64,
    },
    Read {
        id: u64,
        items: Vec<String>,
    },
    Propose(Proposal),
    /// The proposal no longer stands.
    Withdraw {
        id: u64,
    },
    Imported {
        id: u64,
        settings: DeviceSettings,
    },
    Exported {
        id: u64,
    },
    Checked(Checked),
    /// An import, export or check failed, with one sentence for the user.
    Failed {
        id: u64,
        text: String,
    },
    /// One line for the project tree, for example "Connected to Substation.oec".
    Status {
        text: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub format: u32,
    pub studio: String,
    pub language: String,
    /// The project file's path, empty before it is saved.
    #[serde(default)]
    pub file: String,
}

/// The project without the contents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overview {
    /// The project's own ID: the same through renaming and moving, other in a copy made by
    /// "Save as template".
    pub id: String,
    pub name: String,
    /// Counts up with every change Studio tells about.
    pub revision: u64,
    pub devices: Vec<Device>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: u64,
    pub name: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// `main:<device>`, `object:<device>:<name>`, `io:<device>` or `settings:<id>`. A program
    /// object is known by its name: a renamed one is a new item.
    pub id: String,
    /// `program`, `function_block`, `function`, `gvl`, `dut`, `interface`, `class`, `method`,
    /// `property`, `io` or `settings`. More may come.
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<u64>,
    /// `st`, `fbd`, `ld` or `sfc` of a program object.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    pub hash: String,
    /// A proposal cannot change it: a library's block, a diagram, the I/O list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Content {
    pub id: String,
    pub hash: String,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    /// Structured Text; of a diagram the ST it builds to.
    Text(String),
    Io(Vec<IoChannel>),
    Settings(DeviceSettings),
}

/// A channel of an I/O module with its address and the variable declared there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IoChannel {
    /// `PLC` for the controller's own modules, else the coupler's or field device's name.
    pub station: String,
    pub product: String,
    pub slot: u16,
    pub module: String,
    pub channel: String,
    /// `input` or `output`.
    pub direction: String,
    pub address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variable: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variable_type: String,
    /// The object that declares it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub declared_in: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub revision: u64,
    /// Items that are new or have another hash, as they are now.
    pub items: Vec<Item>,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    /// The extension's own number; the same number again replaces a waiting proposal.
    pub id: u64,
    /// What it is about, in one line and the user's language.
    pub title: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Another text for a program object or Main in ST. Its name must stay.
    SetText {
        item: String,
        hash: String,
        text: String,
    },
    /// A new object in ST: `kind` as in [`Item::kind`], without methods and properties.
    AddObject {
        device: u64,
        kind: String,
        name: String,
        text: String,
    },
    /// Values of a device's settings, by path.
    SetSettings {
        item: String,
        hash: String,
        values: BTreeMap<String, String>,
    },
}

impl Change {
    /// The item the change is made to; none for a new one.
    pub fn item(&self) -> Option<(&str, &str)> {
        match self {
            Self::SetText { item, hash, .. } | Self::SetSettings { item, hash, .. } => {
                Some((item, hash))
            }
            Self::AddObject { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    /// Some of the changes; `Decided::changes` says which.
    Partly,
    Rejected,
    /// The user took the changes back.
    Undone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decided {
    pub proposal: u64,
    pub outcome: Outcome,
    /// The numbers (from 0) of the changes that were made.
    #[serde(default)]
    pub changes: Vec<usize>,
    /// Why Studio refused it, when it was not the user.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// What the extension thinks of a device's settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checked {
    pub id: u64,
    #[serde(default)]
    pub problems: Vec<Problem>,
    /// Settings that do not matter with the others as they are (paths): Studio dims them.
    #[serde(default)]
    pub unused: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    /// The setting's path, empty for the device as a whole.
    #[serde(default)]
    pub setting: String,
    pub text: String,
    /// The device takes it, but it is probably not meant.
    #[serde(default)]
    pub warning: bool,
}

/// Writes one message as a line.
pub fn send(to: &mut impl Write, message: &impl Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// The next message; none when the other side has ended.
pub fn receive<T: serde::de::DeserializeOwned>(
    from: &mut impl BufRead,
) -> Result<Option<T>, String> {
    let mut line = Vec::new();
    from.by_ref()
        .take(MAX_LINE_BYTES as u64)
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err("a message without an end, or a too long one".into());
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines an extension in another language sees and writes; they must not change.
    #[test]
    fn the_messages_are_these_lines() {
        let line = |message: &ToExtension| {
            let mut out = Vec::new();
            send(&mut out, message).unwrap();
            assert_eq!(
                receive::<ToExtension>(&mut out.as_slice())
                    .unwrap()
                    .as_ref(),
                Some(message)
            );
            String::from_utf8(out).unwrap()
        };
        let item = Item {
            id: "main:1".into(),
            kind: "program".into(),
            name: "Main".into(),
            device: Some(1),
            language: "st".into(),
            hash: "ab".into(),
            read_only: false,
        };
        assert_eq!(
            line(&ToExtension::Changed(Changed { revision: 4, items: vec![item], removed: vec!["object:1:Old".into()] })),
            "{\"changed\":{\"revision\":4,\"items\":[{\"id\":\"main:1\",\"kind\":\"program\",\"name\":\"Main\",\"device\":1,\"language\":\"st\",\"hash\":\"ab\"}],\"removed\":[\"object:1:Old\"]}}\n"
        );
        assert_eq!(
            line(&ToExtension::Items { id: 2, items: vec![Content { id: "main:1".into(), hash: "ab".into(), body: Body::Text("PROGRAM Main".into()) }] }),
            "{\"items\":{\"id\":2,\"items\":[{\"id\":\"main:1\",\"hash\":\"ab\",\"text\":\"PROGRAM Main\"}]}}\n"
        );
        assert_eq!(
            line(&ToExtension::Decided(Decided {
                proposal: 3,
                outcome: Outcome::Partly,
                changes: vec![0],
                text: String::new()
            })),
            "{\"decided\":{\"proposal\":3,\"outcome\":\"partly\",\"changes\":[0]}}\n"
        );
        let read = |text: &str| receive::<FromExtension>(&mut text.as_bytes());
        assert_eq!(
            read("{\"ready\":{\"format\":1}}\n"),
            Ok(Some(FromExtension::Ready { format: 1 }))
        );
        let proposal = "{\"propose\":{\"id\":3,\"title\":\"Tags\",\"changes\":[{\"set_text\":{\"item\":\"main:1\",\"hash\":\"ab\",\"text\":\"x\"}},{\"set_settings\":{\"item\":\"settings:1\",\"hash\":\"cd\",\"values\":{\"G1/TR\":\"50P1\"}}}]}}\n";
        let Ok(Some(FromExtension::Propose(proposal))) = read(proposal) else {
            panic!()
        };
        assert_eq!(proposal.changes[1].item(), Some(("settings:1", "cd")));
        assert!(
            read("{\"propose\":{\"id\":3,\"title\":\"\",\"changes\":[{\"delete\":{}}]}}\n")
                .is_err()
        );
        assert_eq!(read(""), Ok(None));
        assert!(read("{\"ready\":").is_err());
    }
}
