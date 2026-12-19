//! Readable captured comparison overview; never depends on active UI filters.
use super::*;
fn section<T>(
    out: &mut String,
    title: &str,
    snapshot: &Option<Result<Vec<T>, String>>,
    entries: impl FnOnce(&[T]) -> Vec<String>,
) {
    out.push_str(&format!("\n{title}\n"));
    match snapshot {
        Some(Ok(items)) => {
            let entries = entries(items);
            out.push_str(&format!("Changed items: {}\n", entries.len()));
            for entry in entries {
                out.push_str("- ");
                out.push_str(&entry);
                out.push('\n');
            }
        }
        Some(Err(error)) => out.push_str(&format!(
            "Analysis failed: {error}\nOpen Raw file to inspect the complete patch.\n"
        )),
        None => {
            out.push_str("Analysis unavailable. Open Raw file to inspect the complete patch.\n")
        }
    }
}
pub(super) fn text(diff: &Diff) -> String {
    let mut out = format!(
        "Procerion project comparison\nBefore: {:?}\nAfter: {:?}\nBaseline: {}\nScope: {}\n",
        diff.versions.0, diff.versions.1, diff.base, diff.description
    );
    if let Some(label) = &diff.baseline_label {
        out.push_str(&format!("Comparison: {label}\n"));
    }
    out.push_str("Overview includes all captured items, regardless of search or selected tab. No files are restored or changed by this report.\n");
    section(&mut out, "ST sources", &diff.sources, |items| {
        items
            .iter()
            .map(|change| format!("{} · {:?}", change.status, change.label))
            .collect()
    });
    section(&mut out, "FBD networks", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Fbd)
    });
    section(&mut out, "LD networks", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Ld)
    });
    section(&mut out, "SFC charts", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Sfc)
    });
    section(
        &mut out,
        "Project setup sections",
        &diff.setup,
        setup_compare::review_entries,
    );
    if let Some(Ok(changes)) = &diff.setup {
        for change in changes {
            out.push('\n');
            out.push_str(&setup_compare::section_summary(change));
        }
    }
    out.push_str(if diff.patch.is_empty(){"\nRaw patch: no differences.\n"}else{"\nRaw patch: available separately with Copy diff. Unclassified changes may be present in the raw patch.\n"});
    out
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\"', "&quot;")
        .replace('\'', "&#39;")
}
fn html_section<T>(
    out: &mut String,
    title: &str,
    snapshot: &Option<Result<Vec<T>, String>>,
    entries: impl FnOnce(&[T]) -> Vec<String>,
) {
    out.push_str(&format!("<section><h2>{}</h2>", escape(title)));
    match snapshot {
        Some(Ok(items)) => {
            let entries = entries(items);
            out.push_str(&format!(
                "<p class=muted>Changed items: {}</p>",
                entries.len()
            ));
            if entries.is_empty() {
                out.push_str("<p>No changes in this view.</p>");
            } else {
                out.push_str("<ul>");
                for entry in entries {
                    out.push_str(&format!("<li>{}</li>", escape(&entry)));
                }
                out.push_str("</ul>");
            }
        }
        Some(Err(error)) => out.push_str(&format!(
            "<p class=warning>Analysis failed: {}</p>",
            escape(error)
        )),
        None => out.push_str(
            "<p class=warning>Analysis unavailable. Use the raw patch for this view.</p>",
        ),
    }
    out.push_str("</section>");
}
fn html_setup_fields(out: &mut String, changes: &[setup_compare::Change]) {
    for change in changes {
        out.push_str(&format!(
            "<section><h2>{}</h2><p class=muted>{}</p>",
            escape(&change.section),
            escape(&change.scope)
        ));
        match &change.details {
            Some(Ok(fields)) if !fields.is_empty() => {
                out.push_str("<div class=fields><table><thead><tr><th scope=col>Field</th><th scope=col>Before</th><th scope=col>After</th></tr></thead><tbody>");
                for field in fields {
                    out.push_str(&format!("<tr><th scope=row>{}</th>", escape(&field.field)));
                    for value in [&field.before, &field.after] {
                        match value {
                            None => out.push_str("<td><em>(absent)</em></td>"),
                            Some(value) if value.is_empty() => out.push_str("<td><em>(empty value)</em></td>"),
                            Some(value) => out.push_str(&format!("<td><pre>{}</pre></td>", escape(value))),
                        }
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table></div>");
            }
            Some(Ok(_)) => out.push_str("<p>No field value changes; structure or ordering may differ. Consult the raw patch.</p>"),
            Some(Err(error)) => out.push_str(&format!("<p class=warning>Field analysis failed: {}</p>", escape(error))),
            None => out.push_str("<p class=warning>Field details unavailable. Consult the raw patch.</p>"),
        }
        out.push_str("</section>");
    }
}
fn html(diff: &Diff) -> String {
    let mut out=r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><title>Procerion project comparison</title><style>
.fields{overflow-x:auto}table{width:100%;border-collapse:collapse;table-layout:fixed}th,td{border:1px solid #cddde0;padding:10px;text-align:left;vertical-align:top;overflow-wrap:anywhere}thead{background:#f2f7f8}pre{margin:0;white-space:pre-wrap;overflow-wrap:anywhere;font:13px/1.5 monospace}th{font-weight:600}body{margin:0;background:#eef2f5;color:#1f2937;font:15px/1.55 'Segoe UI',system-ui,sans-serif}main{max-width:1050px;margin:40px auto;padding:0 24px 40px}header{border-top:5px solid #08777c;padding:24px;background:white;border-radius:8px}h1{font-size:28px;margin:8px 0 20px}h2{font-size:20px;margin:0 0 12px}.brand{font-weight:600;color:#08777c}.versions{display:grid;grid-template-columns:1fr 1fr;gap:16px}.version{background:#f2f7f8;padding:16px;border:1px solid #cddde0;border-radius:6px}.version strong{display:block;color:#42546a}.version p{margin:6px 0 0;white-space:pre-wrap}.muted{color:#516276}.warning{color:#853d00;background:#fff3dc;padding:12px;border-radius:4px}section{margin-top:18px;padding:24px;background:white;border:1px solid #d8e0e6;border-radius:8px}p,li,code{overflow-wrap:anywhere}li{padding:6px 0;white-space:pre-wrap}code{font-size:13px}footer{padding:20px 4px;color:#516276}@media(max-width:650px){.versions{grid-template-columns:1fr}main{margin:16px auto;padding:0 12px 24px}section,header{padding:16px}}@media print{body{background:white}main{max-width:none;margin:0;padding:0}header,section{border-radius:0}h2{break-after:avoid}.version,li{break-inside:avoid}footer{font-size:12px}}
</style></head><body><main><header><div class="brand">Procerion Logic Studio</div><h1>Project comparison</h1><div class="versions">"#.to_owned();
    for (label, value) in [("Before", &diff.versions.0), ("After", &diff.versions.1)] {
        out.push_str(&format!(
            "<div class=version><strong>{label}</strong><p>{}</p></div>",
            escape(value)
        ));
    }
    out.push_str(&format!(
        "</div><p class=muted>Baseline: <code>{}</code></p><p>{}</p>",
        escape(&diff.base),
        escape(&diff.description)
    ));
    if let Some(label) = &diff.baseline_label {
        out.push_str(&format!("<p>{}</p>", escape(label)));
    }
    out.push_str("</header>");
    html_section(&mut out, "ST sources", &diff.sources, |items| {
        items
            .iter()
            .map(|change| format!("{} · {}", change.status, change.label))
            .collect()
    });
    html_section(&mut out, "FBD networks", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Fbd)
    });
    html_section(&mut out, "LD networks", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Ld)
    });
    html_section(&mut out, "SFC charts", &diff.diagrams, |items| {
        diagram_compare::review_entries(items, diagram_compare::Lang::Sfc)
    });
    html_section(
        &mut out,
        "Project setup sections",
        &diff.setup,
        setup_compare::review_entries,
    );
    if let Some(Ok(changes)) = &diff.setup {
        html_setup_fields(&mut out, changes);
    }
    out.push_str("<footer>All captured changes are included regardless of active search or selected tab. This overview does not embed the raw patch; additional unclassified changes may exist there. Exporting does not change project files, branches or runtime state.</footer></main></body></html>");
    out
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Format {
    #[default]
    Html,
    Text,
}
impl Format {
    fn extension(self) -> &'static str {
        if self == Self::Html {
            "html"
        } else {
            "txt"
        }
    }
    fn label(self) -> &'static str {
        if self == Self::Html {
            "HTML"
        } else {
            "Text"
        }
    }
}
fn write_report(path: &Path, content: &str, format: Format) -> Result<(), String> {
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let allowed = if format == Format::Html {
        extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
    } else {
        extension.eq_ignore_ascii_case("txt")
    };
    if !allowed {
        return Err(format!(
            "Choose a .{} report file. No file was written.",
            format.extension()
        ));
    }
    std::fs::write(path, content).map_err(|error| format!("Could not save report: {error}"))
}
fn validate_report_path(path: &Path) -> Result<(), String> {
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    if !["html", "htm", "txt"]
        .iter()
        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        || !path.is_absolute()
        || !path.is_file()
    {
        return Err("The saved report is unavailable. Save a new HTML or text report.".into());
    }
    Ok(())
}
fn open_report(path: &Path) -> Result<(), String> {
    validate_report_path(path)?;
    #[cfg(target_os = "windows")]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer.exe");
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open report: {error}"))
}
#[derive(Clone)]
struct ReportSnapshot {
    versions: (String, String),
    baseline: String,
    description: String,
}
impl ReportSnapshot {
    fn capture(diff: &Diff) -> Self {
        Self {
            versions: diff.versions.clone(),
            baseline: diff.base.clone(),
            description: diff.description.clone(),
        }
    }
}
struct SavedReport {
    path: PathBuf,
    snapshot: ReportSnapshot,
}
#[derive(Default)]
pub(super) struct Exporter {
    format: Format,
    receiver: Option<mpsc::Receiver<Result<Option<PathBuf>, String>>>,
    message: Option<(bool, String)>,
    saved_report: Option<SavedReport>,
    pending_snapshot: Option<ReportSnapshot>,
}
impl Exporter {
    fn finish(&mut self, result: Result<Option<PathBuf>, String>) {
        let snapshot = self.pending_snapshot.take();
        self.message = Some(match result {
            Ok(Some(path)) => {
                let message = format!("Saved review: {}", path.display());
                if let Some(snapshot) = snapshot {
                    self.saved_report = Some(SavedReport { path, snapshot });
                }
                (false, message)
            }
            Ok(None) => (false, "Report export cancelled".into()),
            Err(error) => (true, error),
        });
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, diff: &Diff) {
        if let Some(receiver) = &self.receiver {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "Report export stopped. Check whether a file was saved before retrying.".into(),
                )),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.receiver = None;
                self.finish(result);
            }
        }
        ui.add_enabled_ui(self.receiver.is_none(),|ui|{
            egui::ComboBox::from_id_salt("git-review-export-format").selected_text(self.format.label()).show_ui(ui,|ui|{
                ui.selectable_value(&mut self.format,Format::Html,crate::i18n::tr("HTML report"));ui.selectable_value(&mut self.format,Format::Text,crate::i18n::tr("Text report"));
            });
            if ui.button(crate::i18n::tr("Save review…")).on_hover_text(crate::i18n::tr("Save the captured comparison overview. Includes every changed item regardless of search. The raw patch is not embedded.")).clicked(){
                self.pending_snapshot=Some(ReportSnapshot::capture(diff));
                let format=self.format;let content=if format==Format::Html {html(diff)}else{text(diff)};
                let (sender,receiver)=mpsc::channel();let ctx=ui.ctx().clone();self.message=None;
                match std::thread::Builder::new().name("git-review-export".into()).spawn(move||{
                    let result=(||{
                        let Some(path)=rfd::FileDialog::new().set_title("Save comparison review").add_filter(format.label(),&[format.extension()]).set_file_name(format!("project-comparison.{}",format.extension())).save_file()else{return Ok(None);};
                        write_report(&path,&content,format)?;Ok(Some(path))
                    })();let _=sender.send(result);ctx.request_repaint();
                }){Ok(_)=>self.receiver=Some(receiver),Err(error)=>self.finish(Err(format!("Could not start report export: {error}")))}
            }
        });
        if self.receiver.is_some() {
            ui.spinner();
            ui.label(crate::i18n::tr("Saving review…"));
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
    pub(super) fn status(&mut self, ui: &mut egui::Ui) {
        if let Some(saved) = &self.saved_report {
            let path = saved.path.clone();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Open report")
                    .on_hover_text(
                        crate::i18n::tr("Open the last successfully saved report in its default application"),
                    )
                    .clicked()
                {
                    if let Err(error) = open_report(&path) {
                        self.message = Some((true, error));
                    }
                }
                if ui.button(crate::i18n::tr("Copy path")).clicked() {
                    copy_comparison(
                        ui.ctx(),
                        path.to_string_lossy().into_owned(),
                        "Report path copied",
                    );
                }
                ui.add(
                    egui::Label::new(crate::i18n::format("Last saved report: {}", &[&(path.display()).to_string()])).truncate(),
                )
                .on_hover_text(path.display().to_string());
            });
        }
        if let Some(saved) = &self.saved_report {
            egui::CollapsingHeader::new(crate::i18n::tr("Saved report details")).id_salt("git-saved-report-details").show(ui, |ui| {
                for (label, value) in [("Before", &saved.snapshot.versions.0), ("After", &saved.snapshot.versions.1), ("Baseline", &saved.snapshot.baseline), ("Comparison", &saved.snapshot.description)] {
                    ui.add(egui::Label::new(format!("{label}: {value}")).truncate()).on_hover_text(value);
                }
                ui.weak(crate::i18n::tr("Captured when Save review was clicked. This report may belong to an earlier comparison."));
            });
        }
        if let Some((error, message)) = &self.message {
            ui.add(
                egui::Label::new(egui::RichText::new(message).color(if *error {
                    crate::theme::error()
                } else {
                    crate::theme::text()
                }))
                .truncate(),
            )
            .on_hover_text(message);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Diff {
        Diff {
            diagrams: None,
            sources: None,
            setup: None,
            new_file: false,
            baseline_label: None,
            versions: ("Commit before".into(), "Saved file after".into()),
            branch_status: None,
            description: "Captured test snapshots".into(),
            base: "a".repeat(40),
            patch: "private raw body".into(),
            lines: vec![],
        }
    }
    #[test]
    fn exports_all_setup_field_values_with_escaped_html_and_distinct_missing_values() {
        let mut diff = fixture();
        let before = "schema_version=8\n[task]\nname='MainTask'\ninterval_ms=100\n";
        let after = "schema_version=8\n[task]\nname='MainTask'\ninterval_ms=200\n";
        diff.setup = Some(setup_compare::compare(Some(before), Some(after)));
        let report = text(&diff);
        assert!(report.contains("Before: \"100 ms\""));
        assert!(report.contains("After: \"200 ms\""));
        let report = html(&diff);
        assert!(report.contains("<pre>100 ms</pre>"));
        assert!(report.contains("<pre>200 ms</pre>"));
        let changes = vec![setup_compare::Change {
            scope: "PLC <Ægir>".into(),
            section: "Fields".into(),
            status: "Modified",
            details: Some(Ok(vec![
                setup_compare::FieldChange {
                    field: "<script>".into(),
                    before: None,
                    after: Some(String::new()),
                },
                setup_compare::FieldChange {
                    field: "Notes".into(),
                    before: Some("old\nvalue".into()),
                    after: Some("<script>& Ægir".into()),
                },
            ])),
        }];
        let mut report = String::new();
        html_setup_fields(&mut report, &changes);
        assert!(report.contains("(absent)"));
        assert!(report.contains("(empty value)"));
        assert!(report.contains("old\nvalue"));
        assert!(report.contains("&lt;script&gt;&amp; Ægir"));
        assert!(!report.contains("<script>"));
    }
    #[test]
    fn saved_report_retains_original_snapshot_across_new_comparisons_cancel_and_failure() {
        let mut diff = fixture();
        let mut exporter = Exporter {
            pending_snapshot: Some(ReportSnapshot::capture(&diff)),
            ..Default::default()
        };
        diff.versions.0 = "Later comparison".into();
        exporter.finish(Ok(Some(PathBuf::from("original.html"))));
        assert_eq!(
            exporter.saved_report.as_ref().unwrap().snapshot.versions.0,
            "Commit before"
        );
        for result in [Ok(None), Err("Write failed".into())] {
            exporter.pending_snapshot = Some(ReportSnapshot::capture(&diff));
            exporter.finish(result);
            assert!(exporter.pending_snapshot.is_none());
            assert_eq!(
                exporter.saved_report.as_ref().unwrap().path,
                PathBuf::from("original.html")
            );
            assert_eq!(
                exporter.saved_report.as_ref().unwrap().snapshot.versions.0,
                "Commit before"
            );
        }
        exporter.pending_snapshot = Some(ReportSnapshot::capture(&diff));
        exporter.finish(Ok(Some(PathBuf::from("new.txt"))));
        assert_eq!(
            exporter.saved_report.as_ref().unwrap().snapshot.versions.0,
            "Later comparison"
        );
    }
    #[test]
    fn report_keeps_both_diagram_languages_and_complete_source_and_setup_lists() {
        let mut diff = fixture();
        diff.sources = Some(source_compare::compare(
            None,
            Some("schema_version=8\nmain='code'\n"),
        ));
        let mut project:toml::Value="schema_version=8\n[[objects]]\nname='FBD Ægir'\nlanguage='Fbd'\n[[objects]]\nname='LD Ægir'\nlanguage='Ld'\n".parse().unwrap();
        let objects = project["objects"].as_array_mut().unwrap();
        objects[0].as_table_mut().unwrap().insert(
            "fbd".into(),
            toml::Value::try_from(crate::networks::Document::demo()).unwrap(),
        );
        objects[1].as_table_mut().unwrap().insert(
            "ladder".into(),
            toml::Value::try_from(crate::ladder::Document::default()).unwrap(),
        );
        diff.diagrams = Some(diagram_compare::compare(None, Some(&project.to_string())));
        let mut setup = "schema_version=8\nmain='code'\n".to_owned();
        for id in 1..=650 {
            setup.push_str(&format!(
                "[[devices]]\nid={id}\nname='PLC {id}'\npackage='test'\nmodel='virtual'\n"
            ));
        }
        diff.setup = Some(setup_compare::compare(None, Some(&setup)));
        let out = text(&diff);
        assert!(out.contains("FBD Ægir"));
        assert!(out.contains("LD Ægir"));
        assert!(out.contains("PLC 650"));
        assert!(out.contains("Added"));
        assert!(out.contains("Before: \"Commit before\""));
        assert!(out.contains("After: \"Saved file after\""));
        assert!(out.contains(&"a".repeat(40)));
        assert!(!out.contains("private raw body"));
    }
    #[test]
    fn html_report_escapes_snapshot_content_and_contains_no_external_resources() {
        let mut diff = fixture();
        diff.versions.0 = "<script>alert('Ægir & PLC')</script>".into();
        diff.description = r#""quoted" <scope> & notes"#.into();
        let report = html(&diff);
        assert!(!report.contains("<script>"));
        assert!(report.contains("&lt;script&gt;"));
        assert!(report.contains("Ægir &amp; PLC"));
        assert!(report.contains("&quot;quoted&quot; &lt;scope&gt;"));
        assert!(report.contains("Content-Security-Policy"));
        assert!(report.contains("@media print"));
        assert!(!report.contains("<link"));
        assert!(!report.contains("private raw body"));
    }
    #[test]
    fn report_writer_rejects_project_paths_and_writes_exact_utf8() {
        let root = std::env::temp_dir().join(format!(
            "procerion-review-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let project = root.join("keep.procerion");
        std::fs::write(&project, "original project").unwrap();
        assert!(write_report(&project, "replacement", Format::Html).is_err());
        assert_eq!(
            std::fs::read_to_string(&project).unwrap(),
            "original project"
        );
        assert!(validate_report_path(&project).is_err());
        assert!(validate_report_path(&root.join("missing.html")).is_err());
        let report = root.join("review.txt");
        write_report(&report, "Ægir\nBefore → After", Format::Text).unwrap();
        assert_eq!(
            std::fs::read_to_string(&report).unwrap(),
            "Ægir\nBefore → After"
        );
        assert!(validate_report_path(&report).is_ok());
        std::fs::remove_file(report).unwrap();
        std::fs::remove_file(project).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn report_does_not_treat_failed_or_missing_analysis_as_zero_changes() {
        let mut diff = fixture();
        diff.sources = Some(Err("Malformed project Ægir".into()));
        diff.setup = Some(Ok(vec![]));
        let out = text(&diff);
        assert!(out.contains("ST sources\nAnalysis failed: Malformed project Ægir"));
        assert!(out.contains("FBD networks\nAnalysis unavailable"));
        assert!(out.contains("Project setup sections\nChanged items: 0"));
    }
}
