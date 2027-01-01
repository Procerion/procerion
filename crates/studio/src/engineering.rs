//! Extensions that work on the open project (Studio 0.999.363): `[[tools]]` with
//! `scope = "engineering"`, talked to over stdin and stdout (`plc_runtime_client::engineering`).
//! They read the project, hear when it changes and propose changes; the user takes each change
//! or leaves it, or has chosen to take an extension's proposals at once. That choice is the
//! user's on this computer, never the project file's: a project from someone else must not
//! decide it. Nothing here reaches a PLC or a device.
use crate::i18n::{format, tr};
use crate::objects::{Kind, Language, Object};
use crate::{theme, Studio, Tab};
use eframe::egui;
use plc_runtime_client::device_settings::DeviceSettings;
use plc_runtime_client::engineering::{
    self as api, Body, Change, Changed, Checked, Content, Decided, Device, FromExtension, Hello,
    IoChannel, Item, Outcome, Overview, Proposal, ToExtension, FORMAT,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long an extension may take to say it is ready, and to answer about a file.
const READY: Duration = Duration::from_secs(15);
const ANSWER: Duration = Duration::from_secs(60);
/// How often the project is compared with what the extensions were told.
const LOOK: Duration = Duration::from_millis(700);
/// The extensions whose proposals, and the electrical designs whose changes, the user takes
/// without being asked.
const TRUSTED: &str = "engineering-extensions.json";

/// An installed engineering extension.
#[derive(Clone)]
pub struct Installed {
    /// `<package>/<tool>`.
    pub key: String,
    pub name: String,
    pub description: String,
    pub program: Result<PathBuf, String>,
    pub arguments: Vec<String>,
    pub settings: Vec<plc_catalog::SettingsFile>,
}

pub fn installed() -> Vec<Installed> {
    let language = crate::i18n::code();
    let context = plc_catalog::ToolContext {
        language: language.into(),
        ..Default::default()
    };
    crate::packages::discover()
        .packages
        .iter()
        .flat_map(|package| {
            package.engineering_tools().map(|tool| Installed {
                key: crate::project_tools::key(package, tool),
                name: tool.name_in(language).to_owned(),
                description: tool.description_in(language).to_owned(),
                program: package.tool_executable(tool).map_err(|e| tr(&e).to_owned()),
                arguments: tool.command_arguments(&context),
                settings: tool.settings.clone(),
            })
        })
        .collect()
}

/// What an answer is waited for.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    /// A settings file for a new device, or for the one with this number.
    Import {
        kind: String,
        into: Option<u32>,
    },
    Export {
        path: String,
    },
    Check {
        settings: u32,
    },
}

/// A running extension.
struct Link {
    key: String,
    name: String,
    child: Option<Child>,
    out: mpsc::Sender<ToExtension>,
    inbox: mpsc::Receiver<Result<FromExtension, String>>,
    started: Instant,
    ready: bool,
    status: String,
    /// The items it knows, once it has asked for the project.
    told: Option<BTreeMap<String, Item>>,
    asked: BTreeMap<u64, (Asked, Instant)>,
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // It ends when its stdin does; one that does not is stopped.
            let (gone, _) = mpsc::channel();
            self.out = gone;
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

/// A proposal in front of the user.
struct Waiting {
    key: String,
    name: String,
    proposal: Proposal,
    chosen: Vec<bool>,
}

/// How to take a change back; `now` is the hash the change gave the item.
enum Before {
    Text {
        item: String,
        text: String,
        now: String,
    },
    Added {
        item: String,
        now: String,
    },
    Settings {
        item: String,
        values: BTreeMap<String, String>,
        now: String,
    },
}

struct Taken {
    key: String,
    proposal: u64,
    title: String,
    before: Vec<Before>,
}

#[derive(Default)]
pub struct Engineering {
    links: Vec<Link>,
    waiting: Vec<Waiting>,
    taken: Option<Taken>,
    revision: u64,
    next: u64,
    looked: Option<Instant>,
    open: bool,
    trusted: Option<BTreeSet<String>>,
    /// What the extensions said about the devices' settings.
    pub(crate) checks: BTreeMap<u32, Checked>,
}

impl Engineering {
    /// Ends the extensions: the project they work on is gone.
    pub fn close_all(&mut self) {
        self.links.clear();
        self.waiting.clear();
        self.taken = None;
        self.checks.clear();
        self.open = false;
    }

    /// Whether the design in `file` is taken in when it is saved (`electrical_files.rs`).
    pub(crate) fn follows(&mut self, file: &std::path::Path) -> bool {
        self.trusted()
            .contains(&format!("design:{}", file.display()))
    }

    pub(crate) fn follow(&mut self, file: &std::path::Path, yes: bool) -> Result<(), String> {
        self.trust(&format!("design:{}", file.display()), yes)
    }

    fn trusted(&mut self) -> &mut BTreeSet<String> {
        self.trusted.get_or_insert_with(|| {
            let text = if cfg!(test) {
                None
            } else {
                std::fs::read_to_string(plc_studio::state::path(TRUSTED)).ok()
            };
            text.and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default()
        })
    }

    /// What may change the project without asking: the key and a name for it.
    pub(crate) fn allowed(&mut self) -> Vec<(String, String)> {
        let keys = self.trusted().clone();
        if keys.is_empty() {
            return Vec::new();
        }
        let installed = installed();
        let name = |key: &String| match key.strip_prefix("design:") {
            Some(file) => file.to_owned(),
            None => installed.iter().find(|i| i.key == *key).map_or_else(|| key.clone(), |i| i.name.clone()),
        };
        keys.iter().map(|key| (key.clone(), name(key))).collect()
    }

    pub(crate) fn trust(&mut self, key: &str, yes: bool) -> Result<(), String> {
        let trusted = self.trusted();
        if yes {
            trusted.insert(key.to_owned());
        } else {
            trusted.remove(key);
        }
        if cfg!(test) {
            return Ok(());
        }
        let text = serde_json::to_string(trusted).map_err(|e| e.to_string())?;
        plc_studio::state::create()
            .and_then(|()| std::fs::write(plc_studio::state::path(TRUSTED), text))
            .map_err(|e| e.to_string())
    }

    fn send(&self, key: &str, message: ToExtension) {
        if let Some(link) = self.links.iter().find(|l| l.key == key) {
            let _ = link.out.send(message);
        }
    }

    fn ask(&mut self, key: &str, asked: Asked, message: impl FnOnce(u64) -> ToExtension) {
        self.next += 1;
        let id = self.next;
        if let Some(link) = self.links.iter_mut().find(|l| l.key == key) {
            link.asked.insert(id, (asked, Instant::now()));
            let _ = link.out.send(message(id));
        }
    }

