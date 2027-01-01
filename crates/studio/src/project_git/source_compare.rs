//! Text source snapshots, independent of runtime/device installation.
use eframe::egui;
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize)]
struct Project {
    schema_version: u32,
    main: String,
    #[serde(default)]
    devices: Vec<Device>,
    #[serde(default)]
    objects: Vec<Object>,
    information: Option<Information>,
}
#[derive(Deserialize)]
struct Information {
    #[serde(default)]
    device_settings: Vec<crate::device_settings::Stored>,
}
#[derive(Deserialize)]
struct Device {
    id: u64,
    name: String,
    main: Option<String>,
}
#[derive(Deserialize)]
struct Object {
    owner: Option<u64>,
    name: String,
    kind: crate::objects::Kind,
    /// The function block, class or interface of a method or property (Studio 0.999.168): two
    /// blocks may each have a method of the same name.
    #[serde(default)]
    parent: Option<String>,
    language: crate::objects::Language,
    source: String,
    #[serde(default)]
    declarations: String,
    #[serde(default)]
    sfc: Option<crate::sfc::Chart>,
}
type Key = (Option<u64>, String, String);
struct Source {
    label: String,
    text: String,
    /// The scope (project or controller), the name as written and the kind, for the label of a
    /// rename.
    scope: String,
    name: String,
    kind: String,
}
#[derive(Debug)]
pub(super) struct Text {
    source: String,
    lines: Vec<String>,
    truncated: bool,
}
impl Text {
    fn new(source: String) -> Self {
        let mut all = source.lines();
        let lines = all.by_ref().take(10000).map(super::display_line).collect();
        let truncated = all.next().is_some();
        Self {
            source,
            lines,
            truncated,
        }
    }
}
#[derive(Debug)]
pub(super) struct Change {
    /// The identity of an added or changed source and its name as written, for pairing renames.
    key: Option<Key>,
    name: String,
    pub(super) label: String,
    pub(super) status: &'static str,
    before: Option<Text>,
    after: Option<Text>,
}
fn extract(text: Option<&str>) -> Result<BTreeMap<Key, Source>, String> {
    let Some(text) = text else {
        return Ok(BTreeMap::new());
    };
    if text.len() as u64 > plc_studio::visu_project::MAX_PROJECT_BYTES {
        return Err("Project source overview is limited to 64 MiB per version.".into());
    }
    let project: Project =
        toml::from_str(text).map_err(|e| format!("Could not read project sources: {e}"))?;
    if !(1..=plc_studio::visu_project::PROJECT_SCHEMA).contains(&project.schema_version) {
        return Err("Unsupported project schema for source overview.".into());
    }
    if project.devices.len() + project.objects.len() > 2048 {
        return Err("Source overview supports up to 2048 devices and objects.".into());
    }
    let mut owners = BTreeMap::new();
    for device in &project.devices {
        if device.name.chars().count() > 512 {
            return Err("Controller names are limited to 512 characters.".into());
        }
        if device.id == 0 || owners.insert(device.id, device.name.clone()).is_some() {
            return Err("Duplicate or invalid controller ID in project source overview.".into());
        }
    }
    let mut result = BTreeMap::new();
    let mut source_bytes = 0usize;
    let mut insert =
        |owner: Option<u64>, kind: String, name: String, source: String| -> Result<(), String> {
            if name.chars().count() > 512 {
                return Err("Source names are limited to 512 characters.".into());
            }
            source_bytes = source_bytes
                .checked_add(source.len())
                .ok_or("Source size overflow")?;
            if source_bytes > 32 * 1024 * 1024 {
                return Err("Decoded source overview exceeds the 32 MiB limit.".into());
            }
            let scope = match owner {
                None => "Project".to_owned(),
                Some(id) => owners
                    .get(&id)
                    .cloned()
                    .ok_or("A source refers to a missing controller")?,
            };
            let key = (owner, kind.clone(), name.to_ascii_lowercase());
            let label = format!("{scope} · {name} · {kind}");
            if result
                .insert(
                    key,
                    Source {
                        label,
                        text: source,
                        scope,
                        name,
                        kind,
                    },
                )
                .is_some()
            {
                return Err("Ambiguous duplicate source identity in project.".into());
            }
            Ok(())
        };
    insert(None, "Main".into(), "Main".into(), project.main.clone())?;
    for device in project.devices {
        let main = if project.schema_version == 1 {
            project.main.clone()
        } else {
            device.main.ok_or("Controller Main source is missing")?
        };
        insert(Some(device.id), "Main".into(), "Main".into(), main)?;
    }
    for stored in project.information.into_iter().flat_map(|i| i.device_settings) {
        // Two devices may have the same name; the number tells them apart.
        let name = format!("{} #{}", stored.settings.name, stored.id);
        insert(None, "Device settings".into(), name, crate::device_settings::text(&stored.settings))?;
    }
    for object in project.objects {
        let name = match &object.parent {
            Some(parent) => format!("{parent}.{}", object.name),
            None => object.name,
        };
        match object.language {
            crate::objects::Language::St => {
                insert(object.owner, object.kind.label().to_owned(), name, object.source)?
            }
            crate::objects::Language::Fbd | crate::objects::Language::Ld => insert(
                object.owner,
                format!("{} declarations", object.language.id().to_ascii_uppercase()),
                name,
                object.declarations,
            )?,
            // An SFC object compares as its declarations and its chart written out as text, a
            // line per step, action and transition (Studio 0.999.279; before it was left out).
            crate::objects::Language::Sfc => {
                insert(object.owner, "SFC declarations".into(), name.clone(), object.declarations)?;
                if let Some(chart) = &object.sfc {
                    insert(object.owner, "SFC chart".into(), name, sfc_text(chart))?;
                }
            }
            _ => continue,
        }
    }
    Ok(result)
}
/// An SFC chart as text for a line-by-line comparison: steps in their order with their actions,
/// then the transitions in priority order with the names of their steps, macro steps indented
/// with their own chart. Ids and layout offsets are left out: they change nothing the chart does.
pub(super) fn sfc_text(chart: &crate::sfc::Chart) -> String {
    let mut out = String::new();
    write_chart(&mut out, chart, 0);
    out
}

