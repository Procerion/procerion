//! Read-only repository graph from captured branch tips, not Git's text drawing.
use super::*;
#[derive(Clone, Debug)]
struct Node {
    commit: Commit,
    parents: Vec<String>,
    author: String,
}
#[derive(Debug)]
struct Row {
    node: Node,
    lane: usize,
    tip: bool,
    before: Vec<String>,
    after: Vec<String>,
}
#[derive(Debug)]
struct Graph {
    rows: Vec<Row>,
    refs: Vec<(String, String)>,
    lanes: usize,
    truncated: bool,
}
fn nodes(bytes: &[u8]) -> Result<Vec<Node>, String> {
    let mut fields: Vec<_> = bytes.split(|b| *b == 0).collect();
    if fields.last() == Some(&b"".as_slice()) {
        fields.pop();
    }
    if !fields.len().is_multiple_of(5) || fields.len() > 1000 {
        return Err("Invalid or oversized graph history.".into());
    }
    fields
        .chunks(5)
        .map(|f| {
            let id = text(f[0].to_vec())?;
            let parents = text(f[1].to_vec())?
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if !valid_id(&id) || parents.iter().any(|p| !valid_id(p)) {
                return Err("Invalid graph commit identity.".into());
            }
            Ok(Node {
                commit: Commit {
                    id,
                    date: text(f[2].to_vec())?,
                    subject: text(f[4].to_vec())?,
                },
                parents,
                author: text(f[3].to_vec())?,
            })
        })
        .collect()
}
fn layout(nodes: Vec<Node>) -> (Vec<Row>, usize) {
    let mut active: Vec<String> = vec![];
    let mut rows = vec![];
    let mut width = 1;
    for node in nodes {
        let tip = !active.contains(&node.commit.id);
        let lane = if let Some(index) = active.iter().position(|id| id == &node.commit.id) {
            index
        } else {
            active.push(node.commit.id.clone());
            active.len() - 1
        };
        let before = active.clone();
        active.remove(lane);
        let mut insertion = lane.min(active.len());
        for parent in &node.parents {
            if !active.contains(parent) {
                active.insert(insertion, parent.clone());
                insertion += 1;
            }
        }
        width = width.max(before.len()).max(active.len());
        rows.push(Row {
            node,
            lane,
            tip,
            before,
            after: active.clone(),
        });
    }
    (rows, width)
}
fn read(path: &Path, expected: &Inspection) -> Result<Graph, String> {
    let verify = || -> Result<(), String> {
        let now = inspect(path)?.ok_or("Repository is missing")?;
        if now.root != expected.root
            || now.relative != expected.relative
            || now.head != expected.head
            || now.branch != expected.branch
        {
            return Err("Repository changed. Refresh the graph.".into());
        }
        Ok(())
    };
    verify()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cmd = git(&expected.root);
    cmd.args([
        "for-each-ref",
        "--format=%(objectname)%09%(refname)",
        "refs/heads/",
        "refs/remotes/",
    ]);
    let output = text(checked(run(cmd, deadline)?)?)?;
    let mut refs: Vec<(String, String)> = vec![];
    for line in output.lines() {
        let (id, name) = line.split_once('\t').ok_or("Invalid graph reference")?;
        if !valid_id(id) || !(name.starts_with("refs/heads/") || name.starts_with("refs/remotes/"))
        {
            return Err("Invalid graph reference identity".into());
        }
        refs.push((name.into(), id.into()));
        if refs.len() > 4096 {
            return Err(
                "Graph reference limit reached. Use file history for this repository.".into(),
            );
        }
    }
    let mut roots: Vec<String> = refs.iter().map(|(_, id)| id.clone()).collect();
    if let Some(head) = &expected.head {
        roots.push(head.clone());
    }
    roots.sort();
    roots.dedup();
    if roots.len() > 128 {
        return Err("The graph supports up to 128 distinct branch tips. File history and other Git tools remain available.".into());
    }
    let parsed = if roots.is_empty() {
        vec![]
    } else {
        let mut cmd = git(&expected.root);
        cmd.args([
            "log",
            "--topo-order",
            "--max-count=200",
            "--no-show-signature",
            "--no-notes",
            "--no-decorate",
            "-z",
            "--format=%H%x00%P%x00%cI%x00%an%x00%s",
        ])
        .args(&roots)
        .arg("--");
        nodes(&checked(run(cmd, deadline)?)?)?
    };
    let truncated = parsed.len() == 200;
    let (rows, lanes) = layout(parsed);
    verify()?;
    Ok(Graph {
        rows,
        refs,
        lanes,
        truncated,
    })
}
fn color(lane: usize, dark: bool) -> egui::Color32 {
    let palette = if dark {
        [
            [72, 199, 211],
            [241, 169, 66],
            [175, 137, 243],
            [85, 204, 145],
            [242, 116, 161],
            [114, 162, 241],
        ]
    } else {
        [
            [0, 116, 131],
            [166, 92, 0],
            [115, 69, 171],
            [0, 125, 77],
            [180, 45, 101],
            [47, 98, 175],
        ]
    };
    let c = palette[lane % palette.len()];
    egui::Color32::from_rgb(c[0], c[1], c[2])
}
fn draw_row(
    ui: &mut egui::Ui,
    row: &Row,
    graph: &Graph,
    head: Option<&str>,
    selected: bool,
    dim: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect);
    let visuals = ui.visuals();
    if selected {
        painter.rect_filled(rect, 3., visuals.selection.bg_fill);
    } else if response.hovered() {
        painter.rect_filled(rect, 3., visuals.widgets.hovered.bg_fill);
    } else if row.lane.is_multiple_of(2) {
        painter.rect_filled(rect, 0., visuals.faint_bg_color);
    }
    let graph_width = (24. + graph.lanes as f32 * 18.)
        .clamp(54., 210.)
        .min(rect.width() * 0.3);
    let spacing = ((graph_width - 24.) / graph.lanes.max(1) as f32).min(18.);
    let x = |lane: usize| rect.left() + 12. + lane as f32 * spacing;
    let center = egui::pos2(x(row.lane), rect.center().y);
    for (lane, id) in row.before.iter().enumerate() {
        let start = egui::pos2(x(lane), rect.top());
        if id == &row.node.commit.id {
            if !row.tip {
                painter.line_segment(
                    [start, center],
                    egui::Stroke::new(2_f32, color(lane, visuals.dark_mode)),
                );
            }
        } else if let Some(target) = row.after.iter().position(|other| other == id) {
            painter.line(
                vec![
                    start,
                    egui::pos2(x(lane), rect.center().y - 5.),
                    egui::pos2(x(target), rect.center().y + 5.),
                    egui::pos2(x(target), rect.bottom()),
                ],
                egui::Stroke::new(2_f32, color(lane, visuals.dark_mode)),
            );
        }
    }
    for parent in &row.node.parents {
        if let Some(target) = row.after.iter().position(|id| id == parent) {
            painter.line(
                vec![
                    center,
                    egui::pos2(x(target), rect.center().y + 10.),
                    egui::pos2(x(target), rect.bottom()),
                ],
                egui::Stroke::new(2_f32, color(row.lane, visuals.dark_mode)),
            );
        }
    }
    painter.circle_filled(center, 4.5, color(row.lane, visuals.dark_mode));
    if head == Some(row.node.commit.id.as_str()) {
        painter.circle_stroke(center, 7.5, egui::Stroke::new(2_f32, visuals.text_color()));
    }
    let textrect =
        egui::Rect::from_min_max(egui::pos2(rect.left() + graph_width, rect.top()), rect.max);
    let textpainter = painter.with_clip_rect(textrect);
    let foreground = if selected {
        visuals.selection.stroke.color
    } else if dim {
        visuals.weak_text_color()
    } else {
        visuals.text_color()
    };
    textpainter.text(
        textrect.left_top() + egui::vec2(4., 7.),
        egui::Align2::LEFT_TOP,
        display_line(&row.node.commit.subject),
        egui::FontId::proportional(14.),
        foreground,
    );
    let badges = graph
        .refs
        .iter()
        .filter(|(_, id)| id == &row.node.commit.id)
        .map(|(name, _)| {
            if let Some(local) = name.strip_prefix("refs/heads/") {
                local.to_owned()
            } else {
                format!("{} (cached)", name.trim_start_matches("refs/remotes/"))
            }
        })
        .collect::<Vec<_>>()
        .join("  ·  ");
    let has_badges = !badges.is_empty();
    let detail = if badges.is_empty() {
        format!(
            "{}  ·  {}  ·  {}",
            row.node.commit.date.split('T').next().unwrap_or(""),
            row.node.author,
            &row.node.commit.id[..8]
        )
    } else {
        badges
    };
    let detail_color = if selected {
        foreground
    } else if has_badges {
        crate::theme::accent()
    } else {
        visuals.weak_text_color()
    };
    let detail_pos = textrect.left_top() + egui::vec2(4., 27.);
    if has_badges {
        let galley = textpainter.layout_no_wrap(
            detail.clone(),
            egui::FontId::proportional(12.),
            detail_color,
        );
        let badge = egui::Rect::from_min_size(
            detail_pos - egui::vec2(2., 1.),
            egui::vec2((galley.size().x + 8.).min(textrect.width() - 4.), 18.),
        );
        textpainter.rect_filled(badge, 3., visuals.widgets.inactive.bg_fill);
    }
    textpainter.text(
        detail_pos,
        egui::Align2::LEFT_TOP,
        detail,
        egui::FontId::proportional(12.),
        detail_color,
    );
    response.on_hover_text(crate::i18n::format("{}\n{} · {}\nCommit: {}\nParents: {}\nBranches: {}", &[&row.node.commit.subject.to_string(), &row.node.author.to_string(), &row.node.commit.date.to_string(), &row.node.commit.id.to_string(), &(row.node.parents.join(", ")).to_string(), &(graph
            .refs
            .iter()
            .filter(|(_, id)| id == &row.node.commit.id)
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")).to_string()]))
}
pub(super) enum Action {
    Changes,
    Settings,
    Branch(String),
    Compare(Commit),
}
#[derive(Default)]
pub(super) struct Panel {
    path: Option<PathBuf>,
    head: Option<String>,
    branch: String,
    receiver: Option<mpsc::Receiver<Result<Graph, String>>>,
    result: Option<Result<Graph, String>>,
    selected: Option<String>,
    query: String,
    scroll_to: Option<usize>,
}
impl Panel {
    pub(super) fn invalidate(&mut self) {
        *self = Self::default();
    }
    fn begin(&mut self, ui: &egui::Ui, path: &Path, info: &Inspection) {
        self.path = Some(path.into());
        self.head = info.head.clone();
        self.branch = info.branch.clone();
        self.result = None;
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        let path = path.to_owned();
        let info = info.clone();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(&path, &info));
            ctx.request_repaint();
        });
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        info: &Inspection,
        busy: bool,
    ) -> Option<Action> {
        if self.path.as_deref() != Some(path)
            || self.head != info.head
            || self.branch != info.branch
        {
            self.begin(ui, path, info);
        }
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(result) => {
                    self.result = Some(result);
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err("Graph loading stopped. Refresh to retry.".into()));
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        let mut action = None;
        egui::Frame::group(ui.style()).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{ui.heading(crate::i18n::tr("Project versions"));ui.separator();ui.strong(crate::i18n::format("Working on {}", &[&info.branch.to_string()]));});
            ui.label(crate::i18n::tr("Review your changes → create a local version (commit) → share with the server (push)."));
            ui.horizontal_wrapped(|ui|{if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Review my changes"))).clicked(){action=Some(Action::Changes);}
if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Branches / switch…"))).clicked(){action=Some(Action::Branch(String::new()));}
if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Server & sync settings"))).clicked(){action=Some(Action::Settings);}});
        });
        let graph = match &self.result {
            Some(Ok(graph)) => graph,
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
                return action;
            }
            None => {
                ui.spinner();
                ui.label(crate::i18n::tr("Loading version graph…"));
                return action;
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::i18n::tr("Local branches"));
            for (name, _) in graph
                .refs
                .iter()
                .filter(|(name, _)| name.starts_with("refs/heads/"))
                .take(12)
            {
                let short = name.trim_start_matches("refs/heads/");
                if ui
                    .add_enabled(
                        !busy && short != info.branch,
                        egui::Button::new(short.to_owned()).selected(short == info.branch),
                    )
                    .on_hover_text(crate::i18n::tr("Review this branch, compare changes or switch safely"))
                    .clicked()
                {
                    action = Some(Action::Branch(short.into()));
                }
            }
        });
        ui.weak(crate::i18n::tr("Lines follow real parent commits. The ring marks your current version. Server branch labels are cached; refresh them with Fetch under Server & settings."));
        ui.horizontal(|ui| {
            let changed = ui
                .add(
                    crate::theme::field(&mut self.query)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Find a message, author, branch or commit…")))
                        .desired_width(ui.available_width().min(400.))
                        .char_limit(256),
                )
                .changed();
            let matching: Vec<usize> = graph
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| matches_query(row, graph, &self.query))
                .map(|(i, _)| i)
                .collect();
            if changed && !self.query.is_empty() {
                if let Some(index) = matching.first() {
                    self.selected = Some(graph.rows[*index].node.commit.id.clone());
                    self.scroll_to = Some(*index);
                }
            }
            if ui
                .add_enabled(
                    !matching.is_empty() && !self.query.is_empty(),
                    egui::Button::new(crate::i18n::tr("Next match")),
                )
                .clicked()
            {
                let current = graph
                    .rows
                    .iter()
                    .position(|r| Some(&r.node.commit.id) == self.selected.as_ref())
                    .unwrap_or(0);
                let index = matching
                    .iter()
                    .copied()
                    .find(|i| *i > current)
                    .unwrap_or(matching[0]);
                self.selected = Some(graph.rows[index].node.commit.id.clone());
                self.scroll_to = Some(index);
            }
            if !self.query.is_empty() {
                ui.weak(crate::i18n::format("{} matches · graph stays complete", &[&(matching.len()).to_string()]));
            }
        });
        let mut area = egui::ScrollArea::vertical()
            .id_salt("version-graph")
            .max_height(360.);
        if let Some(index) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(index as f32 * 48.);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            area.show_rows(ui, 48., graph.rows.len(), |ui, range| {
                for i in range {
                    let row = &graph.rows[i];
                    let response = draw_row(
                        ui,
                        row,
                        graph,
                        info.head.as_deref(),
                        self.selected.as_deref() == Some(&row.node.commit.id),
                        !matches_query(row, graph, &self.query),
                    );
                    if response.clicked() {
                        self.selected = Some(row.node.commit.id.clone());
                    }
                }
            });
        });
        if graph.rows.is_empty() {
            ui.label(crate::i18n::tr("No committed versions yet. Start with Review my changes and create your first commit."));
        }
        ui.weak(crate::i18n::tr(if graph.truncated {
            "Latest 200 repository commits shown; older lines continue beyond this view."
        } else {
            "Repository-wide history · file-specific history remains available under File history."
        }));
        if self.selected.is_none() {
            self.selected = info
                .head
                .clone()
                .filter(|head| graph.rows.iter().any(|row| &row.node.commit.id == head))
                .or_else(|| graph.rows.first().map(|row| row.node.commit.id.clone()));
        }
        if let Some(row) = graph
            .rows
            .iter()
            .find(|row| Some(&row.node.commit.id) == self.selected.as_ref())
        {
            egui::Frame::group(ui.style()).show(ui,|ui|{ui.strong(&row.node.commit.subject);ui.label(format!("{} · {}",row.node.author,row.node.commit.date));ui.horizontal_wrapped(|ui|{if ui.small_button(&row.node.commit.id[..12]).on_hover_text(crate::i18n::tr("Copy full version ID")).clicked(){ui.ctx().copy_text(row.node.commit.id.clone());}
if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Compare project with saved file"))).clicked(){action=Some(Action::Compare(row.node.commit.clone()));}});ui.weak(crate::i18n::tr("Compare: selected committed version → current saved project. Unsaved editor changes are excluded."));});
        }
        action
    }
}
fn matches_query(row: &Row, graph: &Graph, query: &str) -> bool {
    let names = graph
        .refs
        .iter()
        .filter(|(_, id)| id == &row.node.commit.id)
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let haystack = format!(
        "{} {} {} {names}",
        row.node.commit.subject, row.node.author, row.node.commit.id
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: char, parents: &[char]) -> Node {
        Node {
            commit: Commit {
                id: id.to_string().repeat(40),
                date: "2026-11-07".into(),
                subject: "Version".into(),
            },
            parents: parents.iter().map(|c| c.to_string().repeat(40)).collect(),
            author: "Technician".into(),
        }
    }
    #[test]
    fn topology_keeps_merge_parents_and_shared_ancestors_without_duplicate_lanes() {
        let (rows, width) = layout(vec![
            node('a', &['b', 'c']),
            node('b', &['d']),
            node('c', &['d']),
            node('d', &[]),
        ]);
        assert_eq!(width, 2);
        assert_eq!(rows[0].after.len(), 2);
        assert_eq!(rows[2].after, vec!["d".repeat(40)]);
        assert!(rows[3].after.is_empty());
        for row in rows {
            let mut unique = row.after.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), row.after.len());
            assert_eq!(row.before[row.lane], row.node.commit.id);
        }
    }
    #[test]
    fn independent_roots_and_boundary_parents_remain_visible() {
        let (rows, width) = layout(vec![node('a', &['b']), node('c', &[])]);
        assert_eq!(width, 2);
        assert_eq!(rows[1].after, vec!["b".repeat(40)]);
    }
    #[test]
    fn graph_records_preserve_root_parent_and_unicode_but_reject_bad_identity() {
        let bytes = format!(
            "{}\x00\x002026-11-07\x00Tekniker Øst\x00Første versjon\x00",
            "a".repeat(40)
        );
        let result = nodes(bytes.as_bytes()).unwrap();
        assert!(result[0].parents.is_empty());
        assert_eq!(result[0].author, "Tekniker Øst");
        assert!(nodes(b"bad\x00\x002026\x00A\x00B\x00").is_err());
    }
}
#[cfg(test)]
mod integration_tests {
    use super::*;
    fn fixture(root: &Path) -> PathBuf {
        std::fs::create_dir(root).unwrap();
        let hooks = root.join("empty-hooks");
        std::fs::create_dir(&hooks).unwrap();
        let command = |args: &[&str]| {
            let mut cmd = git(root);
            cmd.arg("-c")
                .arg(format!("core.hooksPath={}", hooks.display()))
                .args(["-c", "commit.gpgSign=false"])
                .args(args);
            checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
        };
        command(&["init", "-b", "main"]);
        command(&["config", "user.name", "Procerion demo"]);
        command(&["config", "user.email", "demo@example.invalid"]);
        let path = root.join("Commissioning.procerion");
        let source = crate::Studio::new().project_text().unwrap();
        std::fs::write(&path, &source).unwrap();
        command(&["add", "Commissioning.procerion"]);
        command(&["commit", "-m", "Initial commissioning project"]);
        command(&["switch", "-c", "io-check"]);
        std::fs::write(&path, format!("{source}\n# Mapped digital I/O\n")).unwrap();
        command(&["add", "Commissioning.procerion"]);
        command(&["commit", "-m", "Map WAGO digital inputs and outputs"]);
        command(&["switch", "main"]);
        std::fs::write(
            root.join("Commissioning.txt"),
            "Check the physical input before commissioning",
        )
        .unwrap();
        command(&["add", "Commissioning.txt"]);
        command(&["commit", "-m", "Document site commissioning checks"]);
        command(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        command(&["switch", "-c", "energy-control"]);
        std::fs::write(
            &path,
            format!("{source}\n# Energy control working branch\n"),
        )
        .unwrap();
        command(&["add", "Commissioning.procerion"]);
        command(&[
            "commit",
            "-m",
            "Prepare energy control for the demonstration",
        ]);
        command(&["switch", "main"]);
        command(&[
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            "Approve and merge tested I/O mapping",
            "io-check",
        ]);
        path
    }
    #[test]
    #[ignore = "requires installed Git; creates an isolated graph and merge fixture"]
    fn real_graph_reads_merge_parents_and_refs_without_touching_the_project() {
        let root = std::env::temp_dir().join(format!(
            "procerion-graph-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if self.0.parent() == Some(std::env::temp_dir().as_path())
                    && self
                        .0
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("procerion-graph-test-")
                {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let _cleanup = Cleanup(root.clone());
        let path = fixture(&root);
        let info = inspect(&path).unwrap().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let graph = read(&path, &info).unwrap();
        assert_eq!(graph.rows.len(), 5);
        assert!(graph.rows.iter().any(|r| r.node.parents.len() == 2));
        assert!(graph.lanes >= 2);
        assert!(graph
            .refs
            .iter()
            .any(|(name, _)| name == "refs/heads/energy-control"));
        assert!(graph
            .refs
            .iter()
            .any(|(name, _)| name == "refs/remotes/origin/main"));
        let rows: std::collections::HashMap<_, _> = graph
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.node.commit.id.clone(), i))
            .collect();
        for (i, row) in graph.rows.iter().enumerate() {
            for parent in &row.node.parents {
                if let Some(parent_index) = rows.get(parent) {
                    assert!(*parent_index > i);
                }
            }
        }
        let after = inspect(&path).unwrap().unwrap();
        assert_eq!(after.head, info.head);
        assert_eq!(after.index_entry, info.index_entry);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let selected = graph
            .rows
            .iter()
            .find(|r| r.node.parents.len() == 2)
            .unwrap();
        let mut captured = info.clone();
        captured.history.push(selected.node.commit.clone());
        assert!(compare_at(&path, &captured, Some(&selected.node.commit.id)).is_ok());
    }
    #[test]
    #[ignore = "writes a preview fixture only to an explicitly supplied new directory"]
    fn write_graph_preview_fixture() {
        let root = PathBuf::from(
            std::env::var("PROCERION_GRAPH_FIXTURE").expect("Set PROCERION_GRAPH_FIXTURE"),
        );
        assert!(!root.exists());
        fixture(&root);
    }
}