    pub fn running(&self, key: &str) -> bool {
        self.links.iter().any(|l| l.key == key)
    }
}

fn start(tool: &Installed, hello: Hello, ctx: &egui::Context) -> Result<Link, String> {
    let program = tool.program.clone()?;
    let mut command = Command::new(&program);
    command
        .args(&tool.arguments)
        .env(procerion_ui::THEME_VARIABLE, theme::palette().to_text())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| {
        format(
            "Could not start {}: {}",
            &[&program.display().to_string(), &e.to_string()],
        )
    })?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(tr("The extension has no input or output.").into());
    };
    let (out, messages) = mpsc::channel::<ToExtension>();
    std::thread::spawn(move || {
        let mut stdin = BufWriter::new(stdin);
        for message in messages {
            if api::send(&mut stdin, &message).is_err() {
                return;
            }
        }
    });
    let (sender, inbox) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        loop {
            let message = match api::receive(&mut stdout) {
                Ok(Some(message)) => Ok(message),
                Ok(None) => Err(String::new()),
                Err(why) => Err(format(
                    "The extension sent something Studio cannot read: {}",
                    &[&why],
                )),
            };
            let last = message.is_err();
            let gone = sender.send(message).is_err();
            ctx.request_repaint();
            if last || gone {
                return;
            }
        }
    });
    let _ = out.send(ToExtension::Hello(hello));
    Ok(Link {
        key: tool.key.clone(),
        name: tool.name.clone(),
        child: Some(child),
        out,
        inbox,
        started: Instant::now(),
        ready: false,
        status: String::new(),
        told: None,
        asked: BTreeMap::new(),
    })
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hash_settings(settings: &DeviceSettings) -> String {
    hash(&serde_json::to_vec(settings).unwrap_or_default())
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Program => "program",
        Kind::FunctionBlock => "function_block",
        Kind::Function => "function",
        Kind::Gvl => "gvl",
        Kind::Dut => "dut",
        Kind::Interface => "interface",
        Kind::Class => "class",
        Kind::Method => "method",
        Kind::Property => "property",
    }
}

pub(crate) fn kind_of(name: &str) -> Option<Kind> {
    [
        Kind::Program,
        Kind::FunctionBlock,
        Kind::Function,
        Kind::Gvl,
        Kind::Dut,
        Kind::Interface,
        Kind::Class,
    ]
    .into_iter()
    .find(|k| kind_name(*k) == name)
}

pub(crate) fn object_id(object: &Object) -> Option<String> {
    let owner = object.owner?;
    Some(match (&object.parent, object.kind.is_member()) {
        (Some(parent), true) => format!("object:{owner}:{parent}.{}", object.name),
        _ => format!("object:{owner}:{}", object.name),
    })
}

/// The ST a diagram builds to, or its declarations while it does not build.
fn object_text(object: &Object) -> String {
    match object.language {
        Language::St => return object.source.clone(),
        Language::Ld => object.ladder.compile(&object.name, &object.declarations),
        Language::Sfc => object.sfc_source(),
        _ => crate::fbd_compile::with_declarations(
            &object.fbd.document,
            &object.name,
            &object.declarations,
        ),
    }
    .unwrap_or_else(|_| object.declarations.clone())
}

/// What the text declares first: the keyword and the name (`PROGRAM`, `Pump`).
fn declares(text: &str) -> Option<(String, String)> {
    use st_language::{lex, Dialect, Kind};
    let tokens = lex(text, Dialect::Portable);
    let mut words = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .map(|t| text[t.bytes.clone()].to_ascii_uppercase())
        .filter(|w| {
            !matches!(
                w.as_str(),
                "ABSTRACT" | "FINAL" | "PUBLIC" | "PRIVATE" | "PROTECTED" | "INTERNAL" | "OVERRIDE"
            )
        });
    let keyword = words.next()?;
    let name = if keyword == "VAR_GLOBAL" {
        String::new()
    } else {
        words.next()?
    };
    Some((keyword, name))
}

/// The lines that differ: (first line, lines before, lines after) without the common ends.
fn difference<'a>(before: &'a str, after: &'a str) -> (usize, Vec<&'a str>, Vec<&'a str>) {
    let (old, new): (Vec<_>, Vec<_>) = (before.lines().collect(), after.lines().collect());
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (
        start + 1,
        old[start..old.len() - end].to_vec(),
        new[start..new.len() - end].to_vec(),
    )
}