fn write_chart(out: &mut String, chart: &crate::sfc::Chart, depth: usize) {
    use std::fmt::Write;
    let pad = "    ".repeat(depth);
    let names: BTreeMap<u32, &str> = chart.steps.iter().map(|s| (s.id, s.name.as_str())).collect();
    let list = |ids: &[u32]| {
        ids.iter()
            .map(|id| names.get(id).copied().unwrap_or("?"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !chart.reset.trim().is_empty() {
        let _ = writeln!(out, "{pad}RESET {}", chart.reset.trim());
    }
    for step in &chart.steps {
        let word = match (step.initial, step.body.is_some()) {
            (true, _) => "INITIAL_STEP",
            (false, true) => "MACRO_STEP",
            (false, false) => "STEP",
        };
        let _ = writeln!(out, "{pad}{word} {}", step.name);
        for line in step.comment.lines() {
            let _ = writeln!(out, "{pad}    (* {line} *)");
        }
        for action in &step.actions {
            let time = if action.qualifier.timed() { format!(", T#{}ms", action.time_ms) } else { String::new() };
            let qualifier = action.qualifier.label();
            match &action.target {
                crate::sfc::Target::Variable(variable) => {
                    let _ = writeln!(out, "{pad}    {qualifier}{time}: {variable}");
                }
                crate::sfc::Target::Code(code) => {
                    let _ = writeln!(out, "{pad}    {qualifier}{time}: code");
                    for line in code.lines() {
                        let _ = writeln!(out, "{pad}        {line}");
                    }
                }
            }
        }
        if let Some(body) = &step.body {
            write_chart(out, body, depth + 1);
        }
    }
    for (priority, transition) in chart.transitions.iter().enumerate() {
        let _ = writeln!(
            out,
            "{pad}TRANSITION {} FROM {} TO {} := {}",
            priority + 1,
            list(&transition.from),
            list(&transition.to),
            transition.condition.trim()
        );
        for line in transition.comment.lines() {
            let _ = writeln!(out, "{pad}    (* {line} *)");
        }
    }
}

pub(super) fn compare(before: Option<&str>, after: Option<&str>) -> Result<Vec<Change>, String> {
    let mut before = extract(before)?;
    let mut result = Vec::new();
    for (key, new) in extract(after)? {
        let old = before.remove(&key);
        if old.as_ref().is_some_and(|old| old.text == new.text) {
            continue;
        }
        result.push(Change {
            key: Some(key),
            name: new.name,
            label: new.label,
            status: if old.is_some() { "Changed" } else { "Added" },
            before: old.map(|old| Text::new(old.text)),
            after: Some(Text::new(new.text)),
        });
    }
    // A source removed under one name and added under another of the same kind and controller
    // is a rename when most of its lines are the same (Studio 0.999.286; there are no object
    // ids in the project file).
    let added: Vec<usize> = result.iter().enumerate().filter(|(_, c)| c.status == "Added").map(|(i, _)| i).collect();
    let mut gone: Vec<(Key, Source)> = before.into_iter().collect();
    let mut pairs = Vec::new();
    for (g, (key, old)) in gone.iter().enumerate() {
        for &a in &added {
            let new = &result[a];
            let Some(new_key) = &new.key else { continue };
            if new_key.0 != key.0 || new_key.1 != key.1 {
                continue;
            }
            let (new_name, new_text) = (new.name.as_str(), new.after.as_ref().map_or("", |t| t.source.as_str()));
            let similar = similarity(&without_name(&old.text, &old.name), &without_name(new_text, new_name));
            if similar >= RENAME_SIMILARITY {
                pairs.push((similar, g, a));
            }
        }
    }
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
    let (mut taken_old, mut taken_new) = (vec![false; gone.len()], vec![false; result.len()]);
    for (_, g, a) in pairs {
        if taken_old[g] || taken_new[a] {
            continue;
        }
        taken_old[g] = true;
        taken_new[a] = true;
        let old = &gone[g].1;
        let change = &mut result[a];
        change.label = format!("{} · {} → {} · {}", old.scope, old.name, change.name, old.kind);
        change.status = "Renamed";
        change.before = Some(Text::new(old.text.clone()));
    }
    let mut index = 0;
    gone.retain(|_| {
        index += 1;
        !taken_old[index - 1]
    });
    for (_, old) in gone {
        result.push(Change {
            key: None,
            name: old.name,
            label: old.label,
            status: "Removed",
            before: Some(Text::new(old.text)),
            after: None,
        });
    }
    result.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(result)
}
/// How much of two sources must be the same for a removed and an added source to be one renamed.
const RENAME_SIMILARITY: f64 = 0.6;
/// A source with its own name (each part of a method's "Block.Method") written as a placeholder,
/// so a renamed source compares as the same text.
fn without_name(text: &str, name: &str) -> String {
    let parts: Vec<String> = name.split('.').filter(|p| !p.is_empty()).map(str::to_ascii_lowercase).collect();
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if parts.iter().any(|p| *p == word.to_ascii_lowercase()) {
            out.push('\u{1}');
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}
/// The share of lines two texts have in common (trimmed, blank lines and lines of keywords alone
/// left out), 0 to 1.
fn similarity(a: &str, b: &str) -> f64 {
    let lines = |t: &str| -> BTreeMap<String, usize> {
        let mut all = BTreeMap::new();
        // Lines of keywords alone (VAR, END_VAR, the heading with the name left out) are in
        // every block; they would make any two small blocks alike.
        for line in t.lines().map(str::trim).filter(|l| l.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| !w.is_empty() && !st_language::KEYWORDS.contains(&w.to_ascii_uppercase().as_str()))) {
            *all.entry(line.to_owned()).or_insert(0) += 1;
        }
        all
    };
    let (x, y) = (lines(a), lines(b));
    let total: usize = x.values().sum::<usize>() + y.values().sum::<usize>();
    if total == 0 {
        return if a.trim() == b.trim() { 1. } else { 0. };
    }
    let common: usize = x.iter().map(|(line, n)| (*n).min(y.get(line).copied().unwrap_or(0))).sum();
    2. * common as f64 / total as f64
}
/// The status as the comparison shows it, in the language of the UI.
pub(super) fn shown_status(status: &'static str) -> &'static str {
    crate::i18n::tr(match status {
        "Changed" => "Endret",
        "Added" => "Lagt til",
        "Removed" => "Fjernet",
        "Renamed" => "Omdøpt",
        other => other,
    })
}
impl Change {
    pub(super) fn texts(&self) -> (String, String) {
        (
            self.before
                .as_ref()
                .map(|text| text.source.clone())
                .unwrap_or_default(),
            self.after
                .as_ref()
                .map(|text| text.source.clone())
                .unwrap_or_default(),
        )
    }
}
#[derive(Clone, Copy, Debug)]
struct Hunk {
    before: Option<usize>,
    after: Option<usize>,
    before_start: usize,
    after_start: usize,
    removed: usize,
    added: usize,
    aligned_row: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct AlignedRow {
    before: Option<usize>,
    after: Option<usize>,
}
#[derive(Clone, Copy, Default)]
struct Navigation {
    selected: usize,
    initialized: bool,
}
#[derive(Debug)]
pub(super) struct Highlight {
    id: String,
    patch: String,
    hunks: Vec<Hunk>,
    aligned: Vec<AlignedRow>,
    before: Vec<bool>,
    after: Vec<bool>,
    removed: usize,
    added: usize,
}
struct TemporarySources(std::path::PathBuf);
impl TemporarySources {
    fn new() -> Result<Self, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "procerion-source-diff-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}
impl Drop for TemporarySources {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("before.st"));
        let _ = std::fs::remove_file(self.0.join("after.st"));
        let _ = std::fs::remove_dir(&self.0);
    }
}
fn align_rows(hunks: &mut [Hunk], before: usize, after: usize) -> Result<Vec<AlignedRow>, String> {
    fn append(
        rows: &mut Vec<AlignedRow>,
        left: usize,
        right: usize,
        removed: usize,
        added: usize,
        before_limit: usize,
        after_limit: usize,
    ) -> Result<(), String> {
        let visible_left = removed.min(before_limit.saturating_sub(left));
        let visible_right = added.min(after_limit.saturating_sub(right));
        let count = visible_left.max(visible_right);
        if rows.len() + count > 20000 {
            return Err("Aligned source view exceeds its row limit.".into());
        }
        for offset in 0..count {
            rows.push(AlignedRow {
                before: (offset < visible_left).then(|| left + offset),
                after: (offset < visible_right).then(|| right + offset),
            });
        }
        Ok(())
    }
    let mut rows = Vec::new();
    let (mut left, mut right) = (0usize, 0usize);
    for hunk in hunks {
        let gap_left = hunk
            .before_start
            .checked_sub(left)
            .ok_or("Overlapping source diff hunks")?;
        let gap_right = hunk
            .after_start
            .checked_sub(right)
            .ok_or("Overlapping source diff hunks")?;
        if gap_left != gap_right {
            return Err("Source diff context lengths do not match.".into());
        }
        append(
            &mut rows,
            left,
            right,
            gap_left,
            gap_right,
            before.min(10000),
            after.min(10000),
        )?;
        let first = rows.len();
        append(
            &mut rows,
            hunk.before_start,
            hunk.after_start,
            hunk.removed,
            hunk.added,
            before.min(10000),
            after.min(10000),
        )?;
        hunk.aligned_row = (rows.len() > first).then_some(first);
        left = hunk.before_start + hunk.removed;
        right = hunk.after_start + hunk.added;
    }
    let tail_left = before.checked_sub(left).ok_or("Invalid source diff tail")?;
    let tail_right = after.checked_sub(right).ok_or("Invalid source diff tail")?;
    if tail_left != tail_right {
        return Err("Source diff tail lengths do not match.".into());
    }
    append(
        &mut rows,
        left,
        right,
        tail_left,
        tail_right,
        before.min(10000),
        after.min(10000),
    )?;
    Ok(rows)
}
fn parse_highlight(patch: &str, before: usize, after: usize) -> Result<Highlight, String> {
    let mut result = Highlight {
        id: String::new(),
        patch: patch.to_owned(),
        hunks: Vec::new(),
        aligned: Vec::new(),
        before: vec![false; before.min(10000)],
        after: vec![false; after.min(10000)],
        removed: 0,
        added: 0,
    };
    for line in patch.lines().filter(|line| line.starts_with("@@ ")) {
        let header = line
            .strip_prefix("@@ ")
            .and_then(|line| line.split_once(" @@"))
            .map(|(header, _)| header)
            .ok_or("Invalid source diff hunk")?;
        let fields: Vec<_> = header.split_whitespace().collect();
        if fields.len() != 2 {
            return Err("Invalid source diff ranges".into());
        }
        let mut targets = [None, None];
        let mut starts = [0usize; 2];
        let mut lengths = [0usize; 2];
        for (side, (field, prefix, total, mask, count)) in [
            (
                fields[0],
                '-',
                before,
                &mut result.before,
                &mut result.removed,
            ),
            (fields[1], '+', after, &mut result.after, &mut result.added),
        ]
        .into_iter()
        .enumerate()
        {
            let range = field
                .strip_prefix(prefix)
                .ok_or("Invalid source diff range prefix")?;
            let (start, length) = range.split_once(',').unwrap_or((range, "1"));
            let start: usize = start.parse().map_err(|_| "Invalid source diff start")?;
            let length: usize = length.parse().map_err(|_| "Invalid source diff length")?;
            lengths[side] = length;
            if length == 0 {
                starts[side] = start;
                if start > total {
                    return Err("Source diff anchor exceeds source length".into());
                }
                targets[side] = total.checked_sub(1).map(|last| start.min(last));
                continue;
            }
            let first = start
                .checked_sub(1)
                .ok_or("Invalid zero source diff start")?;
            targets[side] = Some(first);
            starts[side] = first;
            let end = first
                .checked_add(length)
                .ok_or("Source diff range overflow")?;
            if end > total {
                return Err("Source diff range exceeds source length".into());
            }
            *count = count
                .checked_add(length)
                .ok_or("Source diff count overflow")?;
            let visible_end = end.min(mask.len());
            if first < visible_end {
                mask[first..visible_end].fill(true);
            }
        }
        result.hunks.push(Hunk {
            before: targets[0],
            after: targets[1],
            before_start: starts[0],
            after_start: starts[1],
            removed: lengths[0],
            added: lengths[1],
            aligned_row: None,
        });
    }
    result.aligned = align_rows(&mut result.hunks, before, after)?;
    Ok(result)
}
pub(super) fn highlight(before: &str, after: &str) -> Result<Highlight, String> {
    if before.len() > 16 * 1024 * 1024 || after.len() > 16 * 1024 * 1024 {
        return Err("Line comparison supports up to 16 MiB per source.".into());
    }
    let files = TemporarySources::new()?;
    std::fs::write(files.0.join("before.st"), before).map_err(|e| e.to_string())?;
    std::fs::write(files.0.join("after.st"), after).map_err(|e| e.to_string())?;
    let mut command = super::git(&files.0);
    command.args([
        "diff",
        "--no-index",
        "--text",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--unified=0",
        "--inter-hunk-context=0",
        "--",
        "before.st",
        "after.st",
    ]);
    let output = super::run_limited(
        command,
        std::time::Instant::now() + std::time::Duration::from_secs(10),
        4 * 1024 * 1024,
    )?;
    if !matches!(output.code, 0 | 1) {
        return Err(format!(
            "Source line comparison failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let patch = super::text(output.stdout)?;
    let mut result = parse_highlight(&patch, before.lines().count(), after.lines().count())?;
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update((before.len() as u64).to_le_bytes());
    digest.update(before.as_bytes());
    digest.update(after.as_bytes());
    result.id = format!("{:x}", digest.finalize());
    Ok(result)
}
// A bounded, Unicode-safe replacement span: retain equal edges, emphasize the middle.
// Paired replacement rows are positional; this does not claim semantic token matching.
fn changed_span(line: &str, other: &str) -> std::ops::Range<usize> {
    let prefix = line
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    let suffix = line[prefix..]
        .chars()
        .rev()
        .zip(other[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    prefix..line.len() - suffix
}
fn source_line_job(
    index: usize,
    line: &str,
    other: Option<&str>,
    marked: bool,
    before: bool,
    normal: egui::Color32,
    font_id: egui::FontId,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let color = if !marked {
        normal
    } else if before {
        crate::theme::error()
    } else {
        crate::theme::success()
    };
    let background = if !marked {
        egui::Color32::TRANSPARENT
    } else if crate::theme::light() {
        if before {
            egui::Color32::from_rgb(255, 238, 240)
        } else {
            egui::Color32::from_rgb(235, 248, 238)
        }
    } else if before {
        egui::Color32::from_rgb(75, 30, 35)
    } else {
        egui::Color32::from_rgb(25, 65, 40)
    };
    let format = egui::TextFormat {
        font_id,
        color,
        background,
        ..Default::default()
    };
    job.append(&format!("{:>4}  ", index + 1), 0., format.clone());
    let span = if marked {
        other
            .map(|other| changed_span(line, other))
            .unwrap_or(0..line.len())
    } else {
        0..0
    };
    job.append(&line[..span.start], 0., format.clone());
    let mut emphasis = format.clone();
    emphasis.background = if crate::theme::light() {
        if before {
            egui::Color32::from_rgb(255, 211, 218)
        } else {
            egui::Color32::from_rgb(198, 235, 208)
        }
    } else if before {
        egui::Color32::from_rgb(125, 40, 50)
    } else {
        egui::Color32::from_rgb(35, 100, 55)
    };
    job.append(&line[span.clone()], 0., emphasis);
    job.append(&line[span.end..], 0., format);
    job
}
fn changed_rows(highlight: &Highlight) -> Vec<usize> {
    highlight
        .aligned
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let changed = row
                .before
                .and_then(|line| highlight.before.get(line))
                .copied()
                .unwrap_or(false)
                || row
                    .after
                    .and_then(|line| highlight.after.get(line))
                    .copied()
                    .unwrap_or(false);
            changed.then_some(index)
        })
        .collect()
}
fn change_shortcut(ctx: &egui::Context, active: bool) -> i8 {
    if !active || ctx.egui_wants_keyboard_input() {
        return 0;
    }
    ctx.input_mut(|input| {
        if input.consume_key(egui::Modifiers::SHIFT, egui::Key::F7) {
            -1
        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::F7) {
            1
        } else {
            0
        }
    })
}
fn matching_sources(changes: &[Change], query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    changes
        .iter()
        .enumerate()
        .filter_map(|(index, change)| {
            let text = format!("{} {} {}", change.status, shown_status(change.status), change.label).to_lowercase();
            words
                .iter()
                .all(|word| text.contains(word))
                .then_some(index)
        })
        .collect()
}
pub(super) fn show(
    ui: &mut egui::Ui,
    changes: &[Change],
    content_bottom: f32,
    result: Option<(usize, &Result<Highlight, String>)>,
    pending: Option<usize>,
) -> Option<usize> {
    ui.weak(crate::i18n::tr("Changed ST sources, declarations and SFC charts")).on_hover_text(crate::i18n::tr("Use the FBD / LD tabs for diagrams and Project setup for configuration. An SFC chart is written out as text, a line per step, action and transition. A source added under a new name is shown as renamed when most of its lines are those of a removed source."));
    if changes.is_empty() {
        ui.label(crate::i18n::tr("No ST source or declaration changes in this comparison."));
        return None;
    }
    let id = super::comparison_id(ui.ctx(), "project-git-source-selection");
    let mut selected = ui
        .ctx()
        .data_mut(|data| data.get_temp::<usize>(id).unwrap_or(0))
        .min(changes.len() - 1);
    let search_id = super::comparison_id(ui.ctx(), "project-git-source-search");
    let mut query = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(search_id).unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::theme::field(&mut query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Find a source, scope or change type…")))
                .desired_width(ui.available_width().min(500.))
                .char_limit(256),
        );
        if ui
            .add_enabled(!query.is_empty(), egui::Button::new(crate::i18n::tr("Clear search")))
            .clicked()
        {
            query.clear();
        }
    });
    let matching = matching_sources(changes, &query);
    if let Some(first) = matching.first() {
        if !matching.contains(&selected) {
            selected = *first;
        }
    }
    let position = matching.iter().position(|index| *index == selected);
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::format("{} of {} changed sources", &[&(matching.len()).to_string(), &(changes.len()).to_string()]));
        if ui
            .add_enabled(
                position.is_some_and(|pos| pos > 0),
                egui::Button::new(crate::i18n::tr("Previous source")),
            )
            .clicked()
        {
            selected = matching[position.unwrap() - 1];
        }
        if ui
            .add_enabled(
                position.is_some_and(|pos| pos + 1 < matching.len()),
                egui::Button::new(crate::i18n::tr("Next source")),
            )
            .clicked()
        {
            selected = matching[position.unwrap() + 1];
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(search_id, query.clone()));
    if matching.is_empty() {
        ui.label(crate::i18n::tr("No matching changed sources. Clear the search to see all changes."));
        return None;
    }
    egui::ComboBox::from_id_salt("project-git-source-picker")
        .width(ui.available_width().min(700.))
        .selected_text(format!(
            "{} · {}",
            shown_status(changes[selected].status),
            super::display_line(&changes[selected].label)
        ))
        .show_ui(ui, |ui| {
            egui::ScrollArea::vertical().max_height(240.).show_rows(
                ui,
                ui.spacing().interact_size.y,
                matching.len(),
                |ui, range| {
                    for row in range {
                        let index = matching[row];
                        let change = &changes[index];
                        ui.selectable_value(
                            &mut selected,
                            index,
                            format!("{} · {}", shown_status(change.status), super::display_line(&change.label)),
                        );
                    }
                },
            );
        });
    ui.ctx().data_mut(|data| {
        data.insert_temp(id, selected);
        data.insert_temp(search_id, query);
    });
    let highlight = match result
        .filter(|(index, _)| *index == selected)
        .map(|(_, result)| result)
    {
        Some(Ok(highlight)) => {
            ui.label(crate::i18n::format("Removed lines: {} · Added lines: {}", &[&highlight.removed.to_string(), &highlight.added.to_string()]));
            Some(highlight)
        }
        Some(Err(error)) => {
            ui.label(error);
            None
        }
        None => None,
    };
    if let Some(highlight) = highlight {
        if ui.add_enabled(!highlight.patch.is_empty(), egui::Button::new(crate::i18n::tr("Copy ST diff")))
            .on_hover_text(crate::i18n::tr("Copy the complete unified diff for this source as before.st / after.st, including changes beyond the visible line limit.")).clicked() {
            super::copy_comparison(ui.ctx(),highlight.patch.clone(),"ST diff copied");
        }
    }
    if pending.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::i18n::tr("Preparing line changes…"));
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let mode_id = super::comparison_id(ui.ctx(), "project-git-changes-only");
    let mut changes_only = ui
        .ctx()
        .data_mut(|data| data.get_temp::<bool>(mode_id).unwrap_or(false));
    ui.add_enabled(
        highlight.is_some(),
        egui::Checkbox::new(&mut changes_only, "Changes only"),
    )
    .on_hover_text(
        crate::i18n::tr("Hide unchanged rows. Original line numbers and complete source copies are preserved."),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(mode_id, changes_only));
    let visible_rows = highlight.filter(|_| changes_only).map(changed_rows);
    if let (Some(highlight), Some(visible)) = (highlight, visible_rows.as_ref()) {
        ui.weak(crate::i18n::format("{} unchanged rows hidden · line-number gaps are intentional", &[&(highlight.aligned.len() - visible.len()).to_string()]));
        if visible.is_empty() {
            ui.label(crate::i18n::tr("No changed lines within the source display limit. Turn off Changes only to see context."));
        }
    }
    let mut jump = None;
    if let Some(highlight) = highlight.filter(|highlight| !highlight.hunks.is_empty()) {
        let nav_id = super::comparison_id(
            ui.ctx(),
            (
                "project-git-source-navigation",
                &highlight.id,
                selected,
                changes_only,
            ),
        );
        let mut nav = ui
            .ctx()
            .data_mut(|data| data.get_temp::<Navigation>(nav_id).unwrap_or_default());
        nav.selected = nav.selected.min(highlight.hunks.len() - 1);
        let mut moved = !nav.initialized;
        let step = change_shortcut(ui.ctx(), ui.ctx().top_layer_id() == Some(ui.layer_id()));
        let target = if step < 0 {
            nav.selected.saturating_sub(1)
        } else if step > 0 {
            (nav.selected + 1).min(highlight.hunks.len() - 1)
        } else {
            nav.selected
        };
        if target != nav.selected {
            nav.selected = target;
            moved = true;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::tr("First change")).clicked() {
                nav.selected = 0;
                moved = true;
            }
            if ui
                .add_enabled(nav.selected > 0, egui::Button::new(crate::i18n::tr("Previous (Shift+F7)")))
                .clicked()
            {
                nav.selected -= 1;
                moved = true;
            }
            if ui
                .add_enabled(
                    nav.selected + 1 < highlight.hunks.len(),
                    egui::Button::new(crate::i18n::tr("Next (F7)")),
                )
                .clicked()
            {
                nav.selected += 1;
                moved = true;
            }
            ui.label(crate::i18n::format("Change {} of {}", &[&(nav.selected + 1).to_string(), &(highlight.hunks.len()).to_string()]));
        });
        let hunk = highlight.hunks[nav.selected];
        if hunk.before.is_some_and(|line| line >= 10000)
            || hunk.after.is_some_and(|line| line >= 10000)
        {
            ui.weak(crate::i18n::tr("This change extends beyond the 10,000-line display limit. Copy source preserves the complete text."));
        }
        if moved {
            jump = Some(hunk);
        }
        nav.initialized = true;
        ui.ctx().data_mut(|data| data.insert_temp(nav_id, nav));
    }
    let request = if result.is_none_or(|(index, _)| index != selected) && pending.is_none() {
        Some(selected)
    } else {
        None
    };
    let change = &changes[selected];
    let scroll_key = super::comparison_id(
        ui.ctx(),
        (
            "project-git-shared-source-scroll",
            selected,
            changes_only,
            highlight
                .map(|highlight| highlight.id.as_str())
                .unwrap_or(""),
        ),
    );
    let shared = ui
        .ctx()
        .data_mut(|data| data.get_temp::<f32>(scroll_key).unwrap_or(0.));
    let mut updated_scroll = None;
    let mut jump_scroll = None;
    let rows = highlight
        .map(|highlight| highlight.aligned.len())
        .unwrap_or_else(|| {
            change
                .before
                .as_ref()
                .map(|text| text.lines.len())
                .unwrap_or(0)
                .max(
                    change
                        .after
                        .as_ref()
                        .map(|text| text.lines.len())
                        .unwrap_or(0),
                )
        });
    let rows = visible_rows.as_ref().map(Vec::len).unwrap_or(rows);
    let pane_height = (content_bottom - ui.cursor().top() - 55.).clamp(80., 650.);
    ui.columns(2,|columns|{
        for (column,(label,text)) in columns.iter_mut().zip([("Before",&change.before),("After",&change.after)]) {
            column.horizontal(|ui|{
                ui.strong(label);
                let copy=ui.add_enabled(text.is_some(),egui::Button::new(crate::i18n::tr("Copy source"))).clicked();
                if let Some(text)=text.as_ref().filter(|_|copy){super::copy_comparison(ui.ctx(),text.source.clone(),"Source copied");}
            });
            let height=column.text_style_height(&egui::TextStyle::Monospace);
            let stride=height+column.spacing().item_spacing.y;
            let offset=jump.and_then(|hunk|hunk.aligned_row).map(|row|visible_rows.as_ref().map(|visible|visible.partition_point(|index|*index<row)).unwrap_or(row) as f32*stride).unwrap_or(shared);
            let mut scroll=egui::ScrollArea::both().id_salt(("project-git-source",label,selected,changes_only,highlight.map(|highlight|highlight.id.as_str()).unwrap_or(""))).max_height(pane_height).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).vertical_scroll_offset(offset);
            if jump.is_some(){scroll=scroll.horizontal_scroll_offset(0.);}
            let output=scroll.show_rows(column,height,rows,|ui,range|{
                for row in range {
                    let row=visible_rows.as_ref().map(|visible|visible[row]).unwrap_or(row);
                    let source_row=highlight.and_then(|highlight|highlight.aligned.get(row)).map(|aligned|if label=="Before" {aligned.before}else{aligned.after}).unwrap_or(Some(row));
                    let line=source_row.and_then(|index|text.as_ref().and_then(|text|text.lines.get(index)).map(|line|(index,line)));
                    if let Some((index,line))=line {
                        let marked=highlight.is_some_and(|highlight|if label=="Before" {highlight.before.get(index)}else{highlight.after.get(index)}.copied().unwrap_or(false));
                        let counterpart=highlight.and_then(|highlight|highlight.aligned.get(row)).and_then(|aligned| {
                            if label=="Before" {aligned.after.and_then(|index|change.after.as_ref()?.lines.get(index))}
                            else {aligned.before.and_then(|index|change.before.as_ref()?.lines.get(index))}
                        });
                        let job=source_line_job(index,line,counterpart.map(String::as_str),marked,label=="Before",ui.visuals().text_color(),egui::TextStyle::Monospace.resolve(ui.style()));
                        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
                    }else{ui.add(egui::Label::new(egui::RichText::new("      ").monospace()).wrap_mode(egui::TextWrapMode::Extend));}
                }
            });
            if jump.is_some(){jump_scroll=Some(output.state.clamped_offset().y);}
            if (output.state.clamped_offset().y-offset).abs()>0.1 {updated_scroll=Some(output.state.clamped_offset().y);}
            if let Some(text)=text {if text.truncated {column.weak("Display limited to 10,000 source lines. Copy source keeps the complete text.");}}else{column.weak("Source absent in this version.");}
        }
    });
    let new_offset = updated_scroll.or(jump_scroll);
    if let Some(offset) = new_offset {
        // Use the actual clamped offset from the area when a jump was requested.
        ui.ctx()
            .data_mut(|data| data.insert_temp(scroll_key, offset));
        ui.ctx().request_repaint();
    }
    request
}
#[cfg(test)]
mod tests {
    #[test] fn cnc_schema_nine_is_supported_by_git_comparison(){assert!(compare(None,Some("schema_version=9\nmain='PROGRAM Main END_PROGRAM'\n")).is_ok());}

