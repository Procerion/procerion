//! Project inventory report snapshots shared by HTML, JSON and CSV exporters.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
#[path = "report_fbd.rs"]
mod fbd_svg;
#[path = "report_ladder.rs"]
mod ladder_svg;
#[path = "report_markdown.rs"]
mod markdown;
#[path = "report_io.rs"]
pub(crate) mod io;
#[derive(Serialize)]
struct Snapshot {
    report_schema: u32,
    studio_version: String,
    generated_unix_seconds: u64,
    generated_utc: String,
    snapshot_sha256: String,
    contains_unsaved_changes: bool,
    information: Option<project_info::Information>,
    project_name: String,
    controller_count: usize,
    object_count: usize,
    controllers: Vec<Controller>,
    objects: Vec<ProgramObject>,
    library_exports: Vec<LibraryExport>,
    local_task: crate::task::Settings,
    mapping_verification: String,
    /// The Git commit of the project file, when it is in a working tree (schema 8).
    #[serde(skip_serializing_if = "Option::is_none")]
    git: Option<crate::project_git::ReportHead>,
    /// Every channel of the device view with its address and variable (schema 8).
    io_addresses: Vec<io::IoRow>,
    /// Alarms, recipes, services and the rest a program takes to the PLC (schema 8).
    plc_setup: Vec<io::PlcSetup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<Vec<Source>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ladders: Option<Vec<LadderDiagram>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fbds: Option<Vec<FbdDiagram>>,
}
#[derive(Serialize)]
struct FbdDiagram {
    owner_id: Option<u64>,
    object_index: usize,
    name: String,
    document: crate::networks::Document,
}
#[derive(Serialize)]
struct LadderDiagram {
    owner_id: Option<u64>,
    object_index: usize,
    name: String,
    document: crate::ladder::Document,
}
#[derive(Serialize)]
struct Source {
    owner_id: Option<u64>,
    object_index: Option<usize>,
    name: String,
    language: String,
    content_kind: String,
    sha256: String,
    text: String,
}
impl Source {
    fn new(
        owner_id: Option<u64>,
        object_index: Option<usize>,
        name: &str,
        language: &str,
        content_kind: &str,
        text: &str,
    ) -> Self {
        Self {
            owner_id,
            object_index,
            name: name.into(),
            language: language.into(),
            content_kind: content_kind.into(),
            sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
            text: text.into(),
        }
    }
}
#[derive(Serialize)]
struct Controller {
    id: u64,
    name: String,
    package_id: String,
    model_id: String,
    model_name: String,
    task: crate::task::Settings,
    couplers: Vec<Coupler>,
}
#[derive(Serialize)]
struct Coupler {
    id: u64,
    name: String,
    definition: String,
    version: String,
    protocol: String,
    bus: String,
    endpoint: String,
    unit_id: u8,
    modules: Vec<Module>,
}
#[derive(Serialize)]
struct Module {
    slot: u16,
    model: String,
    metadata_version: String,
    channel_count: usize,
    channels: Vec<crate::io_mapping::Channel>,
}
#[derive(Serialize)]
struct ProgramObject {
    owner_id: Option<u64>,
    name: String,
    kind: String,
    language: String,
}
#[derive(Serialize)]
struct LibraryExport {
    owner_id: Option<u64>,
    object_name: String,
    library_id: String,
    version: String,
    namespace: String,
    license: String,
    package_sha256: String,
    source_sha256: String,
}
impl Snapshot {
    fn capture(studio: &Studio) -> Result<Self, String> {
        let project = studio.project_text()?;
        let generated_unix_seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_secs();
        Ok(Self {
            report_schema: 8,
            studio_version: env!("CARGO_PKG_VERSION").into(),
            generated_unix_seconds,
            generated_utc: utc_date(generated_unix_seconds),
            snapshot_sha256: format!("{:x}", Sha256::digest(project.as_bytes())),
            contains_unsaved_changes: studio.project_path.is_none() || studio.has_unsaved_changes(),
            information: studio.project_info.clone().map(|mut info| {
                // A report names embedded documents; their contents stay in the project.
                for document in &mut info.documents {
                    if let Some(file) = &mut document.file {
                        file.data.clear();
                    }
                }
                info
            }),
            project_name: studio.project_name(),
            controller_count: studio.instances.len(),
            object_count: studio.objects.len(),
            local_task: studio.runtime.task.clone(),
            git: studio.project_path.as_deref().and_then(crate::project_git::report_head),
            io_addresses: io::rows(studio),
            plc_setup: io::plc_setups(studio),
            sources: None,
            ladders: None,
            fbds: None,
            mapping_verification:
                "Project configuration only; runtime inclusion and live operation are not evaluated"
                    .into(),
            controllers: studio
                .instances
                .iter()
                .map(|device| Controller {
                    id: device.id,
                    name: device.name.clone(),
                    package_id: device.entry.package.id.clone(),
                    model_id: device.entry.model.id.clone(),
                    model_name: device.entry.model.name.clone(),
                    task: device.runtime.task.clone(),
                    couplers: device
                        .remote_io
                        .iter()
                        .map(|coupler| Coupler {
                            id: coupler.id,
                            name: coupler.name.clone(),
                            definition: coupler.definition.clone(),
                            version: coupler.version.clone(),
                            protocol: coupler.protocol.clone(),
                            bus: coupler.bus.clone(),
                            endpoint: coupler.endpoint.clone(),
                            unit_id: coupler.unit,
                            modules: coupler
                                .modules
                                .iter()
                                .map(|module| Module {
                                    slot: module.slot,
                                    model: module.model.clone(),
                                    metadata_version: module.version.clone(),
                                    channel_count: module.channels.len(),
                                    channels: module.channels.clone(),
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
            objects: studio
                .objects
                .iter()
                .map(|object| ProgramObject {
                    owner_id: object.owner,
                    name: object.name.clone(),
                    kind: object.kind.label().into(),
                    language: object.language.id().into(),
                })
                .collect(),
            library_exports: studio
                .objects
                .iter()
                .filter_map(|object| {
                    object.library.as_ref().map(|lock| LibraryExport {
                        owner_id: object.owner,
                        object_name: object.name.clone(),
                        library_id: lock.id.clone(),
                        version: lock.version.clone(),
                        namespace: lock.namespace.clone(),
                        license: lock.license.clone(),
                        package_sha256: lock.package_sha256.clone(),
                        source_sha256: lock.source_sha256.clone(),
                    })
                })
                .collect(),
        })
    }
    fn include_sources(&mut self, studio: &Studio) -> Result<(), String> {
        for object in studio
            .objects
            .iter()
            .filter(|object| object.language == objects::Language::Fbd)
        {
            object
                .fbd
                .document
                .validate()
                .map_err(|error| format!("{}: {error}", object.name))?;
        }
        self.fbds = Some(
            studio
                .objects
                .iter()
                .enumerate()
                .filter(|(_, object)| object.language == objects::Language::Fbd)
                .map(|(index, object)| FbdDiagram {
                    owner_id: object.owner,
                    object_index: index,
                    name: object.name.clone(),
                    document: object.fbd.document.clone(),
                })
                .collect(),
        );
        let mut sources = vec![Source::new(
            None,
            None,
            "Main",
            "st",
            "ST source",
            studio.main_source(None),
        )];
        for device in &studio.instances {
            sources.push(Source::new(
                Some(device.id),
                None,
                "Main",
                "st",
                "ST source",
                studio.main_source(Some(device.id)),
            ));
        }
        for (index, object) in studio.objects.iter().enumerate() {
            let (kind, text) = match object.language {
                objects::Language::St => ("ST source", object.source.as_str()),
                objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc => {
                    ("Declarations only", object.declarations.as_str())
                }
                _ => continue,
            };
            sources.push(Source::new(
                object.owner,
                Some(index),
                &object.name,
                object.language.id(),
                kind,
                text,
            ));
        }
        self.sources = Some(sources);
        self.ladders = Some(
            studio
                .objects
                .iter()
                .enumerate()
                .filter(|(_, object)| object.language == objects::Language::Ld)
                .map(|(index, object)| LadderDiagram {
                    owner_id: object.owner,
                    object_index: index,
                    name: object.name.clone(),
                    document: object.ladder.clone(),
                })
                .collect(),
        );
        Ok(())
    }
    fn source_html(&self, html: &mut String) {
        let Some(sources) = &self.sources else {
            return;
        };
        html.push_str("<h2 id=\"sources\">Source appendix</h2><p>Current editable source with line numbers. FBD/LD source entries contain declarations only. FBD and Ladder diagrams follow below; generated execution code is not included. Object indexes identify objects within this snapshot, not permanent IDs.</p><ul>");
        for (index, source) in sources.iter().enumerate() {
            html.push_str(&format!("<li><a href=\"#source-{index}\">"));
            html.push_str(&escape(&format!(
                "{} / {} · {} · {}",
                self.owner_label(source.owner_id),
                source.name,
                source.language.to_uppercase(),
                source.content_kind
            )));
            html.push_str("</a></li>");
        }
        html.push_str("</ul>");
        for (index, source) in sources.iter().enumerate() {
            html.push_str(&format!("<h3 id=\"source-{index}\">"));
            html.push_str(&escape(&format!(
                "{} / {}",
                self.owner_label(source.owner_id),
                source.name
            )));
            html.push_str("</h3><table><tbody>");
            row(html, "Content", &source.content_kind);
            row(html, "Editor language", &source.language.to_uppercase());
            row(
                html,
                "Snapshot object index",
                &source
                    .object_index
                    .map(|index| index.to_string())
                    .unwrap_or_else(|| "Built-in Main".into()),
            );
            row(html, "Source SHA-256", &source.sha256);
            html.push_str("</tbody></table><pre class=\"source\"><code>");
            for (line, text) in source.text.split('\n').enumerate() {
                html.push_str(&format!(
                    "<span class=\"line\"><span class=\"ln\">{}</span>",
                    line + 1
                ));
                html.push_str(&escape(text));
                html.push_str("</span>\n");
            }
            html.push_str("</code></pre>");
        }
    }
    fn ladder_html(&self, html: &mut String) {
        let Some(diagrams) = &self.ladders else {
            return;
        };
        if diagrams.is_empty() {
            return;
        }
        html.push_str("<h2 id=\"ladders\">Ladder diagrams</h2><p>Static project diagrams. No live power flow or runtime validation is shown. Disabled networks are included and labelled. Long labels are shortened in the drawing; full values are listed below it.</p>");
        for diagram in diagrams {
            html.push_str(&format!(
                "<h3 id=\"ladder-object-{}\">",
                diagram.object_index
            ));
            html.push_str(&escape(&format!(
                "{} / {}",
                self.owner_label(diagram.owner_id),
                diagram.name
            )));
            html.push_str("</h3>");
            html.push_str("<nav aria-label=\"Ladder networks\"><ul>");
            for (index, rung) in diagram.document.rungs.iter().enumerate() {
                html.push_str(&format!(
                    "<li><a href=\"#ladder-{}-network-{index}\">{}</a></li>",
                    diagram.object_index,
                    escape(&format!(
                        "Network {} · {} · {}",
                        index + 1,
                        rung.name,
                        if rung.enabled { "Enabled" } else { "Disabled" }
                    ))
                ));
            }
            html.push_str("</ul></nav>");
            for (index, rung) in diagram.document.rungs.iter().enumerate() {
                html.push_str(&format!(
                    "<section id=\"ladder-{}-network-{index}\"><div class=\"diagram-figure\"><h4>",
                    diagram.object_index
                ));
                html.push_str(&escape(&format!(
                    "Network {} · {} · {}",
                    index + 1,
                    rung.name,
                    if rung.enabled { "Enabled" } else { "Disabled" }
                )));
                html.push_str("</h4><p>");
                html.push_str(&escape(&rung.comment));
                html.push_str("</p>");
                html.push_str(&ladder_svg::render(rung));
                html.push_str("</div>");
                table_start(html, &["Element", "Configuration"]);
                for (branch, series) in rung.branches.iter().enumerate() {
                    if series.is_empty() {
                        cells(
                            html,
                            &[
                                format!("Branch {}", branch + 1),
                                "Empty branch (TRUE)".into(),
                            ],
                        );
                    }
                    for (contact, value) in series.iter().enumerate() {
                        cells(
                            html,
                            &[
                                format!("Branch {} / contact {}", branch + 1, contact + 1),
                                if value.is_box() { value.summary() } else {
                                    format!("{} · normally closed: {} · edge: {:?}", value.variable, value.normally_closed, value.edge)
                                },
                            ],
                        );
                        if !value.parallel.is_empty() {
                            cells(html, &[format!("Branch {} / contact {}", branch + 1, contact + 1), format!("in parallel with this contact and the {} after it", value.bridges)]);
                        }
                        for (place, inner) in value.nested() {
                            cells(
                                html,
                                &[
                                    format!("Branch {} / contact {} / {place}", branch + 1, contact + 1),
                                    format!("{} · normally closed: {} · edge: {:?}", inner.variable, inner.normally_closed, inner.edge),
                                ],
                            );
                        }
                    }
                }
                if let Some(value) = &rung.comparison {
                    cells(
                        html,
                        &[
                            "Comparison".into(),
                            format!("{} {:?} {}", value.left, value.operator, value.right),
                        ],
                    );
                }
                if let Some(value) = &rung.counter {
                    cells(html, &["Counter".into(), format!("{:?} · PV: {} · R/LD: {} · CV: {} · CD: {} · LD: {} · lower output: {}", value.kind, value.preset, value.control, value.value, value.down, value.load, value.lower_output)]);
                }
                if let Some(value) = &rung.timer {
                    cells(
                        html,
                        &[
                            "Timer".into(),
                            format!(
                                "{:?} · PT: {} ms · ET: {}",
                                value.kind, value.preset_ms, value.elapsed
                            ),
                        ],
                    );
                }
                for (position, block) in rung.boxes().enumerate() {
                    cells(html, &[format!("Function block {}", position + 1), block.summary()]);
                }
                cells(
                    html,
                    &["Coil".into(), rung.all_coils().map(|(output, coil)| format!("{output} · {coil:?}")).collect::<Vec<_>>().join("; ")],
                );
                html.push_str("</tbody></table></section>");
            }
        }
    }
    fn fbd_html(&self, html: &mut String) {
        let Some(diagrams) = &self.fbds else {
            return;
        };
        if diagrams.is_empty() {
            return;
        }
        html.push_str("<h2 id=\"fbds\">FBD diagrams</h2><p>Static project diagrams using stored block positions and pin connections. Dashed wires represent previous-scan feedback; a circle at the destination marks inversion. Routes are simplified for the report. No live values or execution validation are shown.</p>");
        for diagram in diagrams {
            html.push_str(&format!("<h3 id=\"fbd-object-{}\">", diagram.object_index));
            html.push_str(&escape(&format!(
                "{} / {}",
                self.owner_label(diagram.owner_id),
                diagram.name
            )));
            html.push_str("</h3>");
            html.push_str("<nav aria-label=\"FBD networks\"><ul>");
            for (index, network) in diagram.document.networks.iter().enumerate() {
                html.push_str(&format!(
                    "<li><a href=\"#fbd-{}-network-{}\">{}</a></li>",
                    diagram.object_index,
                    network.id,
                    escape(&format!(
                        "Network {} · {} · {}",
                        index + 1,
                        network.name,
                        if network.enabled {
                            "Enabled"
                        } else {
                            "Disabled"
                        }
                    ))
                ));
            }
            html.push_str("</ul></nav>");
            for (index, network) in diagram.document.networks.iter().enumerate() {
                html.push_str(&format!(
                    "<section id=\"fbd-{}-network-{}\"><div class=\"diagram-figure\"><h4>",
                    diagram.object_index, network.id
                ));
                html.push_str(&escape(&format!(
                    "Network {} (#{}) · {} · {}",
                    index + 1,
                    network.id,
                    network.name,
                    if network.enabled {
                        "Enabled"
                    } else {
                        "Disabled"
                    }
                )));
                html.push_str("</h4><p>");
                html.push_str(&escape(&network.comment));
                html.push_str("</p>");
                // The model has been validated before the snapshot was captured.
                html.push_str(&fbd_svg::render(network));
                html.push_str("</div>");
                table_start(
                    html,
                    &[
                        "Block ID / name",
                        "Kind / binding",
                        "Configuration / comment",
                    ],
                );
                for block in &network.graph.blocks {
                    cells(html, &[format!("{} / {}",block.id,block.name),format!("{} / {}",block.label(),block.binding),format!("Type: {} · configured value: {} · numeric: {} · legacy INT: {} · delay: {} ms · preset: {} · comment: {}",block.signal_type.name(),block.value,block.numeric_value,block.int_value,block.delay_ms,block.preset,block.comment)]);
                }
                html.push_str("</tbody></table>");
                table_start(html, &["Block / pin index", "Pin name", "Direction / type"]);
                for block in &network.graph.blocks {
                    for pin in 0..block.inputs() {
                        cells(
                            html,
                            &[
                                format!("{} / {}", block.id, pin),
                                block.input_name(pin),
                                format!(
                                    "Input / {}",
                                    block.input_type(pin).map(|kind| kind.name()).unwrap_or("?")
                                ),
                            ],
                        );
                    }
                    for pin in 0..block.outputs() {
                        cells(
                            html,
                            &[
                                format!("{} / {}", block.id, pin),
                                block.output_name_at(pin),
                                format!(
                                    "Output / {}",
                                    block
                                        .output_type_at(pin)
                                        .map(|kind| kind.name())
                                        .unwrap_or("?")
                                ),
                            ],
                        );
                    }
                }
                html.push_str("</tbody></table><p>Pin indexes are zero-based. Configured values above are stored constants/preview settings, not live runtime values.</p>");
                table_start(
                    html,
                    &[
                        "Source block / output pin",
                        "Target block / input pin",
                        "Previous-scan feedback",
                        "Inverted",
                    ],
                );
                for wire in &network.graph.wires {
                    cells(
                        html,
                        &[
                            format!("{} / {}", wire.from, wire.from_pin),
                            format!("{} / {}", wire.to, wire.pin),
                            wire.feedback.to_string(),
                            wire.inverted.to_string(),
                        ],
                    );
                }
                html.push_str("</tbody></table>");
                for block in &network.graph.blocks {
                    if block.kind == crate::fbd::BlockKind::Execute {
                        html.push_str("<h4>");
                        html.push_str(&escape(&format!(
                            "Execute block #{} · {}",
                            block.id, block.name
                        )));
                        html.push_str("</h4><pre class=\"source\">");
                        html.push_str(&escape(&block.execute_code));
                        html.push_str("</pre>");
                    }
                }
                html.push_str("</section>");
            }
        }
    }
    fn contents_html(&self, html: &mut String) {
        html.push_str("<nav aria-label=\"Report contents\"><h2>Contents</h2><ul>");
        for (anchor, title, included) in [
            ("snapshot", "Snapshot", true),
            (
                "project-details",
                "Project details",
                self.information.is_some(),
            ),
            (
                "documents",
                "Document references",
                self.information.is_some(),
            ),
            ("controllers", "Controllers and remote I/O", true),
            ("io-addresses", "I/O addresses", true),
            ("plc-setup", "Configuration on the PLC", true),
            ("local-task", "Local project task", true),
            ("objects", "Program objects", true),
            ("libraries", "Library exports", true),
            ("sources", "Source appendix", self.sources.is_some()),
            (
                "ladders",
                "Ladder diagrams",
                self.ladders
                    .as_ref()
                    .is_some_and(|diagrams| !diagrams.is_empty()),
            ),
            (
                "fbds",
                "FBD diagrams",
                self.fbds
                    .as_ref()
                    .is_some_and(|diagrams| !diagrams.is_empty()),
            ),
        ] {
            if included {
                html.push_str(&format!("<li><a href=\"#{anchor}\">{title}</a></li>"));
            }
        }
        html.push_str("</ul></nav>");
    }
    fn owner_label(&self, owner: Option<u64>) -> String {
        owner
            .and_then(|id| {
                self.controllers
                    .iter()
                    .find(|controller| controller.id == id)
            })
            .map(|controller| format!("{} (#{})", controller.name, controller.id))
            .unwrap_or_else(|| {
                owner
                    .map(|id| format!("Controller #{id}"))
                    .unwrap_or_else(|| "Local project".into())
            })
    }
    fn inventory_html(&self, html: &mut String) {
        html.push_str("<h2 id=\"controllers\">Controllers and remote I/O</h2><p>Configured topology only. No device discovery, connection checks or live channel verification were performed for this report.</p>");
        if self.controllers.is_empty() {
            html.push_str("<p>No controllers configured.</p>");
        }
        for controller in &self.controllers {
            html.push_str("<h3>");
            html.push_str(&escape(&self.owner_label(Some(controller.id))));
            html.push_str("</h3><table><tbody>");
            for (key, value) in [
                ("Package", &controller.package_id),
                ("Model ID", &controller.model_id),
                ("Model", &controller.model_name),
            ] {
                row(html, key, value);
            }
            html.push_str("</tbody></table>");
            task_html(html, &controller.task);
            for coupler in &controller.couplers {
                html.push_str("<h4>");
                html.push_str(&escape(&format!("{} (#{})", coupler.name, coupler.id)));
                html.push_str("</h4><table><tbody>");
                for (key, value) in [
                    ("Definition", &coupler.definition),
                    ("Version", &coupler.version),
                    ("Protocol", &coupler.protocol),
                    ("Bus", &coupler.bus),
                    ("Endpoint", &coupler.endpoint),
                ] {
                    row(html, key, value);
                }
                row(html, "Modbus unit ID", &coupler.unit_id.to_string());
                html.push_str("</tbody></table>");
                table_start(
                    html,
                    &["Slot", "Module", "Metadata version", "Configured channels"],
                );
                for module in &coupler.modules {
                    cells(
                        html,
                        &[
                            module.slot.to_string(),
                            module.model.clone(),
                            module.metadata_version.clone(),
                            module.channel_count.to_string(),
                        ],
                    );
                }
                html.push_str("</tbody></table>");
                html.push_str("<p>Channel addresses below are zero-based. Address confirmation is the stored project flag, not proof of physical channel identity. Variable references are stored bindings, not a fresh symbol/type validation.</p>");
                html.push_str("<p>");
                html.push_str(&escape(&self.mapping_verification));
                html.push_str("</p>");
                for module in &coupler.modules {
                    html.push_str("<h4>");
                    html.push_str(&escape(&format!(
                        "Slot {} · {} · Channel mapping",
                        module.slot, module.model
                    )));
                    html.push_str("</h4>");
                    if module.channels.is_empty() {
                        html.push_str("<p>No configured channels.</p>");
                        continue;
                    }
                    table_start(
                        html,
                        &[
                            "Channel / direction / type",
                            "Modbus address",
                            "Address state",
                            "Variable binding",
                        ],
                    );
                    for channel in &module.channels {
                        let address = format!(
                            "FC{:02} · address {}{}",
                            channel.function,
                            channel.address,
                            channel
                                .bit
                                .map(|bit| format!(" · bit {bit}"))
                                .unwrap_or_default()
                        );
                        let binding = channel.target.as_ref().map(|target| format!("{} · source: {} · scope: {} · instance: {} · type: {:?} · writable: {}", target.path, target.source, target.scope, target.instance, target.datatype, target.writable)).unwrap_or_else(|| "Unmapped".into());
                        cells(
                            html,
                            &[
                                format!(
                                    "{} · {} · {:?} · {:?}",
                                    channel.id, channel.name, channel.direction, channel.datatype
                                ),
                                address,
                                if channel.address_confirmed {
                                    "Confirmed in project".into()
                                } else {
                                    "Draft / unconfirmed".into()
                                },
                                binding,
                            ],
                        );
                    }
                    html.push_str("</tbody></table>");
                }
            }
        }
        html.push_str("<h2 id=\"local-task\">Local project task</h2><p>Task settings for the local project scope. Controller-specific task settings are listed above.</p>");
        task_html(html, &self.local_task);
        html.push_str("<h2 id=\"objects\">Program objects</h2><p>This list contains additional project objects. The built-in Main source belongs to its local/controller scope and is not counted as an additional object.</p>");
        if self.objects.is_empty() {
            html.push_str("<p>No additional project objects.</p>");
        } else {
            table_start(html, &["Scope", "Object", "Kind", "Language"]);
            for object in &self.objects {
                cells(
                    html,
                    &[
                        self.owner_label(object.owner_id),
                        object.name.clone(),
                        object.kind.clone(),
                        object.language.to_uppercase(),
                    ],
                );
            }
            html.push_str("</tbody></table>");
        }
        html.push_str("<h2 id=\"libraries\">Library exports</h2><p>Versions and fingerprints come from the project library locks, one row per imported object. These are not the contents of the installed library repository.</p>");
        if self.library_exports.is_empty() {
            html.push_str("<p>No locked library exports.</p>");
        } else {
            table_start(
                html,
                &[
                    "Scope / object",
                    "Library / version",
                    "Namespace / license",
                    "Package SHA-256 / source SHA-256",
                ],
            );
            for export in &self.library_exports {
                cells(
                    html,
                    &[
                        format!(
                            "{} / {}",
                            self.owner_label(export.owner_id),
                            export.object_name
                        ),
                        format!("{} / {}", export.library_id, export.version),
                        format!("{} / {}", export.namespace, export.license),
                        format!("{} / {}", export.package_sha256, export.source_sha256),
                    ],
                );
            }
            html.push_str("</tbody></table>");
        }
    }
    /// The I/O addresses as CSV, each row with the snapshot it comes from.
    fn io_csv(&self) -> String {
        io::csv(
            &self.io_addresses,
            &[
                ("report_schema", self.report_schema.to_string()),
                ("generated_utc", self.generated_utc.clone()),
                ("snapshot_sha256", self.snapshot_sha256.clone()),
                ("contains_unsaved_changes", self.contains_unsaved_changes.to_string()),
                ("git_commit", self.git.as_ref().map(|g| g.commit.clone()).unwrap_or_default()),
            ],
        )
    }
    fn mapping_csv(&self) -> String {
        let mut csv = String::from("\u{feff}");
        csv_row(
            &mut csv,
            &[
                "report_schema",
                "studio_version",
                "generated_unix_seconds",
                "generated_utc",
                "snapshot_sha256",
                "contains_unsaved_changes",
                "project_id",
                "project_name",
                "project_revision",
                "controller_id",
                "controller_name",
                "coupler_id",
                "coupler_name",
                "coupler_definition",
                "coupler_version",
                "protocol",
                "bus",
                "endpoint",
                "unit_id",
                "slot",
                "module",
                "module_metadata_version",
                "channel_id",
                "channel_name",
                "direction",
                "datatype",
                "function_code",
                "zero_based_address",
                "bit",
                "address_state",
                "binding_state",
                "variable_path",
                "variable_source",
                "variable_scope",
                "variable_instance",
                "variable_datatype",
                "variable_writable",
                "verification_scope",
            ]
            .map(str::to_owned),
        );
        for controller in &self.controllers {
            for coupler in &controller.couplers {
                for module in &coupler.modules {
                    for channel in &module.channels {
                        let target = channel.target.as_ref();
                        csv_row(
                            &mut csv,
                            &[
                                self.report_schema.to_string(),
                                self.studio_version.clone(),
                                self.generated_unix_seconds.to_string(),
                                self.generated_utc.clone(),
                                self.snapshot_sha256.clone(),
                                self.contains_unsaved_changes.to_string(),
                                self.information
                                    .as_ref()
                                    .map(|info| info.id.clone())
                                    .unwrap_or_default(),
                                self.project_name.clone(),
                                self.information
                                    .as_ref()
                                    .map(|info| info.revision.clone())
                                    .unwrap_or_default(),
                                controller.id.to_string(),
                                controller.name.clone(),
                                coupler.id.to_string(),
                                coupler.name.clone(),
                                coupler.definition.clone(),
                                coupler.version.clone(),
                                coupler.protocol.clone(),
                                coupler.bus.clone(),
                                coupler.endpoint.clone(),
                                coupler.unit_id.to_string(),
                                module.slot.to_string(),
                                module.model.clone(),
                                module.metadata_version.clone(),
                                channel.id.to_string(),
                                channel.name.clone(),
                                format!("{:?}", channel.direction),
                                format!("{:?}", channel.datatype).to_uppercase(),
                                channel.function.to_string(),
                                channel.address.to_string(),
                                channel.bit.map(|bit| bit.to_string()).unwrap_or_default(),
                                if channel.address_confirmed {
                                    "Confirmed in project".into()
                                } else {
                                    "Draft / unconfirmed".into()
                                },
                                if target.is_some() {
                                    "Stored binding".into()
                                } else {
                                    "Unmapped".into()
                                },
                                target.map(|target| target.path.clone()).unwrap_or_default(),
                                target
                                    .map(|target| target.source.clone())
                                    .unwrap_or_default(),
                                target
                                    .map(|target| target.scope.clone())
                                    .unwrap_or_default(),
                                target
                                    .map(|target| target.instance.clone())
                                    .unwrap_or_default(),
                                target
                                    .map(|target| format!("{:?}", target.datatype).to_uppercase())
                                    .unwrap_or_default(),
                                target
                                    .map(|target| target.writable.to_string())
                                    .unwrap_or_default(),
                                self.mapping_verification.clone(),
                            ],
                        );
                    }
                }
            }
        }
        csv
    }
    fn html(&self) -> String {
        let mut html = String::from("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Procerion project information</title><style>body{font:16px system-ui,sans-serif;color:#172330;max-width:980px;margin:40px auto;padding:0 24px}h1,h2{color:#153b55}table{border-collapse:collapse;width:100%;margin:16px 0}th,td{border:1px solid #bac5ce;padding:10px;text-align:left;vertical-align:top;overflow-wrap:anywhere}th{background:#edf2f6}p{white-space:pre-wrap;overflow-wrap:anywhere}code{overflow-wrap:anywhere}.notice{border-left:4px solid #d88b00;padding:12px;background:#fff5df}pre.source{background:#f4f6f8;border:1px solid #bac5ce;padding:10px;white-space:pre-wrap;overflow-wrap:anywhere;font:12px ui-monospace,monospace}.line{display:block;min-height:1.3em}.ln{display:inline-block;width:4em;color:#607080;user-select:none}pre.source code{white-space:normal}.line{white-space:pre-wrap}@page{size:A4;margin:16mm;@bottom-right{content:counter(page) \" / \" counter(pages);font:9pt sans-serif}}@media print{.diagram-figure,pre.source{break-inside:avoid}svg{max-height:190mm}th{overflow-wrap:normal}body{margin:0;max-width:none}thead{display:table-header-group}tr{break-inside:avoid}h2{break-after:avoid}p{orphans:3;widows:3}}</style></head><body><h1>");
        html.push_str(&escape(&self.project_name));
        html.push_str("</h1><p class=\"notice\">Project information report from the current in-memory project. ");
        html.push_str(if self.contains_unsaved_changes {
            "Includes unsaved changes."
        } else {
            "Matches the current saved project state."
        });
        html.push_str(" This report describes configured project data. Live runtime verification is not included. Channel mappings describe project configuration only.</p>");
        self.contents_html(&mut html);
        html.push_str("<h2 id=\"snapshot\">Snapshot</h2><table><tbody>");
        for (key, value) in [
            (
                "Source appendix",
                if self.sources.is_some() {
                    "Included (ST source and graphical declarations)".into()
                } else {
                    "Not included".into()
                },
            ),
            ("Studio version", self.studio_version.clone()),
            ("Generated (UTC)", self.generated_utc.clone()),
            ("Project snapshot SHA-256", self.snapshot_sha256.clone()),
            ("Controllers", self.controller_count.to_string()),
            ("Project objects", self.object_count.to_string()),
            (
                "Git commit",
                match &self.git {
                    Some(head) => format!(
                        "{}{}{}",
                        head.commit,
                        if head.branch.is_empty() { String::new() } else { format!(" on {}", head.branch) },
                        if head.file_changed { " (the project file differs from this commit)" } else { "" }
                    ),
                    None => "Not in a Git working tree".into(),
                },
            ),
        ] {
            row(&mut html, key, &value);
        }
        html.push_str("</tbody></table>");
        if let Some(info) = &self.information {
            html.push_str("<h2 id=\"project-details\">Project details</h2><table><tbody>");
            for (key, value) in [
                ("Project ID", &info.id),
                ("Customer", &info.customer),
                ("Site / installation", &info.site),
                ("Responsible", &info.responsible),
                ("Contact", &info.contact),
                ("Revision", &info.revision),
                ("Status", &info.status),
            ] {
                row(&mut html, key, value);
            }
            html.push_str("</tbody></table><h2>Description</h2><p>");
            html.push_str(&escape(&info.description));
            html.push_str("</p><h2>Notes</h2><p>");
            html.push_str(&escape(&info.notes));
            html.push_str("</p><h2 id=\"documents\">Document references</h2><p>References only; files are not embedded or checked. Relative paths are relative to the project folder.</p>");
            if info.documents.is_empty() {
                html.push_str("<p>No document references.</p>");
            } else {
                html.push_str(
                    "<table><thead><tr><th>Title</th><th>File path</th></tr></thead><tbody>",
                );
                for document in &info.documents {
                    html.push_str("<tr><td>");
                    html.push_str(&escape(&document.title));
                    html.push_str("</td><td>");
                    html.push_str(&escape(&document.path));
                    html.push_str("</td></tr>");
                }
                html.push_str("</tbody></table>");
            }
        } else {
            html.push_str("<p>No project information has been added.</p>");
        }
        self.inventory_html(&mut html);
        io::html(&self.io_addresses, &mut html);
        io::plc_html(&self.plc_setup, &mut html);
        self.source_html(&mut html);
        self.ladder_html(&mut html);
        self.fbd_html(&mut html);
        html.push_str("</body></html>");
        html
    }
}
pub(super) fn utc_date(seconds: u64) -> String {
    // Unix UTC through year 9999; cap the loop even for malformed/test input.
    if seconds > 253_402_300_799 {
        return format!("Unix {seconds} (outside calendar range)");
    }
    let mut days = seconds / 86400;
    let mut year = 1970u64;
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    loop {
        let length = if leap(year) { 366 } else { 365 };
        if days < length {
            break;
        }
        days -= length;
        year += 1;
    }
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while days >= months[month] {
        days -= months[month];
        month += 1;
    }
    let time = seconds % 86400;
    format!(
        "{year:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        month + 1,
        days + 1,
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}
// Spreadsheet-friendly CSV: UTF-8 BOM, semicolon delimiter, CRLF, quoted fields.
// Guard spreadsheet formula prefixes; JSON remains the lossless interchange format.
fn csv_row(csv: &mut String, values: &[String]) {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            csv.push(';');
        }
        csv.push('"');
        if value.trim_start().starts_with(['=', '+', '-', '@']) {
            csv.push('\'');
        }
        csv.push_str(&value.replace('"', "\"\""));
        csv.push('"');
    }
    csv.push_str("\r\n");
}
fn table_start(html: &mut String, headers: &[&str]) {
    html.push_str("<table><thead><tr>");
    for header in headers {
        html.push_str("<th>");
        html.push_str(&escape(header));
        html.push_str("</th>");
    }
    html.push_str("</tr></thead><tbody>");
}
fn cells(html: &mut String, values: &[String]) {
    html.push_str("<tr>");
    for value in values {
        html.push_str("<td>");
        html.push_str(&escape(value));
        html.push_str("</td>");
    }
    html.push_str("</tr>");
}
fn task_html(html: &mut String, settings: &crate::task::Settings) {
    for task in settings.tasks() {
        task_one_html(html, &task);
    }
}
fn task_one_html(html: &mut String, task: &crate::task::Task) {
    html.push_str("<h4>Configured task</h4><table><tbody>");
    row(html, "Name", &task.name);
    row(html, "Interval (ms)", &task.interval_ms.to_string());
    row(html, "Priority", &task.priority.to_string());
    html.push_str("</tbody></table>");
    let calls = task.calls.clone();
    if calls.is_empty() {
        html.push_str("<p>No explicit program calls configured.</p>");
    } else {
        table_start(html, &["Call order", "Program reference", "Instance"]);
        for (index, call) in calls.iter().enumerate() {
            cells(
                html,
                &[
                    (index + 1).to_string(),
                    call.program.clone(),
                    call.instance.clone(),
                ],
            );
        }
        html.push_str("</tbody></table>");
    }
}
fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn row(html: &mut String, label: &str, value: &str) {
    html.push_str("<tr><th scope=\"row\">");
    html.push_str(&escape(label));
    html.push_str("</th><td>");
    html.push_str(&escape(value));
    html.push_str("</td></tr>");
}
impl Studio {
    pub(super) fn project_report_menu(&mut self, ui: &mut egui::Ui) {
        procerion_ui::menu::button(ui, crate::i18n::tr("Export report…"), |ui| self.project_report_items(ui));
    }
    /// The report formats, also in the ribbon's Reports menu.
    pub(super) fn project_report_items(&mut self, ui: &mut egui::Ui) {
        ui.weak(crate::i18n::tr("Project information from the current in-memory project."));
        ui.weak(crate::i18n::tr("CSV: one row per configured channel, semicolon-separated UTF-8. JSON preserves exact field text."));
        for (label, extension, include_source) in [("HTML report…", "html", false), ("JSON snapshot…", "json", false), ("Markdown inventory…", "md", false), ("I/O addresses CSV…", "csv", false), ("I/O mapping CSV…", "csv", false), ("PDF report…", "pdf", false), ("PDF with source and diagrams…", "pdf", true), ("HTML with source and diagrams…", "html", true), ("JSON with source and diagrams…", "json", true)] {
            if ui.add_enabled(extension != "pdf" || !self.report_pdf.busy(), egui::Button::new(crate::i18n::tr(label))).clicked() {
                procerion_ui::menu::close(ui);
                let format = match (extension, include_source) {
                    ("html" | "pdf", false) => "html",
                    ("html" | "pdf", true) => "html-source",
                    ("json", false) => "json",
                    ("json", true) => "json-source",
                    ("csv", _) if label == "I/O addresses CSV…" => "io-csv",
                    ("csv", _) => "mapping-csv",
                    _ => "md",
                };
                match text(self, format).and_then(|text| {
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Project information report", &[extension])
                        .set_file_name(if label == "I/O addresses CSV…" { "io-addresses.csv".into() } else if extension == "csv" { "io-mapping.csv".into() } else { format!("project-information.{extension}") })
                        .save_file()
                    else {
                        return Ok(None);
                    };
                    if path.extension().and_then(|value| value.to_str()) != Some(extension) {
                        return Err(format!("Choose a .{extension} file"));
                    }
                    if self
                        .project_path
                        .as_ref()
                        .is_some_and(|project| project == &path)
                    {
                        return Err("Choose a different path from the project file".into());
                    }
                    if extension == "pdf" {
                        self.report_pdf.start(text, path, self.project_name())?;
                        return Ok(None);
                    }
                    std::fs::write(&path, text).map_err(|e| e.to_string())?;
                    Ok(Some(path))
                }) {
                    Ok(Some(path)) => {
                        self.project_message = format!("Report exported: {}", path.display())
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.project_message = format!("Report export failed: {error}")
                    }
                }
            }
        }
    }
}
/// A report's text, by the names the command line uses.
pub(super) fn text(studio: &Studio, format: &str) -> Result<String, String> {
    let mut snapshot = Snapshot::capture(studio)?;
    if format.ends_with("-source") {
        snapshot.include_sources(studio)?;
    }
    Ok(match format {
        "html" | "html-source" => snapshot.html(),
        "json" | "json-source" => serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?,
        "md" => snapshot.markdown()?,
        "io-csv" => snapshot.io_csv(),
        "mapping-csv" => snapshot.mapping_csv(),
        _ => return Err(format!("There is no export format {format}.")),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The PDF report of a real project, through the same exporter as the menu: run with
    /// `PROCERION_PROJECT` and `PROCERION_PDF_TEST_OUTPUT` (a .pdf path).
    #[test]
    #[ignore = "needs Edge or Chrome, PROCERION_PROJECT and PROCERION_PDF_TEST_OUTPUT"]
    fn a_projects_pdf_report_is_written() {
        let project = std::env::var_os("PROCERION_PROJECT").expect("PROCERION_PROJECT");
        let output = std::path::PathBuf::from(std::env::var_os("PROCERION_PDF_TEST_OUTPUT").expect("output"));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for sources in [false, true] {
            let mut studio = Studio::new();
            studio.runtimes = plc_catalog::RuntimeCatalog::discover(&root.join("packages"));
            assert!(studio.load_project(std::path::Path::new(&project)), "{}", studio.project_message);
            let mut snapshot = Snapshot::capture(&studio).unwrap();
            if sources {
                snapshot.include_sources(&studio).unwrap();
            }
            let html = snapshot.html();
            std::fs::write(output.with_extension(format!("{sources}.html")), &html).unwrap();
            let _ = std::fs::remove_file(&output);
            let mut exporter = report_pdf::Exporter::default();
            exporter.start(html, output.clone(), "test".into()).unwrap();
            let context = egui::Context::default();
            let mut message = String::new();
            while exporter.busy() || message.is_empty() {
                let _ = procerion_ui::preview::run(&context, Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| exporter.show_status(ui));
                });
                if !exporter.busy() {
                    message = exporter.message_for_test().to_owned();
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(message.starts_with("PDF exported"), "sources {sources}: {message}");
        }
    }
    #[test]
    fn readable_utc_dates_cover_leap_years_centuries_and_post_2038() {
        for (seconds, expected) in [
            (0, "1970-01-01 00:00:00 UTC"),
            (951_782_400, "2000-02-29 00:00:00 UTC"),
            (2_147_483_648, "2038-01-19 03:14:08 UTC"),
            (4_107_542_400, "2100-03-01 00:00:00 UTC"),
            (253_402_300_799, "9999-12-31 23:59:59 UTC"),
        ] {
            assert_eq!(utc_date(seconds), expected);
        }
        assert!(utc_date(u64::MAX).contains("outside calendar range"));
    }
    #[test]
    fn contents_links_only_target_present_unique_sections_and_networks() {
        fn check(html: &str) {
            let ids = regex::Regex::new(r#" id="([^"]+)""#).unwrap();
            let links = regex::Regex::new(r##"href="#([^"]+)""##).unwrap();
            let anchors: std::collections::BTreeSet<_> = ids
                .captures_iter(html)
                .map(|capture| capture[1].to_owned())
                .collect();
            assert_eq!(anchors.len(), ids.captures_iter(html).count());
            for link in links.captures_iter(html) {
                assert!(anchors.contains(&link[1]), "Missing anchor {}", &link[1]);
            }
        }
        let mut studio = Studio::new();
        let mut snapshot = Snapshot::capture(&studio).unwrap();
        let basic = snapshot.html();
        check(&basic);
        assert!(!basic.contains("href=\"#sources\""));
        assert!(!basic.contains("href=\"#project-details\""));
        studio.project_info = Some(
            toml::from_str("id='prj-46700000000000000000000000000001'\nname='Navigation test'\n")
                .unwrap(),
        );
        studio.objects.push(objects::Object::new(
            None,
            "FbdNav".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        studio.objects[0].fbd.document.networks[0].name = "<img src=x>".into();
        studio.objects.push(objects::Object::new(
            None,
            "LdNav".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        ));
        snapshot = Snapshot::capture(&studio).unwrap();
        snapshot.include_sources(&studio).unwrap();
        let html = snapshot.html();
        check(&html);
        assert!(html.contains("href=\"#sources\""));
        assert!(html.contains("href=\"#fbds\""));
        assert!(html.contains("href=\"#ladders\""));
        assert!(!html.contains("<img src=x>"));
        assert!(html.contains("&lt;img src=x&gt;"));
        assert!(html.contains(&snapshot.generated_utc));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(
            json["generated_utc"],
            utc_date(snapshot.generated_unix_seconds)
        );
    }
    #[test]
    fn fbd_report_keeps_network_ids_multi_output_ports_execute_code_and_disabled_state() {
        let mut studio = Studio::new();
        let mut object = objects::Object::new(
            None,
            "FbdDemo".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        object.fbd.document = crate::networks::Document::demo();
        let network = &mut object.fbd.document.networks[0];
        network.comment = "Full comment <&>".into();
        network.graph.blocks[1].kind = crate::fbd::BlockKind::UserFb;
        network.graph.blocks[1].user_fb = Some(crate::user_fb::Definition {
            object_name: "PumpControl".into(),
            type_name: "FB_PumpControl".into(),
            inputs: vec![crate::user_fb::Port {
                name: "Enable".into(),
                kind: crate::fbd_types::SignalType::Bool,
            }],
            output: crate::user_fb::Port {
                name: "Running".into(),
                kind: crate::fbd_types::SignalType::Bool,
            },
            additional_outputs: vec![crate::user_fb::Port {
                name: "Alarm".into(),
                kind: crate::fbd_types::SignalType::Bool,
            }],
            bound: vec![],
        });
        network.graph.wires[1].from_pin = 1;
        network.graph.wires[0].inverted = true;
        network.graph.wires[0].feedback = true;
        let mut execute = network.graph.blocks[0].clone();
        execute.id = 4;
        execute.kind = crate::fbd::BlockKind::Execute;
        execute.name = "ExecuteLogic".into();
        execute.x = 280.;
        execute.y = 270.;
        execute.execute_code = "Lamp := Enable; (* <script> *)".into();
        network.graph.blocks.push(execute);
        object.fbd.document.networks[1].enabled = false;
        let expected = object.fbd.document.clone();
        studio.objects.push(object);
        let before = studio.project_text().unwrap();
        let mut snapshot = Snapshot::capture(&studio).unwrap();
        assert!(serde_json::to_value(&snapshot)
            .unwrap()
            .get("fbds")
            .is_none());
        snapshot.include_sources(&studio).unwrap();
        assert_eq!(snapshot.fbds.as_ref().unwrap()[0].document, expected);
        let html = snapshot.html();
        assert_eq!(html.matches("<svg ").count(), 2);
        assert!(html.contains("data-from-pin=\"1\""));
        assert!(html.contains("Alarm"));
        assert!(html.contains("Full comment &lt;&amp;&gt;"));
        assert!(html.contains("Enable; (* &lt;script&gt; *)"));
        assert!(!html.contains("(* <script> *)"));
        assert!(html.contains("Disabled"));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(
            json["fbds"][0]["document"]["networks"][0]["graph"]["wires"][1]["from_pin"],
            1
        );
        assert_eq!(json["fbds"][0]["document"]["networks"][1]["enabled"], false);
        assert_eq!(before, studio.project_text().unwrap());
        if let Some(path) = std::env::var_os("PROCERION_FBD_REPORT_PREVIEW") {
            std::fs::write(path, html).unwrap();
        }
    }
    #[test]
    fn invalid_fbd_is_rejected_before_drawing_instead_of_omitting_connections() {
        let mut studio = Studio::new();
        let mut object = objects::Object::new(
            None,
            "Broken".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        object.fbd.document = crate::networks::Document::demo();
        object.fbd.document.networks[0].graph.wires[0].from = 999;
        studio.objects.push(object);
        let mut snapshot = Snapshot::capture(&studio).unwrap();
        assert!(snapshot.include_sources(&studio).is_err());
        assert!(snapshot.fbds.is_none());
        assert!(snapshot.sources.is_none());
    }
    #[test]
    fn ladder_report_keeps_disabled_networks_comments_and_snapshot_identity() {
        let mut studio = Studio::new();
        let mut object = objects::Object::new(
            None,
            "LadderDemo".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        object.ladder.rungs[0].name = "Start pulses".into();
        object.ladder.schema_version = 8;
        object.ladder.rungs[0].comparison = Some(crate::ladder::Comparison {
            operator: crate::ladder::CompareOp::Ge,
            left: "Count".into(),
            right: "3".into(),
        });
        object.ladder.rungs[0].counter = Some(crate::ladder::Counter {
            kind: crate::ladder::CounterKind::Ctud,
            preset: 3,
            control: "Reset".into(),
            value: "Count".into(),
            down: "Down".into(),
            load: "Load".into(),
            lower_output: false,
        });
        object.ladder.rungs[0].timer = Some(crate::ladder::Timer {
            kind: crate::ladder::TimerKind::Ton,
            preset_ms: 1000,
            elapsed: "Elapsed".into(),
        });

        object.ladder.rungs[0].comment = "First network <comment>".into();
        let parallel = object.ladder.rungs[0].branches[0].clone();
        object.ladder.rungs[0].branches.push(parallel);
        let mut disabled = crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Disabled example".into(),
            enabled: false,
            ..Default::default()
        };
        disabled.coil = crate::ladder::Coil::Set;
        object.ladder.rungs.push(disabled);
        let expected = object.ladder.clone();
        studio.objects.push(object);
        let before = studio.project_text().unwrap();
        let mut snapshot = Snapshot::capture(&studio).unwrap();
        assert!(serde_json::to_value(&snapshot)
            .unwrap()
            .get("ladders")
            .is_none());
        snapshot.include_sources(&studio).unwrap();
        assert_eq!(snapshot.ladders.as_ref().unwrap()[0].document, expected);
        let html = snapshot.html();
        assert!(html.contains("Network 2 · Disabled example · Disabled"));
        assert!(html.contains("First network &lt;comment&gt;"));
        assert_eq!(html.matches("<svg ").count(), 2);
        assert!(html.contains("ladder-0-network-1"));
        assert!(html.contains("Static project diagrams"));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["ladders"][0]["object_index"], 0);
        assert_eq!(json["ladders"][0]["document"]["rungs"][1]["enabled"], false);
        assert_eq!(before, studio.project_text().unwrap());
        if let Some(path) = std::env::var_os("PROCERION_REPORT_PREVIEW") {
            std::fs::write(path, html).unwrap();
        }
    }
    #[test]
    fn source_appendix_is_optional_escaped_and_preserves_exact_json_text() {
        let mut studio = Studio::new();
        studio.source = "abc".into();
        let mut object = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        object.source =
            "VAR_GLOBAL\r\n  Label : STRING := '</script> & æøå';\r\nEND_VAR\r\n".into();
        let expected = object.source.clone();
        studio.objects.push(object);
        let mut graphical = objects::Object::new(
            None,
            "Logic".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        graphical.declarations = "VAR\n Enable : BOOL;\nEND_VAR\n".into();
        graphical.source = "Stale graphical source must not be exported".into();
        studio.objects.push(graphical);
        let before = studio.project_text().unwrap();
        let mut snapshot = Snapshot::capture(&studio).unwrap();
        assert!(serde_json::to_value(&snapshot)
            .unwrap()
            .get("sources")
            .is_none());
        assert!(!snapshot.html().contains("id=\"sources\""));
        snapshot.include_sources(&studio).unwrap();
        let sources = snapshot.sources.as_ref().unwrap();
        assert_eq!(sources.len(), 3);
        assert_eq!(
            sources[0].sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sources[1].object_index, Some(0));
        assert_eq!(sources[1].text, expected);
        assert_eq!(sources[2].content_kind, "Declarations only");
        assert_eq!(sources[2].text, studio.objects[1].declarations);
        let html = snapshot.html();
        assert!(html.contains("&lt;/script&gt; &amp; æøå"));
        assert!(html.contains("href=\"#source-1\""));
        assert!(html.contains("class=\"ln\">2</span>"));
        assert!(!html.contains("Stale graphical source"));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["sources"][1]["text"], expected);
        assert_eq!(before, studio.project_text().unwrap());
    }
    #[test]
    fn csv_quotes_delimiters_quotes_newlines_and_formula_prefixes() {
        let mut csv = String::new();
        csv_row(
            &mut csv,
            &[
                "æøå; value".into(),
                "a\"b".into(),
                "first\nsecond".into(),
                "=SUM(A1)".into(),
                "  @command".into(),
                "42".into(),
            ],
        );
        assert_eq!(
            csv,
            "\"æøå; value\";\"a\"\"b\";\"first\nsecond\";\"'=SUM(A1)\";\"'  @command\";\"42\"\r\n"
        );
        for prefix in ["+", "-", "=", "@", "\t=", "\r\n+"] {
            let mut value = String::new();
            csv_row(&mut value, &[format!("{prefix}formula")]);
            assert!(value.starts_with("\"'"));
        }
    }
    #[test]
    fn empty_mapping_csv_has_a_utf8_bom_and_only_a_header() {
        let snapshot = Snapshot::capture(&Studio::new()).unwrap();
        let csv = snapshot.mapping_csv();
        assert!(csv.starts_with('\u{feff}'));
        assert_eq!(csv.split_terminator("\r\n").count(), 1);
        assert!(csv.contains("\"zero_based_address\""));
        assert!(csv.contains("\"verification_scope\""));
    }
    #[test]
    fn inventory_preserves_scope_task_order_topology_and_library_locks() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
        let template = crate::project_templates::Template::load(
            &root.join("crates/studio/tests/fixtures/modbus-source/template.toml"),
        )
        .unwrap();
        let prepared = template
            .prepare(
                &crate::project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.apply_project_template(prepared);
        let id = studio.instances[0].id;
        studio.instances[0].runtime.task.set_calls(vec![
            crate::task::Call {
                program: "@main".into(),
                instance: "First".into(),
            },
            crate::task::Call {
                program: "Pump".into(),
                instance: "Second".into(),
            },
        ]);
        studio.objects.push(objects::Object::new(
            Some(id),
            "Pump".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        studio.objects.push(objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        ));
        let package = crate::library_repository::read(
            &root.join("libraries/signal-processing/0.2.0/library.toml"),
        )
        .unwrap();
        studio.add_library(&package).unwrap();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        let mut mapped = crate::io_mapping::Channel::new(1);
        mapped.address = 0;
        mapped.address_confirmed = true;
        mapped.target = Some(crate::io_mapping::Target {
            source: "GVL <source>".into(),
            scope: "GVL".into(),
            instance: String::new(),
            path: "Enable".into(),
            datatype: crate::io_mapping::DataType::Bool,
            writable: true,
        });
        let mut draft = crate::io_mapping::Channel::new(2);
        draft.function = 3;
        draft.address = 17;
        draft.bit = Some(5);

        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 1,
            model: "750-400".into(),
            version: "2.0".into(),
            source_hash: "a".repeat(64),
            channels: vec![mapped, draft],
        });
        studio.instances[0].remote_io.push(coupler);
        let before = studio.project_text().unwrap();
        let snapshot = Snapshot::capture(&studio).unwrap();
        assert_eq!(snapshot.controllers.len(), 1);
        assert_eq!(snapshot.controllers[0].task.entries()[1].instance, "Second");
        assert_eq!(
            snapshot.controllers[0].couplers[0].modules[0].channel_count,
            2
        );
        assert!(snapshot
            .objects
            .iter()
            .any(|object| object.owner_id.is_none() && object.name == "Globals"));
        assert!(snapshot
            .objects
            .iter()
            .any(|object| object.owner_id == Some(id) && object.language == "fbd"));
        assert_eq!(snapshot.library_exports.len(), 2);
        assert!(snapshot
            .library_exports
            .iter()
            .all(|export| export.version == "0.2.0" && export.package_sha256 == package.sha256));
        let html = snapshot.html();
        assert!(html.contains("750-400"));
        assert!(html.contains("Second"));
        assert!(html.contains("0.2.0"));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["report_schema"], 8);
        assert_eq!(
            json["controllers"][0]["task"]["calls"][1]["instance"],
            "Second"
        );
        let channels = &json["controllers"][0]["couplers"][0]["modules"][0]["channels"];
        assert_eq!(channels[0]["address"], 0);
        assert_eq!(channels[0]["address_confirmed"], true);
        assert_eq!(channels[0]["target"]["path"], "Enable");
        assert_eq!(channels[0]["target"]["scope"], "GVL");
        assert_eq!(channels[1]["address_confirmed"], false);
        assert_eq!(channels[1]["bit"], 5);
        assert!(channels[1].get("target").is_none());
        assert!(html.contains("Confirmed in project"));
        assert!(html.contains("Draft / unconfirmed"));
        assert!(html.contains("Unmapped"));
        assert!(html.contains("FC03 · address 17 · bit 5"));
        assert!(html.contains("192.168.10.225:502"));
        assert!(html.contains("GVL &lt;source&gt;"));
        assert!(!html.contains("GVL <source>"));
        let csv = snapshot.mapping_csv();
        assert_eq!(csv.split_terminator("\r\n").count(), 3);
        assert_eq!(csv.matches(&snapshot.snapshot_sha256).count(), 2);
        assert!(csv.contains("\"Confirmed in project\""));
        assert!(csv.contains("\"Draft / unconfirmed\""));
        assert!(csv.contains("\"Unmapped\""));
        assert!(csv.contains("\"Enable\""));
        assert!(csv.contains("\"192.168.10.225:502\""));
        let mut with_sources = Snapshot::capture(&studio).unwrap();
        with_sources.include_sources(&studio).unwrap();
        let sources = with_sources.sources.unwrap();
        assert_eq!(
            sources
                .iter()
                .find(|source| source.owner_id == Some(id) && source.object_index.is_none())
                .unwrap()
                .text,
            studio.main_source(Some(id))
        );
        assert_eq!(
            sources
                .iter()
                .find(|source| source.owner_id.is_none() && source.object_index.is_none())
                .unwrap()
                .text,
            studio.main_source(None)
        );
        assert_eq!(before, studio.project_text().unwrap());
    }
    #[test]
    fn inventory_escapes_all_cell_text_and_has_explicit_empty_sections() {
        let mut snapshot = Snapshot::capture(&Studio::new()).unwrap();
        let empty = snapshot.html();
        assert!(empty.contains("No controllers configured"));
        assert!(empty.contains("No locked library exports"));
        snapshot.objects.push(ProgramObject {
            owner_id: None,
            name: "<img src=x>".into(),
            kind: "A&B".into(),
            language: "st".into(),
        });
        let html = snapshot.html();
        assert!(!html.contains("<img"));
        assert!(html.contains("&lt;img src=x&gt;"));
        assert!(html.contains("A&amp;B"));
    }
    #[test]
    fn html_escapes_metadata_and_does_not_embed_documents() {
        let mut studio = Studio::new();
        studio.project_info = Some(toml::from_str("id = 'prj-45900000000000000000000000000001'\nname = '<script>alert(1)</script>'\ndescription = 'æøå & test'\n[[documents]]\ntitle = '<img src=x>'\npath = 'docs/spec.pdf'\n").unwrap());
        let snapshot = Snapshot::capture(&studio).unwrap();
        let html = snapshot.html();
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("æøå &amp; test"));
        assert!(html.contains("docs/spec.pdf"));
        assert!(!html.contains("<img"));
        assert!(snapshot.contains_unsaved_changes);
        let json: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(json["information"]["documents"][0]["path"], "docs/spec.pdf");
    }
    #[test]
    fn snapshot_records_state_and_changes_without_exporting_source_or_connections() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM SecretSource END_PROGRAM".into();
        studio.saved_project = studio.project_text().unwrap();
        assert!(Snapshot::capture(&studio).unwrap().contains_unsaved_changes);
        studio.project_path = Some(std::path::PathBuf::from("saved.procerion"));
        let original = Snapshot::capture(&studio).unwrap();
        assert!(!original.contains_unsaved_changes);
        let json = serde_json::to_string(&original).unwrap();
        assert!(!json.contains("SecretSource"));
        assert!(!json.contains("connection"));
        studio.source.push_str(" (* changed *)");
        let changed = Snapshot::capture(&studio).unwrap();
        assert!(changed.contains_unsaved_changes);
        assert_ne!(original.snapshot_sha256, changed.snapshot_sha256);
        assert!(original.html().contains("No project information"));
    }
}