impl Studio {
    pub(crate) fn engineering_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        for device in self
            .instances
            .iter()
            .filter(|d| d.entry.package.programmable())
        {
            items.push(Item {
                id: format!("main:{}", device.id),
                kind: "program".into(),
                name: "Main".into(),
                device: Some(device.id),
                language: "st".into(),
                hash: hash(self.main_source(Some(device.id)).as_bytes()),
                read_only: false,
            });
        }
        for object in &self.objects {
            let Some(id) = object_id(object) else {
                continue;
            };
            items.push(Item {
                id,
                kind: kind_name(object.kind).into(),
                name: match (&object.parent, object.kind.is_member()) {
                    (Some(parent), true) => format!("{parent}.{}", object.name),
                    _ => object.name.clone(),
                },
                device: object.owner,
                language: object.language.id().into(),
                hash: hash(object_text(object).as_bytes()),
                read_only: object.library.is_some() || object.language != Language::St,
            });
        }
        let channels = self.engineering_io();
        for device in &self.instances {
            let Some(rows) = channels.get(&device.id) else {
                continue;
            };
            items.push(Item {
                id: format!("io:{}", device.id),
                kind: "io".into(),
                name: device.name.clone(),
                device: Some(device.id),
                language: String::new(),
                hash: hash(&serde_json::to_vec(rows).unwrap_or_default()),
                read_only: true,
            });
        }
        for stored in self.project_info.iter().flat_map(|i| &i.device_settings) {
            items.push(Item {
                id: format!("settings:{}", stored.id),
                kind: "settings".into(),
                name: stored.settings.name.clone(),
                device: None,
                language: String::new(),
                hash: hash_settings(&stored.settings),
                read_only: false,
            });
        }
        items
    }

    fn engineering_io(&self) -> BTreeMap<u64, Vec<IoChannel>> {
        let mut devices: BTreeMap<u64, Vec<IoChannel>> = BTreeMap::new();
        for row in crate::project_report::io::rows(self) {
            devices
                .entry(row.controller_id)
                .or_default()
                .push(IoChannel {
                    station: row.station,
                    product: row.product,
                    slot: row.slot,
                    module: row.module,
                    channel: row.channel,
                    direction: row.direction.into(),
                    address: row.address,
                    variable: row.variable,
                    variable_type: row.variable_type,
                    declared_in: row.declared_in,
                });
        }
        devices
    }

    pub(crate) fn engineering_body(&self, id: &str) -> Option<Body> {
        let (kind, rest) = id.split_once(':')?;
        match kind {
            "main" => {
                let device = rest
                    .parse()
                    .ok()
                    .filter(|id| self.instances.iter().any(|d| d.id == *id))?;
                Some(Body::Text(self.main_source(Some(device)).to_owned()))
            }
            "object" => self
                .engineering_object(id)
                .map(|at| Body::Text(object_text(&self.objects[at]))),
            "io" => Some(Body::Io(self.engineering_io().remove(&rest.parse().ok()?)?)),
            "settings" => Some(Body::Settings(
                self.device_settings(rest.parse().ok()?)?.settings.clone(),
            )),
            _ => None,
        }
    }

    pub(crate) fn engineering_object(&self, id: &str) -> Option<usize> {
        self.objects
            .iter()
            .position(|o| object_id(o).as_deref() == Some(id))
    }

    fn engineering_hash(&self, id: &str) -> Option<String> {
        Some(match self.engineering_body(id)? {
            Body::Text(text) => hash(text.as_bytes()),
            Body::Io(rows) => hash(&serde_json::to_vec(&rows).unwrap_or_default()),
            Body::Settings(settings) => hash_settings(&settings),
        })
    }

    /// Starts an extension that is not running. Whether it runs.
    pub(crate) fn start_engineering(&mut self, key: &str, ctx: &egui::Context) -> bool {
        if self.engineering.running(key) {
            return true;
        }
        let Some(tool) = installed().into_iter().find(|t| t.key == key) else {
            self.project_message = format(
                "No installed package has the extension {} (Extensions).",
                &[key],
            );
            return false;
        };
        let hello = Hello {
            format: FORMAT,
            studio: env!("CARGO_PKG_VERSION").into(),
            language: crate::i18n::code().into(),
            file: self
                .project_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        };
        match start(&tool, hello, ctx) {
            Ok(link) => {
                self.engineering.links.push(link);
                true
            }
            Err(error) => {
                self.project_message = error;
                false
            }
        }
    }

    pub(crate) fn stop_engineering(&mut self, key: &str) {
        self.engineering.links.retain(|l| l.key != key);
        self.engineering.waiting.retain(|w| w.key != key);
    }

    /// Takes what the extensions sent and tells them what changed. Called every frame.
    pub(crate) fn engineering_tick(&mut self, ctx: &egui::Context) {
        if self.engineering.links.is_empty() {
            return;
        }
        ctx.request_repaint_after(LOOK);
        let mut messages = Vec::new();
        let mut ended = Vec::new();
        for link in &mut self.engineering.links {
            while let Ok(message) = link.inbox.try_recv() {
                match message {
                    Ok(message) => messages.push((link.key.clone(), message)),
                    Err(why) => ended.push((link.key.clone(), why)),
                }
            }
            if !link.ready
                && link.started.elapsed() > READY
                && !messages.iter().any(|(k, _)| *k == link.key)
            {
                ended.push((link.key.clone(), tr("It did not say it was ready.").into()));
            } else if link
                .asked
                .values()
                .any(|(_, since)| since.elapsed() > ANSWER)
            {
                ended.push((
                    link.key.clone(),
                    tr("It did not answer about a settings file.").into(),
                ));
            }
        }
        for (key, message) in messages {
            self.engineering_take(&key, message);
        }
        for (key, why) in ended {
            let Some(at) = self.engineering.links.iter().position(|l| l.key == key) else {
                continue;
            };
            let link = self.engineering.links.remove(at);
            if !why.is_empty() || !link.ready || !link.asked.is_empty() {
                let why = if why.is_empty() {
                    tr("It ended.").to_owned()
                } else {
                    why
                };
                self.project_message =
                    format("The extension {} was stopped. {}", &[&link.name, &why]);
            }
        }
        let due = self
            .engineering
            .looked
            .is_none_or(|at| at.elapsed() >= LOOK);
        if due && self.engineering.links.iter().any(|l| l.told.is_some()) {
            self.engineering.looked = Some(Instant::now());
            self.engineering_tell();
        }
    }

    fn engineering_tell(&mut self) {
        let now: BTreeMap<String, Item> = self
            .engineering_items()
            .into_iter()
            .map(|i| (i.id.clone(), i))
            .collect();
        let revision = self.engineering.revision + 1;
        for link in &mut self.engineering.links {
            let Some(told) = &link.told else { continue };
            let items: Vec<_> = now
                .values()
                .filter(|i| told.get(&i.id) != Some(i))
                .cloned()
                .collect();
            let removed: Vec<_> = told
                .keys()
                .filter(|id| !now.contains_key(*id))
                .cloned()
                .collect();
            if items.is_empty() && removed.is_empty() {
                continue;
            }
            self.engineering.revision = revision;
            let _ = link.out.send(ToExtension::Changed(Changed {
                revision,
                items,
                removed,
            }));
            link.told = Some(now.clone());
        }
    }

    fn engineering_take(&mut self, key: &str, message: FromExtension) {
        let Some(at) = self.engineering.links.iter().position(|l| l.key == key) else {
            return;
        };
        let answer = |studio: &mut Self, id: u64| {
            studio.engineering.links[at]
                .asked
                .remove(&id)
                .map(|(asked, _)| asked)
        };
        match message {
            FromExtension::Ready { format: FORMAT } => self.engineering.links[at].ready = true,
            FromExtension::Ready { format: other } => {
                self.project_message = format(
                    "The extension {} uses format {} of the engineering API; this Studio has format {}.",
                    &[&self.engineering.links[at].name, &other.to_string(), &FORMAT.to_string()],
                );
                self.engineering.links.remove(at);
            }
            _ if !self.engineering.links[at].ready => {}
            FromExtension::Project { id } => {
                let items = self.engineering_items();
                let project = Overview {
                    id: self
                        .project_info
                        .as_ref()
                        .map(|i| i.id.clone())
                        .unwrap_or_default(),
                    name: self.project_name(),
                    revision: self.engineering.revision,
                    devices: self
                        .instances
                        .iter()
                        .map(|d| Device {
                            id: d.id,
                            name: d.name.clone(),
                            model: d.entry.model.name.clone(),
                        })
                        .collect(),
                    items: items.clone(),
                };
                let link = &mut self.engineering.links[at];
                link.told = Some(items.into_iter().map(|i| (i.id.clone(), i)).collect());
                let _ = link.out.send(ToExtension::Project { id, project });
            }
            FromExtension::Read { id, items } => {
                let items = items
                    .into_iter()
                    .take(10_000)
                    .filter_map(|item| {
                        let hash = self.engineering_hash(&item)?;
                        Some(Content {
                            body: self.engineering_body(&item)?,
                            id: item,
                            hash,
                        })
                    })
                    .collect();
                self.engineering.send(key, ToExtension::Items { id, items });
            }
            FromExtension::Propose(proposal) => self.engineering_proposed(key, proposal),
            FromExtension::Withdraw { id } => self
                .engineering
                .waiting
                .retain(|w| w.key != key || w.proposal.id != id),
            FromExtension::Status { text } => {
                self.engineering.links[at].status = text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(120)
                    .collect();
            }
            FromExtension::Imported { id, settings } => {
                if let Some(Asked::Import { kind, into }) = answer(self, id) {
                    match settings.check() {
                        Ok(()) => self.take_device_settings(&kind, into, settings),
                        Err(error) => self.project_message = error,
                    }
                }
            }
            FromExtension::Exported { id } => {
                if let Some(Asked::Export { path }) = answer(self, id) {
                    self.project_message = format("Saved {}.", &[&path]);
                }
            }
            FromExtension::Checked(checked) => {
                if let Some(Asked::Check { settings }) = answer(self, checked.id) {
                    self.engineering.checks.insert(settings, checked);
                }
            }
            FromExtension::Failed { id, text } => {
                if answer(self, id).is_some() {
                    self.project_message = text;
                }
            }
        }
    }

    fn engineering_proposed(&mut self, key: &str, proposal: Proposal) {
        let waiting = self
            .engineering
            .waiting
            .iter()
            .filter(|w| w.key == key && w.proposal.id != proposal.id)
            .count();
        let title = proposal.title.trim();
        let refused = if proposal.changes.is_empty() || proposal.changes.len() > api::MAX_CHANGES {
            Some("a proposal has 1 to 1000 changes")
        } else if title.is_empty() || title.chars().count() > 200 || title.contains(['\n', '\r']) {
            Some("a proposal needs a title of one line")
        } else if waiting >= api::MAX_WAITING {
            Some("too many proposals are waiting for the user")
        } else if (1..proposal.changes.len()).any(|i| {
            let same = |c: &Change| {
                c.item().is_some()
                    && c.item().map(|(id, _)| id) == proposal.changes[i].item().map(|(id, _)| id)
            };
            proposal.changes[..i].iter().any(same)
        }) {
            Some("a proposal changes each item once")
        } else {
            None
        };
        if let Some(text) = refused {
            let decided = Decided {
                proposal: proposal.id,
                outcome: Outcome::Rejected,
                changes: Vec::new(),
                text: text.into(),
            };
            return self.engineering.send(key, ToExtension::Decided(decided));
        }
        self.engineering
            .waiting
            .retain(|w| w.key != key || w.proposal.id != proposal.id);
        let name = self
            .engineering
            .links
            .iter()
            .find(|l| l.key == key)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        let whole = proposal
            .changes
            .iter()
            .all(|c| self.change_problem(c).is_none());
        let waiting = Waiting {
            key: key.into(),
            name,
            chosen: vec![true; proposal.changes.len()],
            proposal,
        };
        if whole && self.engineering.trusted().contains(key) {
            return self.engineering_apply(waiting);
        }
        self.engineering.waiting.push(waiting);
        self.engineering.open = true;
    }

    /// Why a change cannot be made to the project as it is now.
    pub(crate) fn change_problem(&self, change: &Change) -> Option<String> {
        if let Some((item, hash)) = change.item() {
            match self.engineering_hash(item) {
                None => return Some(tr("It is no longer in the project.").into()),
                Some(now) if now != hash => {
                    return Some(tr("It has changed since the extension read it.").into())
                }
                _ => {}
            }
        }
        match change {
            Change::SetText { item, text, .. } => {
                if let Some(object) = self.engineering_object(item).map(|at| &self.objects[at]) {
                    if object.library.is_some() || object.language != Language::St {
                        return Some(
                            tr("Library blocks and diagrams cannot be changed this way.").into(),
                        );
                    }
                }
                let Some(Body::Text(before)) = self.engineering_body(item) else {
                    return Some(
                        tr("Library blocks and diagrams cannot be changed this way.").into(),
                    );
                };
                let before = declares(&before);
                (text.contains('\0') || (before.is_some() && before != declares(text)))
                    .then(|| tr("The new text declares something else.").to_owned())
            }
            Change::AddObject {
                device,
                kind,
                name,
                text,
            } => {
                let Some(target) = self.instances.iter().find(|d| d.id == *device) else {
                    return Some(tr("The device is no longer in the project.").into());
                };
                let Some(kind) = kind_of(kind) else {
                    return Some(format(
                        "Studio cannot add an object of the kind {}.",
                        &[kind],
                    ));
                };
                if !crate::objects::permitted(&target.entry.model.editor, kind, Language::St) {
                    return Some(tr("The device does not take this kind of object.").into());
                }
                if let Err(why) =
                    crate::add_device::valid_name(name, &self.object_names(Some(*device)))
                {
                    return Some(why.into());
                }
                let named = if kind == Kind::Gvl {
                    String::new()
                } else {
                    name.trim().to_ascii_uppercase()
                };
                (text.contains('\0') || declares(text) != Some((kind.keyword().into(), named)))
                    .then(|| tr("The new text declares something else.").to_owned())
            }
            Change::SetSettings { item, values, .. } => {
                let Some(Body::Settings(settings)) = self.engineering_body(item) else {
                    return Some(tr("It is no longer in the project.").into());
                };
                values
                    .iter()
                    .find_map(|(path, value)| match settings.setting(path) {
                        None => Some(format("There is no setting {}.", &[path])),
                        Some(setting) if setting.read_only => {
                            Some(format("The setting {} cannot be changed.", &[path]))
                        }
                        Some(setting) => setting.check(value).err(),
                    })
            }
        }
    }

    /// Adds an object whose `Change::AddObject` had no problem; gives its id.
    pub(crate) fn add_engineering_object(&mut self, device: u64, kind: Kind, name: &str, text: String) -> String {
        let mut object = Object::new(Some(device), name.trim().into(), kind, Language::St, "BOOL");
        object.source = text;
        let id = object_id(&object).unwrap_or_default();
        self.objects.push(object);
        id
    }

    pub(crate) fn set_engineering_text(&mut self, item: &str, text: String) {
        if let Some(at) = self.engineering_object(item) {
            self.objects[at].source = text;
        } else if let Some(device) = item
            .strip_prefix("main:")
            .and_then(|id| id.parse::<u64>().ok())
        {
            if self.main_owner == Some(device) {
                self.source = text;
            } else if let Some(device) = self.instances.iter_mut().find(|d| d.id == device) {
                device.main = text;
            }
        }
    }

    /// Makes the chosen changes that can be made and tells the extension.
    fn engineering_apply(&mut self, waiting: Waiting) {
        let (mut made, mut before) = (Vec::new(), Vec::new());
        let count = waiting.proposal.changes.len();
        for (index, change) in waiting.proposal.changes.into_iter().enumerate() {
            if !waiting.chosen[index] || self.change_problem(&change).is_some() {
                continue;
            }
            match change {
                Change::SetText { item, text, .. } => {
                    let Some(Body::Text(old)) = self.engineering_body(&item) else {
                        continue;
                    };
                    before.push(Before::Text {
                        now: hash(text.as_bytes()),
                        text: old,
                        item: item.clone(),
                    });
                    self.set_engineering_text(&item, text);
                }
                Change::AddObject {
                    device,
                    kind,
                    name,
                    text,
                } => {
                    let Some(kind) = kind_of(&kind) else { continue };
                    let now = hash(text.as_bytes());
                    let item = self.add_engineering_object(device, kind, &name, text);
                    before.push(Before::Added { item, now });
                }
                Change::SetSettings { item, values, .. } => {
                    let id = item
                        .strip_prefix("settings:")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0);
                    let Some(stored) = self.device_settings_mut(id) else {
                        continue;
                    };
                    let old = stored.set(values);
                    before.push(Before::Settings {
                        item,
                        values: old,
                        now: hash_settings(&stored.settings),
                    });
                }
            }
            made.push(index);
        }
        let outcome = match made.len() {
            0 => Outcome::Rejected,
            n if n == count => Outcome::Applied,
            _ => Outcome::Partly,
        };
        if !made.is_empty() {
            self.project_dirty = true;
            self.dirty_checked = None;
            self.project_message = format(
                "{}: {} ({} changes)",
                &[
                    &waiting.name,
                    &waiting.proposal.title,
                    &made.len().to_string(),
                ],
            );
            self.engineering.taken = Some(Taken {
                key: waiting.key.clone(),
                proposal: waiting.proposal.id,
                title: waiting.proposal.title,
                before,
            });
        }
        // The extension hears of the change first, so what it does next has the new hashes.
        self.engineering_tell();
        let decided = Decided {
            proposal: waiting.proposal.id,
            outcome,
            changes: made,
            text: String::new(),
        };
        self.engineering
            .send(&waiting.key, ToExtension::Decided(decided));
    }

    /// Takes the last proposal back, when nothing it changed is another since.
    fn engineering_undo(&mut self) {
        let Some(taken) = self.engineering.taken.take() else {
            return;
        };
        let same = taken.before.iter().all(|b| {
            let (Before::Text { item, now, .. }
            | Before::Added { item, now }
            | Before::Settings { item, now, .. }) = b;
            self.engineering_hash(item).as_ref() == Some(now)
        });
        if !same {
            self.project_message = tr("What the proposal changed has been changed again, so it cannot be taken back as a whole.").into();
            return;
        }
        for before in taken.before {
            match before {
                Before::Text { item, text, .. } => self.set_engineering_text(&item, text),
                Before::Added { item, .. } => {
                    if let Some(at) = self.engineering_object(&item) {
                        self.remove_added_object(at);
                    }
                }
                Before::Settings { item, values, .. } => {
                    let id = item
                        .strip_prefix("settings:")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0);
                    if let Some(stored) = self.device_settings_mut(id) {
                        stored.set(values);
                    }
                }
            }
        }
        self.project_dirty = true;
        self.dirty_checked = None;
        self.project_message = format("Taken back: {}", &[&taken.title]);
        self.engineering_tell();
        let decided = Decided {
            proposal: taken.proposal,
            outcome: Outcome::Undone,
            changes: Vec::new(),
            text: String::new(),
        };
        self.engineering
            .send(&taken.key, ToExtension::Decided(decided));
    }

    fn remove_added_object(&mut self, index: usize) {
        let remap = |tab| match tab {
            Tab::Object(i) if i == index => None,
            Tab::Object(i) if i > index => Some(Tab::Object(i - 1)),
            tab => Some(tab),
        };
        self.active = remap(self.active).unwrap_or(Tab::Main);
        self.tabs = self.tabs.iter().copied().filter_map(remap).collect();
        if !self.tabs.contains(&self.active) {
            self.tabs.push(self.active);
        }
        self.objects.remove(index);
        self.invalidate_object_locations();
    }

    pub(crate) fn ask_import(
        &mut self,
        kind: &str,
        path: &std::path::Path,
        into: Option<u32>,
        ctx: &egui::Context,
    ) {
        let Some((key, file)) = kind.rsplit_once('/') else {
            return;
        };
        if self.start_engineering(key, ctx) {
            let asked = Asked::Import {
                kind: kind.into(),
                into,
            };
            let (kind, path) = (file.to_owned(), path.display().to_string());
            self.engineering
                .ask(key, asked, |id| ToExtension::Import { id, kind, path });
        }
    }

    pub(crate) fn ask_export(&mut self, id: u32, path: &std::path::Path, ctx: &egui::Context) {
        let Some(stored) = self.device_settings(id).cloned() else {
            return;
        };
        let Some((key, file)) = stored.kind.rsplit_once('/') else {
            return;
        };
        if self.start_engineering(key, ctx) {
            let path = path.display().to_string();
            let (asked, kind) = (Asked::Export { path: path.clone() }, file.to_owned());
            self.engineering.ask(key, asked, |id| ToExtension::Export {
                id,
                kind,
                path,
                settings: stored.settings,
            });
        }
    }

    pub(crate) fn ask_check(&mut self, id: u32) {
        let Some(stored) = self.device_settings(id).cloned() else {
            return;
        };
        let Some((key, file)) = stored.kind.rsplit_once('/') else {
            return;
        };
        let (kind, item) = (file.to_owned(), format!("settings:{id}"));
        // Only the newest answer counts.
        if let Some(link) = self.engineering.links.iter_mut().find(|l| l.key == key) {
            link.asked
                .retain(|_, (asked, _)| *asked != Asked::Check { settings: id });
        }
        self.engineering
            .ask(key, Asked::Check { settings: id }, |id| {
                ToExtension::Check {
                    id,
                    kind,
                    item,
                    settings: stored.settings,
                }
            });
    }

    /// The installed extensions, under Tools in the project tree.
    pub(crate) fn engineering_rows(&mut self, ui: &mut egui::Ui, tools: &[Installed]) {
        for tool in tools {
            let link = self.engineering.links.iter().find(|l| l.key == tool.key);
            let running = link.is_some();
            let status = link.map(|l| l.status.clone()).filter(|s| !s.is_empty());
            let label =
                status.map_or_else(|| tool.name.clone(), |s| format!("{} ({s})", tool.name));
            let waiting = self
                .engineering
                .waiting
                .iter()
                .filter(|w| w.key == tool.key)
                .count();
            let badge = (waiting > 0).then(|| (waiting.to_string(), theme::accent()));
            let hover = match (&tool.program, running) {
                (Err(why), _) => why.clone(),
                (_, true) => format("{} is running. Its proposals are shown before anything is changed, unless you have chosen otherwise.", &[&tool.name]),
                _ => format!("{}\n{}", tool.description, tr("Click to start it.")),
            };
            let dot = if running {
                theme::success()
            } else {
                theme::muted()
            };
            let response = crate::tree_view::Row::new(crate::icons::Icon::Catalog, &label)
                .dot(Some(dot))
                .badge(badge)
                .show(ui)
                .on_hover_text(hover.trim());
            if response.clicked() {
                if waiting > 0 {
                    self.engineering.open = true;
                } else if !running {
                    let ctx = ui.ctx().clone();
                    self.start_engineering(&tool.key, &ctx);
                }
            }
            procerion_ui::menu::context(&response, |ui| {
                if running && ui.button(tr("Stopp")).clicked() {
                    self.stop_engineering(&tool.key);
                    procerion_ui::menu::close(ui);
                }
                if !running && ui.button(tr("Start")).clicked() {
                    let ctx = ui.ctx().clone();
                    self.start_engineering(&tool.key, &ctx);
                    procerion_ui::menu::close(ui);
                }
                let mut trusted = self.engineering.trusted().contains(&tool.key);
                if ui
                    .checkbox(&mut trusted, tr("Take its proposals without asking"))
                    .clicked()
                {
                    if let Err(error) = self.engineering.trust(&tool.key, trusted) {
                        self.project_message = error;
                    }
                }
            });
        }
    }

    /// The proposals waiting for the user.
    pub(crate) fn engineering_window(&mut self, ctx: &egui::Context) {
        if !self.engineering.open
            || (self.engineering.waiting.is_empty() && self.engineering.taken.is_none())
        {
            return;
        }
        let mut open = true;
        let mut waiting = std::mem::take(&mut self.engineering.waiting);
        let mut decision = None;
        let mut undo = false;
        let size = ctx.content_rect().size();
        egui::Window::new(tr("Proposed changes"))
            .open(&mut open)
            .default_width(680.0_f32.min(size.x - 60.))
            .max_height(size.y - 120.)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                if let Some(taken) = &self.engineering.taken {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format("Taken in: {}", &[&taken.title]));
                        undo = ui.button(tr("Angre")).clicked();
                    });
                }
                if waiting.is_empty() {
                    ui.label(tr("No proposals are waiting."));
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (index, one) in waiting.iter_mut().enumerate() {
                        ui.push_id(index, |ui| {
                            if let Some(take) = self.proposal_ui(ui, one) {
                                decision = Some((index, take));
                            }
                        });
                        ui.add_space(8.);
                    }
                });
            });
        let decided = decision.map(|(index, take)| (waiting.remove(index), take));
        self.engineering.waiting = waiting;
        match decided {
            Some((one, true)) => self.engineering_apply(one),
            Some((one, false)) => {
                let decided = Decided {
                    proposal: one.proposal.id,
                    outcome: Outcome::Rejected,
                    changes: Vec::new(),
                    text: String::new(),
                };
                self.engineering
                    .send(&one.key, ToExtension::Decided(decided));
            }
            None => {}
        }
        if undo {
            self.engineering_undo();
        }
        self.engineering.open =
            open && !(self.engineering.waiting.is_empty() && self.engineering.taken.is_none());
    }

    /// One proposal; true or false when the user has decided.
    fn proposal_ui(&mut self, ui: &mut egui::Ui, one: &mut Waiting) -> Option<bool> {
        let mut decision = None;
        let title = format!("{} · {}", one.name, one.proposal.title);
        procerion_ui::card(ui, &title, |ui| {
            let mut possible = 0;
            for (index, change) in one.proposal.changes.iter().enumerate() {
                let problem = self.change_problem(change);
                let (label, hover) = self.change_label(change);
                ui.horizontal_wrapped(|ui| {
                    let mut chosen = one.chosen[index] && problem.is_none();
                    let box_ =
                        ui.add_enabled(problem.is_none(), egui::Checkbox::new(&mut chosen, label));
                    if problem.is_none() {
                        one.chosen[index] = chosen;
                        possible += usize::from(chosen);
                    }
                    if !hover.is_empty() {
                        box_.on_hover_text(hover);
                    }
                    if let Some(problem) = problem {
                        ui.colored_label(theme::warning(), problem);
                    }
                });
                egui::CollapsingHeader::new(tr("Show the change"))
                    .id_salt(index)
                    .default_open(one.proposal.changes.len() <= 3)
                    .show(ui, |ui| self.change_ui(ui, change));
            }
            let mut trusted = self.engineering.trusted().contains(&one.key);
            let about = tr("Changes that fit the project are then made at once and can be taken back. Only the project changes: nothing is uploaded.");
            if ui
                .checkbox(&mut trusted, tr("Take its proposals without asking"))
                .on_hover_text(about)
                .clicked()
            {
                if let Err(error) = self.engineering.trust(&one.key, trusted) {
                    self.project_message = error;
                }
            }
            procerion_ui::dialog_buttons(ui, |ui| {
                let take = format("Take in {}", &[&possible.to_string()]);
                if procerion_ui::primary(ui, possible > 0, &take).clicked() {
                    decision = Some(true);
                }
                if ui.button(tr("Reject")).clicked() {
                    decision = Some(false);
                }
            });
        });
        decision
    }

    fn change_label(&self, change: &Change) -> (String, String) {
        let device = |id: Option<u64>| {
            id.and_then(|id| self.instances.iter().find(|d| d.id == id))
                .map(|d| d.name.clone())
                .unwrap_or_default()
        };
        match change {
            Change::AddObject {
                device: id,
                kind,
                name,
                ..
            } => {
                let kind = kind_of(kind).map_or(kind.as_str(), |k| tr(k.label()));
                (format("New: {} ({})", &[name, kind]), device(Some(*id)))
            }
            Change::SetText { item, .. } => {
                let mut parts = item.splitn(3, ':').skip(1);
                let id = parts.next().and_then(|id| id.parse().ok());
                (parts.next().unwrap_or("Main").to_owned(), device(id))
            }
            Change::SetSettings { item, values, .. } => {
                let id = item
                    .strip_prefix("settings:")
                    .and_then(|id| id.parse().ok())
                    .unwrap_or(0);
                let name = self
                    .device_settings(id)
                    .map_or(item.as_str(), |s| s.settings.name.as_str());
                (
                    format("{}: settings ({})", &[name, &values.len().to_string()]),
                    String::new(),
                )
            }
        }
    }

    fn change_ui(&self, ui: &mut egui::Ui, change: &Change) {
        const LINES: usize = 200;
        let code = |ui: &mut egui::Ui, sign: &str, lines: &[&str], color| {
            let mut text = lines
                .iter()
                .take(LINES)
                .map(|l| format!("{sign} {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            if lines.len() > LINES {
                text.push_str(&format(
                    "\n… and {} lines more",
                    &[&(lines.len() - LINES).to_string()],
                ));
            }
            if !text.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(text).monospace().color(color)).wrap());
            }
        };
        match change {
            Change::AddObject { text, .. } => {
                code(ui, "+", &text.lines().collect::<Vec<_>>(), theme::success())
            }
            Change::SetText { item, text, .. } => {
                let Some(Body::Text(before)) = self.engineering_body(item) else {
                    return;
                };
                let (line, old, new) = difference(&before, text);
                procerion_ui::note(ui, format("From line {}", &[&line.to_string()]));
                code(ui, "−", &old, theme::error());
                code(ui, "+", &new, theme::success());
            }
            Change::SetSettings { item, values, .. } => {
                let Some(Body::Settings(settings)) = self.engineering_body(item) else {
                    return;
                };
                egui::Grid::new("settings")
                    .num_columns(3)
                    .striped(true)
                    .show(ui, |ui| {
                        for (path, value) in values.iter().take(LINES) {
                            ui.label(path);
                            let before = settings.setting(path).map_or("", |s| s.value.as_str());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(before)
                                        .monospace()
                                        .color(theme::error()),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(value)
                                        .monospace()
                                        .color(theme::success()),
                                )
                                .wrap(),
                            );
                            ui.end_row();
                        }
                    });
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An extension played by the test: what Studio sent, and a way to answer.
    pub(crate) struct Played {
        pub(crate) from_studio: mpsc::Receiver<ToExtension>,
        to_studio: mpsc::Sender<Result<FromExtension, String>>,
    }

    impl Played {
        pub(crate) fn new(studio: &mut Studio, key: &str) -> Self {
            let (out, from_studio) = mpsc::channel();
            let (to_studio, inbox) = mpsc::channel();
            studio.engineering.links.push(Link {
                key: key.into(),
                name: "Example".into(),
                child: None,
                out,
                inbox,
                started: Instant::now(),
                ready: false,
                status: String::new(),
                told: None,
                asked: BTreeMap::new(),
            });
            let played = Self {
                from_studio,
                to_studio,
            };
            played.say(studio, FromExtension::Ready { format: FORMAT });
            played
        }
        pub(crate) fn say(&self, studio: &mut Studio, message: FromExtension) {
            self.to_studio.send(Ok(message)).unwrap();
            studio.engineering.looked = None;
            studio.engineering_tick(&egui::Context::default());
        }
        fn heard(&self) -> Vec<ToExtension> {
            self.from_studio.try_iter().collect()
        }
        fn project(&self, studio: &mut Studio) -> Overview {
            self.say(studio, FromExtension::Project { id: 1 });
            match self.heard().pop() {
                Some(ToExtension::Project { id: 1, project }) => project,
                other => panic!("{other:?}"),
            }
        }
    }

    fn studio() -> Studio {
        crate::template_brewing::studio()
    }

    fn propose(id: u64, changes: Vec<Change>) -> FromExtension {
        FromExtension::Propose(Proposal {
            id,
            title: "Tags".into(),
            changes,
        })
    }

    #[test]
    fn a_proposal_waits_is_taken_in_and_taken_back() {
        let mut studio = studio();
        let played = Played::new(&mut studio, "org.example/link");
        let project = played.project(&mut studio);
        let device = project.devices[0].id;
        let main = project
            .items
            .iter()
            .find(|i| i.id == format!("main:{device}"))
            .unwrap()
            .clone();
        assert!(project
            .items
            .iter()
            .any(|i| i.id.starts_with("object:") && i.kind == "function_block" && !i.read_only));
        played.say(
            &mut studio,
            FromExtension::Read {
                id: 2,
                items: vec![main.id.clone(), "main:99".into()],
            },
        );
        let Some(ToExtension::Items { items, .. }) = played.heard().pop() else {
            panic!()
        };
        assert_eq!(items.len(), 1);
        assert_eq!(
            (&items[0].hash, &items[0].body),
            (&main.hash, &Body::Text(studio.source.clone()))
        );

        let (before, objects) = (studio.source.clone(), studio.objects.len());
        let text = format!("{before}\n(* from the drawing *)\n");
        let changes = vec![
            Change::SetText {
                item: main.id.clone(),
                hash: main.hash.clone(),
                text: text.clone(),
            },
            Change::AddObject {
                device,
                kind: "gvl".into(),
                name: "GVL_Tags".into(),
                text: "VAR_GLOBAL\n    Pump : BOOL;\nEND_VAR\n".into(),
            },
        ];
        played.say(&mut studio, propose(7, changes));
        assert_eq!(
            (studio.engineering.waiting.len(), &studio.source),
            (1, &before)
        );
        assert!(played.heard().is_empty());

        let one = studio.engineering.waiting.remove(0);
        studio.engineering_apply(one);
        assert_eq!((&studio.source, studio.objects.len()), (&text, objects + 1));
        let heard = played.heard();
        let ToExtension::Changed(changed) = &heard[0] else {
            panic!("{heard:?}")
        };
        assert!(changed
            .items
            .iter()
            .any(|i| i.id == main.id && i.hash != main.hash));
        assert!(
            matches!(&heard[1], ToExtension::Decided(d) if d.outcome == Outcome::Applied && d.changes == [0, 1])
        );

        studio.engineering_undo();
        assert_eq!((&studio.source, studio.objects.len()), (&before, objects));
        assert!(
            matches!(played.heard().pop(), Some(ToExtension::Decided(d)) if d.outcome == Outcome::Undone)
        );
    }

    #[test]
    fn a_change_from_an_older_reading_is_never_written_over_the_users() {
        let mut studio = studio();
        let played = Played::new(&mut studio, "org.example/link");
        let project = played.project(&mut studio);
        let main = project
            .items
            .iter()
            .find(|i| i.id.starts_with("main:"))
            .unwrap()
            .clone();
        studio.engineering.trust("org.example/link", true).unwrap();
        studio.source.push_str("\n(* mine *)\n");
        let mine = studio.source.clone();
        // Trusted, and still it waits: the user's edit came between.
        let change = |hash: &str, text: &str| Change::SetText {
            item: main.id.clone(),
            hash: hash.into(),
            text: text.into(),
        };
        played.say(
            &mut studio,
            propose(1, vec![change(&main.hash, "PROGRAM Main\nEND_PROGRAM\n")]),
        );
        assert_eq!(
            (studio.engineering.waiting.len(), &studio.source),
            (1, &mine)
        );
        // Made from the text as it is now, it goes straight in, replacing the waiting one.
        let now = studio.engineering_hash(&main.id).unwrap();
        let newer = format!("{mine}(* theirs *)\n");
        played.say(&mut studio, propose(1, vec![change(&now, &newer)]));
        assert_eq!(
            (studio.engineering.waiting.len(), &studio.source),
            (0, &newer)
        );
        // Changed again by the user: taking it back would lose that.
        studio.source.push_str("(* mine again *)");
        let mine = studio.source.clone();
        studio.engineering_undo();
        assert_eq!(studio.source, mine);
    }

    #[test]
    fn what_does_not_fit_is_said_and_not_done() {
        let mut studio = studio();
        let played = Played::new(&mut studio, "org.example/link");
        let project = played.project(&mut studio);
        let device = project.devices[0].id;
        let block = project
            .items
            .iter()
            .find(|i| i.kind == "function_block")
            .unwrap();
        let add = |kind: &str, name: &str, text: &str| Change::AddObject {
            device,
            kind: kind.into(),
            name: name.into(),
            text: text.into(),
        };
        for change in [
            Change::SetText {
                item: block.id.clone(),
                hash: block.hash.clone(),
                text: "FUNCTION_BLOCK Other\nEND_FUNCTION_BLOCK\n".into(),
            },
            Change::SetText {
                item: "object:1:Nothing".into(),
                hash: String::new(),
                text: String::new(),
            },
            add("gvl", "Main", "VAR_GLOBAL\nEND_VAR\n"),
            add("program", "Pump", "PROGRAM Pumps\nEND_PROGRAM\n"),
            add("method", "Run", "METHOD Run\nEND_METHOD\n"),
            Change::AddObject {
                device: 99,
                kind: "gvl".into(),
                name: "G".into(),
                text: "VAR_GLOBAL\nEND_VAR\n".into(),
            },
        ] {
            assert!(studio.change_problem(&change).is_some(), "{change:?}");
        }
        assert_eq!(
            studio.change_problem(&add(
                "program",
                "Pump",
                "(* new *)\nPROGRAM Pump\nEND_PROGRAM\n"
            )),
            None
        );
        // An empty proposal, and one item twice, are refused without the user.
        played.say(&mut studio, propose(1, Vec::new()));
        let twice = Change::SetText {
            item: block.id.clone(),
            hash: block.hash.clone(),
            text: String::new(),
        };
        played.say(&mut studio, propose(2, vec![twice.clone(), twice]));
        assert!(studio.engineering.waiting.is_empty());
        let heard = played.heard();
        assert_eq!(heard.len(), 2);
        assert!(heard.iter().all(|m| matches!(m, ToExtension::Decided(d) if d.outcome == Outcome::Rejected && !d.text.is_empty())));
    }

    #[test]
    fn the_lines_that_differ_stand_alone() {
        assert_eq!(
            difference("a\nb\nc", "a\nx\ny\nc"),
            (2, vec!["b"], vec!["x", "y"])
        );
        assert_eq!(difference("a\na", "a\na\na"), (3, vec![], vec!["a"]));
    }

    /// The real example program over its pipes: node examples/packages/device-settings-example/build.mjs
    #[test]
    #[ignore = "needs the built example package and PROCERION_PACKAGES = examples/packages"]
    fn the_example_extension_reads_checks_and_proposes() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("procerion-example-relay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, out) = (dir.join("feeder.relay"), dir.join("out.relay"));
        let text = include_str!("../../../examples/adapters/example-relay/feeder.relay");
        std::fs::write(&file, text).unwrap();
        let until = |studio: &mut Studio, done: &dyn Fn(&Studio) -> bool| {
            let start = Instant::now();
            while !done(studio) {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{}",
                    studio.project_message
                );
                std::thread::sleep(Duration::from_millis(20));
                studio.engineering_tick(&ctx);
            }
        };
        let kind = "org.example.relay/relay/relay";
        studio.ask_import(kind, &file, None, &egui::Context::default());
        until(&mut studio, &|s| {
            s.device_settings(1).is_some() && !s.engineering.waiting.is_empty()
        });
        let one = studio.engineering.waiting.remove(0);
        studio.engineering_apply(one);
        assert!(studio
            .objects
            .iter()
            .any(|o| o.name == "GVL_Feeder_1" && o.source.contains("5.00")));
        // A new pickup in the relay's settings reaches the program's constants.
        studio
            .device_settings_mut(1)
            .unwrap()
            .set([("GROUP1/50P1P".to_owned(), "7.50".to_owned())].into());
        until(&mut studio, &|s| !s.engineering.waiting.is_empty());
        let one = studio.engineering.waiting.remove(0);
        studio.engineering_apply(one);
        assert!(studio
            .objects
            .iter()
            .any(|o| o.name == "GVL_Feeder_1" && o.source.contains("7.50")));
        studio
            .device_settings_mut(1)
            .unwrap()
            .set([("GROUP1/TR".to_owned(), "50P1T OR NOTHING".to_owned())].into());
        studio.ask_check(1);
        until(&mut studio, &|s| s.engineering.checks.contains_key(&1));
        assert_eq!(
            studio.engineering.checks[&1].problems[0].setting,
            "GROUP1/TR"
        );
        studio.ask_export(1, &out, &egui::Context::default());
        until(&mut studio, &|_| out.exists());
        assert!(std::fs::read_to_string(&out)
            .unwrap()
            .contains("50P1P=7.50"));
        studio.engineering.close_all();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