    use super::*;
    #[test]
    fn source_patch_retains_complete_lines_and_newline_markers() {
        let long_line = "ø".repeat(2200);
        let patch=format!("diff --git a/before.st b/after.st\n--- a/before.st\n+++ b/after.st\n@@ -1 +1 @@\n-old\n+{long_line}\n\\ No newline at end of file\n");
        let result = parse_highlight(&patch, 1, 1).unwrap();
        assert_eq!(result.patch, patch);
        assert!(result.patch.contains(&long_line));
        let beyond = parse_highlight("@@ -10001 +10001 @@\n-old\n+new\n", 10001, 10001).unwrap();
        assert!(beyond.patch.contains("+new\n"));
        assert!(beyond.aligned.iter().all(|row| row.before != Some(10000)));
    }
    #[test]
    fn compact_view_renders_changed_source_numbers_without_unchanged_context() {
        fn text_contains(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) => text.galley.job.text.contains(needle),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|shape| text_contains(shape, needle))
                }
                _ => false,
            }
        }
        let before = (1..=10)
            .map(|line| format!("KEEP_{line}\n"))
            .collect::<String>();
        let after = before
            .replace("KEEP_3", "EDIT_3")
            .replace("KEEP_8", "EDIT_8");
        let changes = vec![Change {
            key: None,
            name: String::new(),
            label: "Main".into(),
            status: "Changed",
            before: Some(Text::new(before)),
            after: Some(Text::new(after)),
        }];
        let result =
            Ok(
                parse_highlight("@@ -3 +3 @@\n-old\n+new\n@@ -8 +8 @@\n-old\n+new\n", 10, 10)
                    .unwrap(),
            );
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("project-git-changes-only"), true));
        let mut output = None;
        for _ in 0..3 {
            output = Some(procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 800.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bottom = ui.max_rect().bottom();
                        let _ = show(ui, &changes, bottom, Some((0, &result)), None);
                    });
                },
            ));
        }
        let shapes = output.unwrap().shapes;
        assert!(shapes
            .iter()
            .any(|shape| text_contains(&shape.shape, "   3  EDIT_3")));
        assert!(shapes
            .iter()
            .any(|shape| text_contains(&shape.shape, "   8  EDIT_8")));
        assert!(!shapes
            .iter()
            .any(|shape| text_contains(&shape.shape, "KEEP_1")));
    }
    #[test]
    fn compact_rows_preserve_replacements_insertions_and_deletions() {
        let replaced =
            parse_highlight("@@ -3 +3 @@\n-old\n+new\n@@ -8 +8 @@\n-old\n+new\n", 10, 10).unwrap();
        assert_eq!(changed_rows(&replaced), vec![2, 7]);
        let visible = changed_rows(&replaced);
        assert_eq!(
            visible.partition_point(|row| *row < replaced.hunks[1].aligned_row.unwrap()),
            1
        );
        let inserted = parse_highlight("@@ -2,0 +3,2 @@\n+a\n+b\n", 4, 6).unwrap();
        let rows = changed_rows(&inserted);
        assert_eq!(rows, vec![2, 3]);
        assert!(rows
            .iter()
            .all(|row| inserted.aligned[*row].before.is_none()));
        assert_eq!(inserted.aligned[rows[0]].after, Some(2));
        let removed = parse_highlight("@@ -2,2 +1,0 @@\n-a\n-b\n", 5, 3).unwrap();
        assert_eq!(changed_rows(&removed), vec![1, 2]);
        assert!(changed_rows(&removed)
            .iter()
            .all(|row| removed.aligned[*row].after.is_none()));
        assert!(changed_rows(&parse_highlight("", 3, 3).unwrap()).is_empty());
    }
    #[test]
    fn comparison_shortcuts_consume_only_active_navigation_keys() {
        let ctx = egui::Context::default();
        for (modifiers, active, expected) in [
            (egui::Modifiers::NONE, true, 1),
            (egui::Modifiers::SHIFT, true, -1),
            (egui::Modifiers::CTRL, true, 0),
            (egui::Modifiers::NONE, false, 0),
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::F7,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                assert_eq!(change_shortcut(ctx, active), expected);
                if expected != 0 {
                    assert_eq!(change_shortcut(ctx, active), 0);
                }
            });
        }
    }
    #[test]
    fn comparison_shortcuts_leave_text_editing_alone() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..2 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add(crate::theme::field(&mut text)).request_focus();
                });
            });
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F7,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
            assert!(ctx.egui_wants_keyboard_input());
            assert_eq!(change_shortcut(ctx, true), 0);
            assert!(ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F7)));
        });
    }
    #[test]
    fn source_search_matches_scope_name_and_status_without_changing_identity() {
        let changes = vec![
            Change {
                key: None,
                name: String::new(),
                label: "PLC A · FB_PumpeØst · ST".into(),
                status: "Changed",
                before: None,
                after: None,
            },
            Change {
                key: None,
                name: String::new(),
                label: "PLC B · Main · Main".into(),
                status: "Added",
                before: None,
                after: None,
            },
            Change {
                key: None,
                name: String::new(),
                label: "PLC A · OldPump · ST".into(),
                status: "Removed",
                before: None,
                after: None,
            },
        ];
        assert_eq!(matching_sources(&changes, "changed ØST plc a"), vec![0]);
        assert_eq!(matching_sources(&changes, "  "), vec![0, 1, 2]);
        assert_eq!(matching_sources(&changes, "added main"), vec![1]);
        assert_eq!(matching_sources(&changes, "removed"), vec![2]);
        assert!(matching_sources(&changes, "added pump").is_empty());
    }
    #[test]
    fn inline_span_preserves_unicode_boundaries_and_equal_edges() {
        for (left, right, expected) in [
            ("Count := 10;", "Count := 20;", "1"),
            ("Pris := 'øæ';", "Pris := 'øå';", "æ"),
            ("same", "same", ""),
            ("abc", "axbc", ""),
            ("axbc", "abc", "x"),
            ("", "new", ""),
            ("old", "", "old"),
            ("🙂x🙂", "🙂y🙂", "x"),
        ] {
            assert_eq!(&left[changed_span(left, right)], expected);
        }
    }
    #[test]
    fn inline_layout_keeps_complete_source_and_emphasizes_replacement() {
        let job = source_line_job(
            4,
            "Count := 10;",
            Some("Count := 20;"),
            true,
            true,
            egui::Color32::WHITE,
            egui::FontId::monospace(12.),
        );
        assert_eq!(job.text, "   5  Count := 10;");
        let emphasized = job
            .sections
            .iter()
            .find(|section| section.format.background == egui::Color32::from_rgb(125, 40, 50))
            .unwrap();
        assert_eq!(&job.text[emphasized.byte_range.start.0..emphasized.byte_range.end.0], "1");
    }
    #[test]
    fn hunk_ranges_mark_replacements_additions_and_removals() {
        let changed = parse_highlight("@@ -2 +2 @@\n-old\n+new\n", 3, 3).unwrap();
        assert_eq!(changed.before, vec![false, true, false]);
        assert_eq!(changed.after, vec![false, true, false]);
        assert_eq!(changed.hunks[0].before, Some(1));
        assert_eq!(changed.hunks[0].after, Some(1));
        let added = parse_highlight("@@ -0,0 +1,2 @@\n+a\n+b\n", 0, 2).unwrap();
        assert_eq!(added.added, 2);
        assert_eq!(added.after, vec![true, true]);
        let removed = parse_highlight("@@ -3,2 +2,0 @@\n-c\n-d\n", 4, 2).unwrap();
        assert_eq!(removed.before, vec![false, false, true, true]);
        assert!(parse_highlight("@@ -0,1 +1 @@", 1, 1).is_err());
        assert!(parse_highlight("@@ -1,9 +1 @@", 1, 1).is_err());
    }
    #[test]
    fn aligned_rows_pad_insertions_deletions_and_unequal_replacements() {
        let inserted = parse_highlight("@@ -1,0 +2,2 @@", 3, 5).unwrap();
        assert_eq!(
            inserted.aligned,
            vec![
                AlignedRow {
                    before: Some(0),
                    after: Some(0)
                },
                AlignedRow {
                    before: None,
                    after: Some(1)
                },
                AlignedRow {
                    before: None,
                    after: Some(2)
                },
                AlignedRow {
                    before: Some(1),
                    after: Some(3)
                },
                AlignedRow {
                    before: Some(2),
                    after: Some(4)
                }
            ]
        );
        assert_eq!(inserted.hunks[0].aligned_row, Some(1));
        let deleted = parse_highlight("@@ -2,2 +1,0 @@", 5, 3).unwrap();
        assert_eq!(
            deleted.aligned[1],
            AlignedRow {
                before: Some(1),
                after: None
            }
        );
        assert_eq!(
            deleted.aligned[3],
            AlignedRow {
                before: Some(3),
                after: Some(1)
            }
        );
        let replaced = parse_highlight("@@ -2 +2,3 @@", 3, 5).unwrap();
        assert_eq!(replaced.aligned[2].before, None);
        assert_eq!(
            replaced.aligned[4],
            AlignedRow {
                before: Some(2),
                after: Some(4)
            }
        );
        assert!(parse_highlight("@@ -2 +3 @@", 4, 4).is_err());
        let beyond = parse_highlight("@@ -0,0 +1,20000 @@", 2, 20002).unwrap();
        assert!(beyond.aligned.len() <= 20000);
        assert!(beyond.aligned.iter().any(|row| row.before == Some(0)));
    }
    #[test]
    fn inserted_lines_keep_matching_context_at_the_same_vertical_position() {
        fn position(shape: &egui::epaint::Shape, needle: &str) -> Option<f32> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                    Some(text.pos.y)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| position(shape, needle))
                }
                _ => None,
            }
        }
        let before = (1..=200)
            .map(|line| format!("ORIGINAL_{line}\n"))
            .collect::<String>();
        let after = before.replace("ORIGINAL_150", "ADDED_A\nADDED_B\nORIGINAL_150");
        let changes = compare(Some(&project(&before)), Some(&project(&after))).unwrap();
        let mut highlight = parse_highlight("@@ -149,0 +150,2 @@", 200, 202).unwrap();
        highlight.id = "alignment-ui-test".into();
        let result = Ok(highlight);
        let context = egui::Context::default();
        let mut output = None;
        for _ in 0..3 {
            output = Some(procerion_ui::preview::run(&context, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 700.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bottom = ui.max_rect().bottom();
                        let _ = show(ui, &changes, bottom, Some((0, &result)), None);
                    });
                },
            ));
        }
        let output = output.unwrap();
        let left = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape, "150  ORIGINAL_150"))
            .unwrap();
        let right = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape, "152  ORIGINAL_150"))
            .unwrap();
        assert!((left - right).abs() < 0.5, "{left} vs {right}");
    }
    #[test]
    fn navigation_scrolls_both_virtualized_source_panes_to_changed_lines() {
        fn contains(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) => text.galley.job.text.contains(needle),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|shape| contains(shape, needle))
                }
                _ => false,
            }
        }
        let before = (1..=200)
            .map(|line| format!("ORIGINAL_{line}\n"))
            .collect::<String>();
        let after = before.replace("ORIGINAL_150", "CHANGED_150");
        let changes = compare(Some(&project(&before)), Some(&project(&after))).unwrap();
        let mut highlight = parse_highlight("@@ -150 +150 @@", 200, 200).unwrap();
        highlight.id = "navigation-ui-test".into();
        let result = Ok(highlight);
        let context = egui::Context::default();
        let mut output = None;
        for _ in 0..2 {
            output = Some(procerion_ui::preview::run(&context, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 700.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bottom = ui.max_rect().bottom();
                        let _ = show(ui, &changes, bottom, Some((0, &result)), None);
                    });
                },
            ));
        }
        let output = output.unwrap();
        assert!(output
            .shapes
            .iter()
            .any(|shape| contains(&shape.shape, "ORIGINAL_150")));
        assert!(output
            .shapes
            .iter()
            .any(|shape| contains(&shape.shape, "CHANGED_150")));
    }
    #[test]
    fn change_targets_preserve_insert_delete_anchors_and_large_line_numbers() {
        let result =
            parse_highlight("@@ -2 +2 @@\n-old\n+new\n@@ -8,0 +9,2 @@\n+a\n+b\n", 10, 12).unwrap();
        assert_eq!(result.hunks.len(), 2);
        assert_eq!(result.hunks[1].before, Some(8));
        assert_eq!(result.hunks[1].after, Some(8));
        let removed = parse_highlight("@@ -3,2 +2,0 @@", 4, 2).unwrap();
        assert_eq!(removed.hunks[0].after, Some(1));
        let large = parse_highlight("@@ -10001 +10001 @@", 10002, 10002).unwrap();
        assert_eq!(large.hunks[0].before, Some(10000));
        assert_eq!(large.before.len(), 10000);
        assert_eq!(large.removed, 1);
    }
    #[test]
    #[ignore = "requires installed Git and temporary source files"]
    fn git_line_comparison_preserves_sources_and_handles_unicode_and_empty_sides() {
        let changed = highlight("A\nø old\nC\n", "A\nø new\nC\n").unwrap();
        assert_eq!(changed.before, vec![false, true, false]);
        assert_eq!(changed.after, vec![false, true, false]);
        assert!(changed.patch.contains("--- a/before.st"));
        assert!(changed.patch.contains("+++ b/after.st"));
        assert!(changed.patch.contains("-ø old\n+ø new\n"));
        let added = highlight("", "first\nsecond").unwrap();
        assert_eq!(added.after, vec![true, true]);
        assert_eq!(added.removed, 0);
        assert!(added.patch.contains("\\ No newline at end of file"));
        assert_eq!(added.hunks[0].before, None);
        assert_eq!(added.hunks[0].after, Some(0));
        let removed = highlight("first\nsecond", "").unwrap();
        assert_eq!(removed.before, vec![true, true]);
        assert_eq!(removed.added, 0);
        assert_eq!(highlight("same\r\n", "same\r\n").unwrap().added, 0);
        assert!(highlight("same\n", "same").unwrap().added > 0);
        let files = TemporarySources::new().unwrap();
        let path = files.0.clone();
        std::fs::write(path.join("before.st"), "keep").unwrap();
        drop(files);
        assert!(!path.exists());
    }
    fn project(main: &str) -> String {
        format!(
            "schema_version = 8\nmain = {}\n",
            toml::Value::String(main.into())
        )
    }
    #[test]
    fn compares_decoded_st_without_toml_escape_noise() {
        let before = project("PROGRAM Main\nLamp := FALSE;\nEND_PROGRAM");
        let after = project("PROGRAM Main\nLamp := TRUE;\nEND_PROGRAM");
        let changes = compare(Some(&before), Some(&after)).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].status, "Changed");
        assert_eq!(changes[0].after.as_ref().unwrap().lines[1], "Lamp := TRUE;");
        assert!(compare(
            Some(&after),
            Some(&(after.clone() + "\n# metadata-only change\n"))
        )
        .unwrap()
        .is_empty());
    }
    #[test]
    fn additions_removals_and_duplicate_identities_are_explicit() {
        let text = project("PROGRAM Main END_PROGRAM");
        assert!(compare(None, Some(&text))
            .unwrap()
            .iter()
            .all(|change| change.status == "Added"));
        assert!(compare(Some(&text), None)
            .unwrap()
            .iter()
            .all(|change| change.status == "Removed"));
        let object = "\n[[objects]]\nname='Logic'\nkind='Program'\nlanguage='St'\nsource='x'\n";
        assert!(compare(None, Some(&(text + object + object)))
            .unwrap_err()
            .contains("duplicate"));
    }
    // Plain values before tables, as TOML has to write them.
    #[derive(serde::Serialize)]
    struct TestObject {
        name: &'static str,
        parent: Option<&'static str>,
        kind: &'static str,
        language: &'static str,
        source: String,
        declarations: &'static str,
        sfc: Option<crate::sfc::Chart>,
    }
    #[derive(serde::Serialize)]
    struct TestProject {
        schema_version: u32,
        main: &'static str,
        objects: Vec<TestObject>,
    }
    fn with_objects(objects: Vec<TestObject>) -> String {
        toml::to_string(&TestProject { schema_version: 8, main: "", objects }).unwrap()
    }
    fn sfc_object(chart: &crate::sfc::Chart) -> TestObject {
        TestObject { name: "Sequence", parent: None, kind: "Program", language: "Sfc", source: String::new(), declarations: "VAR Lamp : BOOL; END_VAR", sfc: Some(chart.clone()) }
    }
    #[test]
    fn an_sfc_chart_is_compared_as_text_of_its_steps_actions_and_transitions() {
        let mut chart = crate::sfc::Chart::default();
        let before = with_objects(vec![sfc_object(&chart)]);
        chart.steps[1].actions.push(crate::sfc::Action {
            qualifier: crate::sfc::Qualifier::D,
            time_ms: 500,
            target: crate::sfc::Target::Variable("Lamp".into()),
        });
        chart.transitions[0].condition = "Start AND NOT Stop".into();
        let after = with_objects(vec![sfc_object(&chart)]);
        let changes = compare(Some(&before), Some(&after)).unwrap();
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert!(changes[0].label.ends_with("Sequence · SFC chart"), "{}", changes[0].label);
        let text = &changes[0].after.as_ref().unwrap().source;
        let step = &chart.steps[1].name;
        assert!(text.contains(&format!("STEP {step}\n    D, T#500ms: Lamp\n")), "{text}");
        assert!(text.contains(":= Start AND NOT Stop"), "{text}");
        // A step only dragged elsewhere is no change.
        chart.steps[0].offset = Some([40, 20]);
        assert!(compare(Some(&after), Some(&with_objects(vec![sfc_object(&chart)]))).unwrap().is_empty());
        // The declarations are a source of their own.
        let declared = after.replace("Lamp : BOOL", "Lamp : BOOL; Horn : BOOL");
        let changes = compare(Some(&after), Some(&declared)).unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].label.ends_with("SFC declarations"));
    }
    #[test]
    fn a_renamed_source_is_one_change_from_its_old_name() {
        let block = |name: &'static str, extra: &str| TestObject {
            name,
            parent: None,
            kind: "FunctionBlock",
            language: "St",
            source: format!("FUNCTION_BLOCK {name}\nVAR_INPUT\n    Start : BOOL;\n    Stop : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Run : BOOL;\nEND_VAR\nRun := (Start OR Run) AND NOT Stop;{extra}\nEND_FUNCTION_BLOCK"),
            declarations: "",
            sfc: None,
        };
        let other = |name: &'static str| TestObject { name, parent: None, kind: "FunctionBlock", language: "St", source: format!("FUNCTION_BLOCK {name}\nVAR\n    Count : INT;\nEND_VAR\nCount := Count + 1;\nEND_FUNCTION_BLOCK"), declarations: "", sfc: None };
        let before = with_objects(vec![block("FB_Motor", ""), other("FB_Counter")]);
        // Renamed with a small change, and another block removed while a different one is added.
        let after = with_objects(vec![block("FB_Drive", "\n// started"), other("FB_Totals")]);
        let changes = compare(Some(&before), Some(&after)).unwrap();
        let renamed: Vec<&Change> = changes.iter().filter(|c| c.status == "Renamed").collect();
        assert_eq!(renamed.len(), 2, "{changes:?}");
        let drive = renamed.iter().find(|c| c.label.contains("FB_Motor → FB_Drive")).expect("FB_Motor renamed");
        assert!(drive.texts().0.contains("FUNCTION_BLOCK FB_Motor") && drive.texts().1.contains("// started"));
        assert!(renamed.iter().any(|c| c.label.contains("FB_Counter → FB_Totals")));
        assert!(changes.iter().all(|c| c.status != "Added" && c.status != "Removed"), "{changes:?}");
        // Different text under a new name stays removed and added.
        let unlike = with_objects(vec![block("FB_Motor", ""), TestObject { name: "FB_Valve", parent: None, kind: "FunctionBlock", language: "St", source: "FUNCTION_BLOCK FB_Valve\nVAR\n    Open : BOOL;\nEND_VAR\nEND_FUNCTION_BLOCK".into(), declarations: "", sfc: None }]);
        let changes = compare(Some(&before), Some(&unlike)).unwrap();
        assert!(changes.iter().any(|c| c.status == "Removed" && c.label.contains("FB_Counter")), "{changes:?}");
        assert!(changes.iter().any(|c| c.status == "Added" && c.label.contains("FB_Valve")), "{changes:?}");
        // A block of another kind is never taken for a rename.
        let program = with_objects(vec![block("FB_Motor", ""), TestObject { kind: "Program", ..other("Counter") }]);
        let changes = compare(Some(&before), Some(&program)).unwrap();
        assert!(changes.iter().all(|c| c.status != "Renamed"), "{changes:?}");
        assert_eq!(shown_status("Renamed"), crate::i18n::tr("Omdøpt"));
    }
    #[test]
    fn two_blocks_may_each_have_a_method_of_the_same_name() {
        let method = |parent: &'static str, body: &str| TestObject { name: "Run", parent: Some(parent), kind: "Method", language: "St", source: body.into(), declarations: "", sfc: None };
        let before = with_objects(vec![method("Motor", "METHOD Run"), method("Pump", "METHOD Run")]);
        let after = with_objects(vec![method("Motor", "METHOD Run // faster"), method("Pump", "METHOD Run")]);
        let changes = compare(Some(&before), Some(&after)).unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].label.contains("Motor.Run"), "{}", changes[0].label);
    }
    #[test]
    fn controller_identity_and_ld_declarations_are_separate() {
        let old=project("")+"\n[[devices]]\nid=1\nname='PLC'\nmain='old main'\n[[objects]]\nowner=1\nname='Logic'\nkind='Program'\nlanguage='Ld'\nsource='ignored generated source'\ndeclarations='VAR A:BOOL; END_VAR'\n";
        let new = old
            .replace("old main", "new main")
            .replace("A:BOOL", "B:BOOL");
        let changes = compare(Some(&old), Some(&new)).unwrap();
        assert_eq!(changes.len(), 2);
        assert!(changes
            .iter()
            .any(|change| change.label.contains("LD declarations")));
        assert!(compare(None, Some(&old.replace("owner=1", "owner=2"))).is_err());
    }
    #[test]
    fn legacy_main_fallback_and_display_limits_preserve_full_source() {
        let legacy = "schema_version=1\nmain='shared'\n[[devices]]\nid=1\nname='PLC'\n";
        assert_eq!(compare(None, Some(legacy)).unwrap().len(), 2);
        let source = "x\n".repeat(10001);
        let text = Text::new(source.clone());
        assert!(text.truncated);
        assert_eq!(text.lines.len(), 10000);
        assert_eq!(text.source, source);
        assert!(compare(None, Some("schema_version=99\nmain=''\n")).is_err());
    }
}
