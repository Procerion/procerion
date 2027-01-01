//! Route global build/export commands to the active entry program.
use super::*;
impl Studio {
    /// Whether the last build's errors are of the program as it stands.
    pub(super) fn build_errors_current(&self) -> bool {
        let runtime = self.current_runtime();
        !runtime.build_findings().is_empty()
            && self.configured_build_source().is_ok_and(|source| source == runtime.build_input())
    }
    pub(super) fn update_semantic_marks(&mut self) {
        self.editor.semantic_marks = None;
        if self.active != Tab::Main {
            self.editor.semantic_hover = None;
        }
        for (index, object) in self.objects.iter_mut().enumerate() {
            object.editor.semantic_marks = None;
            if self.active != Tab::Object(index) {
                object.editor.semantic_hover = None;
            }
        }
        let task_current = self.current_runtime().task.has_calls()
            && self.task_semantic_owner == self.active_device
            && self
                .configured_build_source()
                .is_ok_and(|source| source == self.task_semantic.result_source);
        let semantic_current = self.semantic.result_source == self.analysis_source();
        let task_report = if task_current {
            self.task_semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
        } else {
            None
        };
        let device_report = if self.device_analysis_current() {
            self.device_semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
        } else {
            None
        };
        let using_device = device_report.is_some();
        let using_task = !using_device && task_report.is_some();
        let report = device_report.or(task_report).or(if semantic_current {
            self.semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
        } else {
            None
        });
        // Nothing has checked the program as it stands, but a build of it failed.
        let build_report = (report.is_none() && self.build_errors_current()).then(|| {
            let diagnostics = self.current_runtime().build_findings().to_vec();
            semantic::Report { total: diagnostics.len(), diagnostics, ..Default::default() }
        });
        let report = report.or(build_report.as_ref());
        let Some(report) = report else {
            self.editor.semantic_hover = None;
            for object in &mut self.objects {
                object.editor.semantic_hover = None;
            }
            return;
        };
        let hover_valid = !report
            .diagnostics
            .iter()
            .any(|finding| finding.severity == "error");
        let (context, revision) = if using_device {
            (
                &self.device_semantic.result_source,
                self.device_semantic.revision,
            )
        } else if using_task {
            (
                &self.task_semantic.result_source,
                self.task_semantic.revision,
            )
        } else {
            (&self.semantic.result_source, self.semantic.revision)
        };
        if !hover_valid {
            self.editor.semantic_hover = None;
            for object in &mut self.objects {
                object.editor.semantic_hover = None;
            }
        }
        match self.active {
            Tab::Main
                if using_device && self.device_includes_main()
                    || using_task
                        && self
                            .current_runtime()
                            .task
                            .entries()
                            .iter()
                            .any(|call| call.program == "@main")
                    || !using_device && !using_task && self.semantic_entry.is_none() =>
            {
                if hover_valid
                    && self.editor.semantic_hover.as_ref().is_none_or(|model| {
                        !model.matches(&self.source, context, revision, using_task)
                    })
                {
                    self.editor.semantic_hover = Some(st_hover::Model::new(
                        &self.source,
                        context,
                        revision,
                        using_task,
                        None,
                        report,
                        false,
                    ));
                }
                self.editor.semantic_marks = Some(st_marks::Marks::new(
                    &self.source,
                    report
                        .diagnostics
                        .iter()
                        .filter(|finding| finding.location.object.is_none()),
                    false,
                ));
            }
            Tab::Object(index) if self.objects[index].owner == self.active_device => {
                let object = &mut self.objects[index];
                let declarations = object.language == objects::Language::Fbd;
                if !matches!(
                    object.language,
                    objects::Language::St | objects::Language::Fbd
                ) {
                    return;
                }
                let source = if declarations {
                    &object.declarations
                } else {
                    &object.source
                };
                if hover_valid
                    && object
                        .editor
                        .semantic_hover
                        .as_ref()
                        .is_none_or(|model| !model.matches(source, context, revision, using_task))
                {
                    object.editor.semantic_hover = Some(st_hover::Model::new(
                        source,
                        context,
                        revision,
                        using_task,
                        Some(index),
                        report,
                        declarations,
                    ));
                }
                object.editor.semantic_marks = Some(st_marks::Marks::new(
                    source,
                    report.diagnostics.iter().filter(|finding| {
                        finding.location.object == Some(index)
                            && finding.location.source == object.name
                    }),
                    declarations,
                ));
            }
            _ => {
                self.editor.semantic_hover = None;
                for object in &mut self.objects {
                    object.editor.semantic_hover = None;
                }
            }
        }
    }

    pub(super) fn semantic_info_requests(&mut self) {
        if let Some(symbol) = self.symbols.reference_request.take() {
            if self.semantic.result_source == self.analysis_source()
                && self
                    .semantic
                    .result
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .is_some_and(|report| !report.diagnostics.iter().any(|d| d.severity == "error"))
            {
                self.show_semantic_symbol(symbol, false);
            }
        }
        let editor = match self.active {
            Tab::Main => &mut self.editor,
            Tab::Object(index)
                if self.objects[index].owner == self.active_device
                    && matches!(
                        self.objects[index].language,
                        objects::Language::St | objects::Language::Fbd
                    ) =>
            {
                &mut self.objects[index].editor
            }
            _ => return,
        };
        let request = editor
            .references_request
            .take()
            .map(|cursor| (cursor, true))
            .or_else(|| editor.info_request.take().map(|cursor| (cursor, false)));
        let Some((cursor, references_only)) = request else {
            return;
        };
        let object = match self.active {
            Tab::Object(index) => Some(index),
            _ => None,
        };
        let declarations =
            object.is_some_and(|index| self.objects[index].language == objects::Language::Fbd);
        let source = object.map_or(self.source.as_str(), |index| {
            if declarations {
                self.objects[index].declarations.as_str()
            } else {
                self.objects[index].source.as_str()
            }
        });
        let (line, column, _) = st_position::position(source, cursor, cursor);
        // Generated FBD ST prepends one PROGRAM line to user declarations.
        let line = line + usize::from(declarations);
        let using_device = self.device_analysis_current()
            && self.device_semantic.result.as_ref().is_some_and(|result| {
                result.as_ref().is_ok_and(|report| {
                    !report
                        .diagnostics
                        .iter()
                        .any(|finding| finding.severity == "error")
                })
            });
        let client = if using_device {
            &self.device_semantic
        } else {
            &self.semantic
        };
        let symbol = if using_device || self.semantic.result_source == self.analysis_source() {
            client
                .result
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .filter(|report| {
                    !report
                        .diagnostics
                        .iter()
                        .any(|finding| finding.severity == "error")
                })
                .and_then(|r| {
                    r.symbol_at(object, line, column).or_else(|| {
                        signature_help::member_info(source, cursor, self.dialect, &r.symbols)
                    })
                })
        } else {
            None
        };
        if let Some(symbol) = symbol {
            self.show_semantic_symbol(symbol, using_device);
        } else {
            self.semantic_info = None;
            let info = st_language::symbol_info(source, cursor, self.dialect);
            let snapshot = source.to_owned();
            let editor = if let Some(index) = object {
                &mut self.objects[index].editor
            } else {
                &mut self.editor
            };
            if references_only {
                editor.local_references(&snapshot, cursor, self.dialect);
            } else {
                editor.set_local_info(snapshot, info);
            }
        }
    }

    fn show_semantic_symbol(&mut self, symbol: semantic::Symbol, device: bool) {
        let client = if device {
            &self.device_semantic
        } else {
            &self.semantic
        };
        let symbol = client
            .result
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .and_then(|report| report.port_for_symbol(&symbol))
            .unwrap_or(symbol);
        let references = client
            .result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|report| {
                report
                    .references(&symbol)
                    .into_iter()
                    .filter_map(|usage| {
                        let (name, text) = if let Some(index) = usage.object {
                            let object = self.objects.get(index)?;
                            if object.owner != self.active_device {
                                return None;
                            }
                            let text = match object.language {
                                objects::Language::St => {
                                    std::borrow::Cow::Borrowed(object.source.as_str())
                                }
                                objects::Language::Ld if device => std::borrow::Cow::Owned(
                                    object
                                        .ladder
                                        .compile(&object.name, &object.declarations)
                                        .ok()?,
                                ),
                                objects::Language::Sfc if device => std::borrow::Cow::Owned(
                                    object.sfc_source().ok()?,
                                ),
                                objects::Language::Fbd if device => std::borrow::Cow::Owned(
                                    fbd_compile::with_declarations(
                                        &object.fbd.document,
                                        &object.name,
                                        &object.declarations,
                                    )
                                    .ok()?,
                                ),
                                _ => return None,
                            };
                            (object.name.as_str(), text)
                        } else {
                            if device && !self.device_includes_main()
                                || !device && self.semantic_entry.is_some()
                            {
                                return None;
                            }
                            ("Main", std::borrow::Cow::Borrowed(self.source.as_str()))
                        };
                        let issue = build_diagnostics::Diagnostic {
                            source: name.into(),
                            object: usage.object,
                            line: usage.line,
                            column: usage.column,
                            message: if usage.access == "write" {
                                semantic::ASSIGNMENT_TARGET.into()
                            } else {
                                "Other use".into()
                            },
                            code_line: text.lines().nth(usage.line.checked_sub(1)?)?.into(),
                        };
                        if let Some(object) = usage
                            .object
                            .map(|index| &self.objects[index])
                            .filter(|object| object.language == objects::Language::Fbd)
                        {
                            if fbd_compile::declaration_range(&object.declarations, &issue)
                                .is_none()
                                && fbd_compile::diagnostic_target(
                                    &object.fbd.document,
                                    &object.name,
                                    &object.declarations,
                                    &issue,
                                )
                                .is_none()
                            {
                                return None;
                            }
                        }
                        Some(issue)
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.semantic_info = Some(semantic::Info {
            owner: self.active_device,
            source: client.result_source.clone(),
            device,
            symbol,
            references,
            filter: String::new(),
            selected: None,
            assignments_only: false,
        });
    }

    pub(super) fn semantic_definition_requests(&mut self) {
        let request = match self.active {
            Tab::Main => self
                .editor
                .definition_request
                .take()
                .map(|cursor| (None, cursor)),
            Tab::Object(index)
                if self.objects[index].owner == self.active_device
                    && matches!(
                        self.objects[index].language,
                        objects::Language::St | objects::Language::Fbd
                    ) =>
            {
                self.objects[index]
                    .editor
                    .definition_request
                    .take()
                    .map(|cursor| (Some(index), cursor))
            }
            _ => None,
        };
        let Some((object, cursor)) = request else {
            return;
        };
        let declarations =
            object.is_some_and(|index| self.objects[index].language == objects::Language::Fbd);
        let source = object.map_or(self.source.as_str(), |index| {
            if declarations {
                self.objects[index].declarations.as_str()
            } else {
                self.objects[index].source.as_str()
            }
        });
        let (line, column, _) = st_position::position(source, cursor, cursor);
        let line = line + usize::from(declarations);
        let using_device = self.device_analysis_current()
            && self.device_semantic.result.as_ref().is_some_and(|result| {
                result.as_ref().is_ok_and(|report| {
                    !report
                        .diagnostics
                        .iter()
                        .any(|finding| finding.severity == "error")
                })
            });
        let client = if using_device {
            &self.device_semantic
        } else {
            &self.semantic
        };
        let target = if using_device || self.semantic.result_source == self.analysis_source() {
            client
                .result
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .filter(|report| {
                    !report
                        .diagnostics
                        .iter()
                        .any(|finding| finding.severity == "error")
                })
                .and_then(|report| {
                    report.definition(object, line, column).or_else(|| {
                        signature_help::member_info(source, cursor, self.dialect, &report.symbols)
                            .filter(|member| !member.external)
                            .and_then(|member| member.member_location)
                    })
                })
        } else {
            None
        };
        if let Some(target) = target {
            if using_device {
                self.reveal_device_diagnostic(target);
            } else {
                self.reveal_diagnostic(target);
            }
        } else {
            let range = st_language::definition(source, cursor, self.dialect);
            let editor = if let Some(index) = object {
                &mut self.objects[index].editor
            } else {
                &mut self.editor
            };
            if let Some(range) = range {
                editor.reveal(range);
            } else {
                editor.definition_missing();
            }
        }
    }

    pub(super) fn choose_analysis_entry(&mut self) {
        self.semantic_entry = match self.active {
            Tab::Main => None,
            Tab::Object(index) if self.active_is_program() => Some(index),
            _ => self.semantic_entry.filter(|index| {
                self.objects
                    .get(*index)
                    .is_some_and(|o| o.owner == self.active_device)
            }),
        };
    }

    pub(super) fn analysis_source(&self) -> String {
        if let Some(index) = self.semantic_entry {
            let Some(object) = self.objects.get(index).filter(|object| {
                object.kind == objects::Kind::Program && object.owner == self.active_device
            }) else {
                return String::new();
            };
            let source = match object.language {
                objects::Language::Fbd => match fbd_compile::with_declarations(
                    &object.fbd.document,
                    &object.name,
                    &object.declarations,
                ) {
                    Ok(source) => source,
                    Err(_) => return String::new(),
                },
                objects::Language::Ld => {
                    match object.ladder.compile(&object.name, &object.declarations) {
                        Ok(source) => source,
                        Err(_) => return String::new(),
                    }
                }
                objects::Language::Sfc => match object.sfc_source() {
                    Ok(source) => source,
                    Err(_) => return String::new(),
                },
                objects::Language::St => object.source.clone(),
                _ => return String::new(),
            };
            source_bundle::assemble_entries(
                &[(object.name.clone(), Some(index), source)],
                self.active_device,
                &self.objects,
            )
        } else {
            source_bundle::assemble_entries(
                &[("Entry program".into(), None, self.source.clone())],
                self.active_device,
                &self.objects,
            )
        }
    }
    pub(super) fn reveal_build_diagnostic(&mut self, issue: build_diagnostics::Diagnostic) {
        if let Some(index) = issue.object.filter(|index| {
            self.objects.get(*index).is_some_and(|object| {
                object.owner == self.active_device
                    && object.name == issue.source
                    && object.language == objects::Language::Ld
            })
        }) {
            let object = &self.objects[index];
            let current = object
                .ladder
                .compile(&object.name, &object.declarations)
                .is_ok_and(|source| {
                    self.current_runtime()
                        .build_contains_source(&object.name, index, &source)
                });
            if current && self.objects[index].reveal_fbd_diagnostic(&issue) {
                self.open(Tab::Object(index));
            } else {
                self.project_message="Ladder source changed or location is unresolved. Build again to refresh diagnostics.".into();
            }
            return;
        }
        if let Some(index) = issue.object {
            if let Some(object) = self.objects.get(index).filter(|object| {
                object.owner == self.active_device
                    && object.name == issue.source
                    && object.language == objects::Language::Fbd
            }) {
                let current = fbd_compile::with_declarations(
                    &object.fbd.document,
                    &object.name,
                    &object.declarations,
                )
                .is_ok_and(|source| {
                    self.current_runtime()
                        .build_contains_source(&object.name, index, &source)
                });
                if current && self.objects[index].reveal_fbd_diagnostic(&issue) {
                    self.open(Tab::Object(index));
                } else {
                    self.project_message = "FBD location is unresolved or source changed since build. Build again to refresh diagnostics.".into();
                }
                return;
            }
        }
        let current = match issue.object {
            None => self
                .current_runtime()
                .build_contains_entry(&issue.source, None, &self.source),
            Some(index) => self.objects.get(index).is_some_and(|object| {
                object.owner == self.active_device
                    && object.name == issue.source
                    && object.language == objects::Language::St
                    && self.current_runtime().build_contains_entry(
                        &object.name,
                        Some(index),
                        &object.source,
                    )
            }),
        };
        if !current {
            self.project_message = i18n::tr(
                "Kilden er endret etter bygging. Bygg på nytt for å oppdatere diagnostikken.",
            )
            .into();
            return;
        }
        let source = issue.object.map_or(self.source.as_str(), |index| {
            self.objects[index].source.as_str()
        });
        let Some(range) = build_diagnostics::range(source, &issue) else {
            self.project_message =
                i18n::tr("Byggefeilens plassering kunne ikke finnes i gjeldende kilde.").into();
            return;
        };
        if let Some(index) = issue.object {
            self.objects[index].editor.reveal(range);
            self.open(Tab::Object(index));
        } else {
            self.editor.reveal(range);
            self.open(Tab::Main);
        }
    }

    pub(super) fn reveal_diagnostic(&mut self, issue: build_diagnostics::Diagnostic) {
        if let Some(index) = issue.object {
            if self.objects.get(index).is_some_and(|object| {
                object.owner == self.active_device
                    && object.name == issue.source
                    && matches!(
                        object.language,
                        objects::Language::Fbd | objects::Language::Ld
                    )
            }) {
                let current = self.analysis_source();
                if !current.is_empty()
                    && self.semantic.result_source == current
                    && self.objects[index].reveal_fbd_diagnostic(&issue)
                {
                    self.open(Tab::Object(index));
                }
                return;
            }
            if let Some(object) = self.objects.get_mut(index).filter(|o| {
                o.owner == self.active_device
                    && o.name == issue.source
                    && o.language == objects::Language::St
            }) {
                if let Some(range) = build_diagnostics::range(&object.source, &issue) {
                    object.editor.reveal(range);
                    self.open(Tab::Object(index));
                }
            }
        } else if self.semantic_entry.is_none() {
            if let Some(range) = build_diagnostics::range(&self.source, &issue) {
                self.editor.reveal(range);
                self.open(Tab::Main);
            }
        }
    }

    pub(super) fn active_is_program(&self) -> bool {
        match self.active {
            Tab::Main => true,
            Tab::Object(index) => self.objects.get(index).is_some_and(|o| {
                o.kind == objects::Kind::Program
                    && o.owner == self.active_device
                    && matches!(
                        o.language,
                        objects::Language::St | objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
                    )
            }),
            _ => false,
        }
    }
    /// The program a build without task calls uses: the program in the active editor, or
    /// the active device's Main when another tab is active (the connection page, Watch), so
    /// «connect, then build» works. A block, function, list or type of the same device is part
    /// of that program, so it can be built while it is written.
    pub(super) fn build_tab(&self) -> Option<Tab> {
        if self.active_is_program() {
            return Some(self.active);
        }
        let belongs = match self.active {
            Tab::Object(index) => self
                .objects
                .get(index)
                .is_some_and(|o| o.owner == self.active_device && o.kind != objects::Kind::Program),
            _ => true,
        };
        (belongs && task::program_name(&self.source).is_some()).then_some(Tab::Main)
    }
    pub(super) fn validate_fbd_target_blocks(&self, document: &crate::networks::Document, owner: Option<u64>) -> Result<(),String> {
        let caps=self.editor_capabilities(owner);
        for network in document.networks.iter().filter(|n|n.enabled) {for block in &network.graph.blocks {
            // Jumps and returns are plain ST (IF guards): every FBD target takes them.
            if !block.kind.flow() && !caps.fbd_blocks.iter().any(|kind|kind==block.kind.id()) {return Err(format!("Selected target does not support FBD block {}.",block.kind.label()));}
            if block.timer_pt_pin().is_some_and(|pin|network.graph.wires.iter().any(|w|w.to==block.id&&w.pin==pin)) && !caps.dynamic_timer_pt(block.kind.id()) {return Err(format!("Selected target does not support dynamic FBD {} PT with runtime-defined semantics.",block.kind.label()));}
        }}
        Ok(())
    }
    pub(super) fn validate_ld_target_blocks(&self, document: &crate::ladder::Document, owner: Option<u64>) -> Result<(),String> {
        let caps=self.editor_capabilities(owner);
        for rung in document.rungs.iter().filter(|rung|rung.enabled) {
            for counter in rung.all_counters() {
                let kind=match counter.kind {crate::ladder::CounterKind::Ctu=>"ctu",crate::ladder::CounterKind::Ctd=>"ctd",crate::ladder::CounterKind::Ctud=>"ctud"};
                if !caps.ld_block(kind) {return Err(format!("Selected target does not support LD counter {}.",kind.to_ascii_uppercase()));}
            }
            for timer in rung.all_timers() {
                let kind=match timer.kind {crate::ladder::TimerKind::Ton=>"ton",crate::ladder::TimerKind::Tof=>"tof",crate::ladder::TimerKind::Tp=>"tp"};
                if !caps.ld_block(kind) {return Err(format!("Selected target does not support LD timer {}.",kind.to_ascii_uppercase()));}
            }
        }
        Ok(())
    }
    pub(super) fn active_build_source(&self) -> Result<String, String> {
        self.validate_library_sources()?;
        let Some(tab) = self.build_tab() else {
            return Err("Select a program belonging to the active device before building.".into());
        };
        match tab {
            Tab::Main => Ok(source_bundle::assemble_entries(
                &[("Entry program".into(), None, self.source.clone())],
                self.active_device,
                &self.objects,
            )),
            Tab::Object(index) => {
                let object = &self.objects[index];
                let source = if object.language == objects::Language::Ld {
                    self.validate_ld_target_blocks(&object.ladder,object.owner)?;
                    object.ladder.compile(&object.name, &object.declarations)?
                } else if object.language == objects::Language::Sfc {
                    object.sfc_source()?
                } else if object.language == objects::Language::Fbd {
                    self.validate_fbd_target_blocks(&object.fbd.document,object.owner)?;
                    self.validate_project_fbs(&object.fbd.document)?;
                    fbd_compile::with_declarations(
                        &object.fbd.document,
                        &object.name,
                        &object.declarations,
                    )?
                } else {
                    object.source.clone()
                };
                Ok(source_bundle::assemble_entries(
                    &[(object.name.clone(), Some(index), source)],
                    object.owner,
                    &self.objects,
                ))
            }
            _ => unreachable!(),
        }
    }
    pub(super) fn resolve_task_program(&self, program: &str) -> Result<Tab, String> {
        if program == "@main" {
            if self.source.trim().is_empty() {
                return Err(
                    "Task binding refers to an empty Main buffer. Change Call before building."
                        .into(),
                );
            }
            return Ok(Tab::Main);
        }
        self.objects.iter().enumerate().find(|(_, object)| object.owner == self.active_device
            && object.name == program && object.kind == objects::Kind::Program
            && matches!(object.language, objects::Language::St | objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc))
            .map(|(index, _)| Tab::Object(index))
            .ok_or_else(|| format!("Task program '{program}' is missing, renamed or unsupported for this device. Change Call before building."))
    }
    pub(super) fn task_entry(&self) -> Result<Option<Tab>, String> {
        let entries = self.current_runtime().task.entries();
        let index = self
            .current_runtime()
            .task_call
            .min(entries.len().saturating_sub(1));
        entries
            .get(index)
            .map(|call| self.resolve_task_program(&call.program))
            .transpose()
    }
    /// The source a build of the active device compiles: the programs its tasks call with
    /// their configuration, and the line that has the profiler measure it when it is on
    /// (Studio 0.999.335; read by st-rewrite.mjs, a comment to everything else).
    pub(super) fn configured_build_source(&self) -> Result<String, String> {
        let mut source = self.configured_program_source()?;
        // And the line that builds the debugger in (Studio 0.999.336).
        for (on, line) in [(self.current_runtime().profile, crate::profiler::LINE), (self.current_runtime().debug.on, crate::debugger::LINE)] {
            if !on {
                continue;
            }
            if !source.ends_with('\n') {
                source.push('\n');
            }
            source.push_str(line);
            source.push('\n');
        }
        Ok(source)
    }

    fn configured_program_source(&self) -> Result<String, String> {
        if let Some(device) = self.instances.iter().find(|d| Some(d.id) == self.active_device && !d.entry.package.programmable()) {
            return Err(crate::i18n::format("Program build and deployment are not supported by {}.", &[device.entry.package.name_in(crate::i18n::code())]));
        }
        self.validate_library_sources()?;
        let settings = &self.current_runtime().task;
        settings.validate()?;
        let calls = settings.entries();
        // The alarm configuration goes into its program (Studio 0.999.195).
        let alarms = self.current_runtime().alarms.as_ref().filter(|a| !a.alarms.is_empty());
        let alarm_program = alarms.and_then(|a| a.program_among(&calls)).map(str::to_owned);
        let mut alarms_placed = false;
        // And the control variables of the recipes on the PLC (Studio 0.999.241).
        let recipes = &self.current_runtime().recipes;
        let recipe_programs = crate::recipes::plc_programs(recipes, &calls);
        let mut recipes_placed: Vec<String> = Vec::new();
        // And the control variables of the data sources (Studio 0.999.249).
        let data = self.current_runtime().data_sources.as_ref().filter(|d| !d.is_empty());
        let data_program = data.and_then(|d| d.program_among(&calls)).map(str::to_owned);
        let mut data_placed = false;
        if calls.is_empty() {
            let source = self.active_build_source()?;
            let source = match (data, task::program_name(&source)) {
                (Some(data), Some(program)) => {
                    if !data.program.trim().is_empty() && !data.program.trim().eq_ignore_ascii_case(&program) {
                        return Err(crate::i18n::format("The data sources are declared in the program {}, which no task calls.", &[data.program.trim()]));
                    }
                    data.inject(&source, &program).map_err(|error| crate::i18n::format("Data sources: {}", &[&error]))?
                }
                _ => source,
            };
            // Without task calls the program built runs alone: it declares the recipes' variables.
            let source = match task::program_name(&source) {
                Some(program) if recipes.iter().any(|d| d.on_plc) => {
                    let alone = [task::Call { program: program.clone(), instance: settings.instance.clone() }];
                    if let Some(other) = crate::recipes::plc_programs(recipes, &alone).iter().find(|p| !p.eq_ignore_ascii_case(&program)) {
                        return Err(crate::i18n::format("The recipes on the PLC are declared in the program {}, which no task calls.", &[other]));
                    }
                    crate::recipes::inject(recipes, &alone, &source, &program, &program).map_err(|error| crate::i18n::format("Recipes: {}", &[&error]))?
                }
                _ => source,
            };
            // Without task calls the program built runs alone; the alarms go into it.
            return match alarms {
                Some(alarms) => {
                    let program = task::program_name(&source).ok_or_else(|| crate::i18n::tr("The alarm configuration runs in a program a task calls; add the program to the task configuration.").to_owned())?;
                    if !alarms.program.trim().is_empty() && !alarms.program.trim().eq_ignore_ascii_case(&program) {
                        return Err(crate::i18n::format("The alarm configuration runs in the program {}, which no task calls.", &[alarms.program.trim()]));
                    }
                    alarms.inject(&source, &program).map_err(|error| crate::i18n::format("Alarm configuration: {}", &[&error]))
                }
                None => Ok(source),
            };
        }
        let mut entries = Vec::new();
        let mut compiled = Vec::new();
        let mut seen = Vec::new();
        let calls_for_recipes = calls.clone();
        for (index, call) in calls.into_iter().enumerate() {
            let tab = self
                .resolve_task_program(&call.program)
                .map_err(|error| format!("Task call {} [{}]: {error}", index + 1, call.instance))?;
            let (name, index, source) = match tab {
                Tab::Main => ("Entry program".to_owned(), None, self.source.clone()),
                Tab::Object(index) => {
                    let object = &self.objects[index];
                    let source = if object.language == objects::Language::Ld {
                        self.validate_ld_target_blocks(&object.ladder,object.owner)?;
                    object.ladder.compile(&object.name, &object.declarations)?
                    } else if object.language == objects::Language::Sfc {
                        object.sfc_source()?
                    } else if object.language == objects::Language::Fbd {
                        self.validate_fbd_target_blocks(&object.fbd.document,object.owner)?;
                    self.validate_project_fbs(&object.fbd.document)?;
                        fbd_compile::with_declarations(
                            &object.fbd.document,
                            &object.name,
                            &object.declarations,
                        )?
                    } else {
                        object.source.clone()
                    };
                    (object.name.clone(), Some(index), source)
                }
                _ => unreachable!(),
            };
            let program = task::program_name(&source).ok_or_else(|| {
                format!("Task call '{}' has no PROGRAM declaration.", call.program)
            })?;
            let source = if !seen.contains(&tab) && recipe_programs.iter().any(|p| p.eq_ignore_ascii_case(&call.program)) {
                recipes_placed.push(call.program.clone());
                crate::recipes::inject(recipes, &calls_for_recipes, &source, &call.program, &program).map_err(|error| crate::i18n::format("Recipes: {}", &[&error]))?
            } else {
                source
            };
            let source = match (data, &data_program) {
                (Some(data), Some(wanted)) if !seen.contains(&tab) && call.program.eq_ignore_ascii_case(wanted) => {
                    data_placed = true;
                    data.inject(&source, &program).map_err(|error| crate::i18n::format("Data sources: {}", &[&error]))?
                }
                _ => source,
            };
            let source = match (alarms, &alarm_program) {
                (Some(alarms), Some(wanted)) if !seen.contains(&tab) && call.program.eq_ignore_ascii_case(wanted) => {
                    alarms_placed = true;
                    alarms.inject(&source, &program).map_err(|error| crate::i18n::format("Alarm configuration: {}", &[&error]))?
                }
                _ => source,
            };
            compiled.push((program, call.instance));
            if !seen.contains(&tab) {
                entries.push((name, index, source));
                seen.push(tab);
            }
        }
        if let Some(missing) = recipe_programs.iter().find(|p| !recipes_placed.iter().any(|q| q.eq_ignore_ascii_case(p))) {
            return Err(crate::i18n::format("The recipes on the PLC are declared in the program {}, which no task calls.", &[missing]));
        }
        if data.is_some() && !data_placed {
            return Err(crate::i18n::format("The data sources are declared in the program {}, which no task calls.", &[data_program.as_deref().unwrap_or("?")]));
        }
        if alarms.is_some() && !alarms_placed {
            return Err(crate::i18n::format("The alarm configuration runs in the program {}, which no task calls.", &[alarm_program.as_deref().unwrap_or("?")]));
        }
        let mut source =
            source_bundle::assemble_entries(&entries, self.active_device, &self.objects);
        let explicit = st_language::lex(&source, self.dialect).iter().any(|token| {
            token.kind == st_language::Kind::Keyword
                && source[token.bytes.clone()].eq_ignore_ascii_case("CONFIGURATION")
        });
        if !explicit {
            source.push_str(&settings.configuration(&compiled)?);
        }
        if source.len() > 1_000_000 {
            return Err("Task source exceeds the 1 MB build limit.".into());
        }
        Ok(source)
    }
    pub(super) fn task_or_active_program(&self) -> bool {
        self.current_runtime().task.has_calls() || self.build_tab().is_some()
    }
    /// Why Simulate cannot be pressed now, or None.
    pub(super) fn simulate_refusal(&self) -> Option<&'static str> {
        let tr = crate::i18n::tr;
        let runtime = self.current_runtime();
        if self.simulate_when_ready || runtime.has_simulation_support() && runtime.busy() {
            return Some(tr("Wait until the current operation has finished."));
        }
        if !runtime.has_simulation_support()
            && (self.active_device.is_some() || crate::add_device::procerion(&self.runtimes.models()).is_none())
        {
            return Some(tr("Only programs for the Procerion runtime can be simulated on this PC."));
        }
        if !self.task_or_active_program() {
            return Some(tr("Open the program to simulate, or add a call in Task configuration."));
        }
        (self.active == Tab::Main && !runtime.task.has_calls() && self.source.trim().is_empty())
            .then(|| tr("Main is empty. Write a program first."))
    }
    /// Starts the simulation. A project without a PLC gets the Procerion runtime first.
    pub(super) fn simulate(&mut self) {
        if !self.current_runtime().has_simulation_support() {
            if !self.instances.is_empty() {
                // The program without a PLC is shown; the project's PLCs have their own.
                self.project_message = crate::i18n::tr("Choose the PLC to simulate in the project tree first.").into();
                return;
            }
            if self.add_procerion_runtime() {
                let name = self.instances.last().map_or(String::new(), |d| d.name.clone());
                self.project_message = crate::i18n::format("The project had no PLC. Added {} (Procerion runtime) for the program.", &[&name]);
                self.simulate_when_ready = true;
            }
            return;
        }
        let project = crate::simulation::project_key(self.project_path.as_deref());
        self.current_runtime_mut().start_simulation(&project);
    }
    /// A simulation that is connected gets the build of the active program or the task
    /// (Studio 0.999.124); the panel uploads it when it is done.
    pub(super) fn simulation_tick(&mut self) {
        if self.simulate_when_ready && self.current_runtime().can_simulate() {
            self.simulate_when_ready = false;
            self.simulate();
        }
        if let Some(ok) = self.current_runtime_mut().take_build_finished() {
            // The errors, when the log names them; the log itself for anything else.
            if !ok && !self.current_runtime().build_findings().is_empty() {
                self.message_tab = 0;
            }
        }
        if let Some(notice) = self.current_runtime_mut().take_notice() {
            self.project_message = notice;
        }
        if self.current_runtime_mut().take_simulation_began() {
            self.show_watch = true;
            self.dock_focus_watch = true;
        }
        if self.current_runtime().simulation_wants_build() {
            self.build_active_program();
            self.current_runtime_mut().simulation_building();
        }
    }
    pub(super) fn build_active_program(&mut self) {
        if !self.current_runtime().can_build() {
            return;
        }
        match self.configured_build_source() {
            Ok(source) => {
                self.give_project_copy();
                self.current_runtime_mut().build_source(source)
            }
            Err(error) => self.current_runtime_mut().build_error(error),
        }
        self.message_tab = 1;
        self.show_messages = true;
    }
    /// Builds the active program and uploads it to the connected PLC (Studio 0.999.323).
    pub(super) fn build_and_deploy_active_program(&mut self) {
        if !self.current_runtime().can_build() {
            return;
        }
        match self.configured_build_source() {
            Ok(source) => {
                self.give_project_copy();
                self.current_runtime_mut().build_and_deploy_source(source)
            }
            Err(error) => self.current_runtime_mut().build_error(error),
        }
        self.message_tab = 1;
        self.show_messages = true;
    }
    /// PLCopen XML with the open FBD program as FBD.
    fn plcopen_fbd_text(&self) -> Result<String, String> {
            self.validate_library_sources()?;
            let Tab::Object(index) = self.active else {return Err("Select an FBD program.".into());};
            let object = self.objects.get(index).ok_or("Select an FBD program.")?;
            if object.owner != self.active_device || object.kind != objects::Kind::Program || object.language != objects::Language::Fbd {
                return Err("Select an FBD program belonging to the active device.".into());
            }
            let native = crate::plcopen_fbd::body(&object.fbd.document, &object.name, &object.declarations)?;
            let skeleton = format!("PROGRAM {}\n{}\nEND_PROGRAM", object.name, object.declarations);
            let source = source_bundle::assemble_entries(&[(object.name.clone(), Some(index), skeleton)], object.owner, &self.objects);
            let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_secs();
            let date = crate::project_report::utc_date(seconds).replace(" UTC", "Z").replacen(' ', "T", 1);
            crate::plcopen::export_graphical(&source, &date, &object.name, &native)
        }
    pub(super) fn export_plcopen_fbd(&mut self) {
        let result = self.plcopen_fbd_text();
        match result {
            Ok(xml) => {
                if let Some(path) = rfd::FileDialog::new().add_filter("PLCopen XML 2.01", &["xml"])
                    .set_file_name("program-fbd.xml").save_file() {
                    self.project_message = match project_backup::write(&path, &xml) {
                        Ok(()) => format!("Native BOOL FBD exported; networks stacked, no task/hardware configuration: {}",path.display()),
                        Err(error) => error,
                    };
                }
            }
            Err(error) => self.project_message = error,
        }
    }
    /// PLCopen XML with the open Ladder program as Ladder.
    fn plcopen_ld_text(&self) -> Result<String, String> {
            self.validate_library_sources()?;
            let Tab::Object(index)=self.active else{return Err("Select an LD program.".into());};let object=self.objects.get(index).ok_or("Select an LD program.")?;
            if object.owner!=self.active_device||object.kind!=objects::Kind::Program||object.language!=objects::Language::Ld{return Err("Select an LD program belonging to the active device.".into());}
            let (native,declarations)=crate::plcopen_ld::portable_body(&object.ladder,&object.name,&object.declarations)?;
            let skeleton=format!("PROGRAM {}\n{}\nEND_PROGRAM",object.name,declarations);
            let source=source_bundle::assemble_entries(&[(object.name.clone(),Some(index),skeleton)],object.owner,&self.objects);
            let seconds=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_secs();let date=crate::project_report::utc_date(seconds).replace(" UTC","Z").replacen(' ',"T",1);
            crate::plcopen::export_graphical(&source,&date,&object.name,&native)
        }
    pub(super) fn export_plcopen_ld(&mut self) {
        let result = self.plcopen_ld_text();
        match result{Ok(xml)=>{if let Some(path)=rfd::FileDialog::new().add_filter("PLCopen XML 2.01",&["xml"]).set_file_name("program-ld.xml").save_file(){self.project_message=match project_backup::write(&path,&xml){Ok(())=>format!("Native BOOL LD exported; startup state preserved, layout normalized, no task/hardware configuration: {}",path.display()),Err(error)=>error};}},Err(error)=>self.project_message=error}
    }
    /// PLCopen XML with the open SFC program as SFC.
    fn plcopen_sfc_text(&self) -> Result<String, String> {
            self.validate_library_sources()?;
            let Tab::Object(index) = self.active else { return Err("Select an SFC program.".to_string()); };
            let object = self.objects.get(index).ok_or("Select an SFC program.")?;
            if object.owner != self.active_device || !matches!(object.kind, objects::Kind::Program | objects::Kind::FunctionBlock) || object.language != objects::Language::Sfc {
                return Err("Select an SFC program belonging to the active device.".into());
            }
            let native = crate::plcopen_sfc::body(&object.sfc, &object.name, &object.declarations)?;
            let keyword = object.kind.keyword();
            let skeleton = format!("{keyword} {}
{}
END_{keyword}", object.name, object.declarations);
            let source = source_bundle::assemble_entries(&[(object.name.clone(), Some(index), skeleton)], object.owner, &self.objects);
            let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
            let date = crate::project_report::utc_date(seconds).replace(" UTC", "Z").replacen(' ', "T", 1);
            crate::plcopen::export_graphical(&source, &date, &object.name, &native)
        }
    pub(super) fn export_plcopen_sfc(&mut self) {
        let result = self.plcopen_sfc_text();
        match result {
            Ok(xml) => {
                if let Some(path) = rfd::FileDialog::new().add_filter("PLCopen XML 2.01", &["xml"]).set_file_name("program-sfc.xml").save_file() {
                    self.project_message = match project_backup::write(&path, &xml) {
                        Ok(()) => format!("SFC exported with steps, transitions, branches and actions; no task/hardware configuration: {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            Err(error) => self.project_message = error,
        }
    }
    /// PLCopen XML with the open program as ST.
    fn plcopen_source_text(&self) -> Result<String, String> {
        let source = self.active_build_source()?;
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
        let date = crate::project_report::utc_date(seconds);
        crate::plcopen::export(&source, &date.replace(" UTC", "Z").replacen(' ', "T", 1))
    }
    /// The open program in its own language.
    pub(super) fn plcopen_text(&self) -> Result<String, String> {
        let language = match self.active {
            Tab::Object(index) => self.objects.get(index).map(|o| o.language),
            _ => None,
        };
        match language {
            Some(objects::Language::Fbd) => self.plcopen_fbd_text(),
            Some(objects::Language::Ld) => self.plcopen_ld_text(),
            Some(objects::Language::Sfc) => self.plcopen_sfc_text(),
            _ => self.plcopen_source_text(),
        }
    }
    pub(super) fn export_plcopen_source(&mut self) {
        let result = self.plcopen_source_text();
        match result {
            Ok(xml) => {
                if let Some(path) = rfd::FileDialog::new().add_filter("PLCopen XML 2.01", &["xml"])
                    .set_file_name("program-source.xml").save_file() {
                    self.project_message = match project_backup::write(&path, &xml) {
                        Ok(()) => format!("PLCopen XML exported (ST bodies; no diagram layout, tasks or hardware): {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            Err(error) => self.project_message = error,
        }
    }
    pub(super) fn export_active_source(&mut self) {
        match self.active_build_source() {
            Ok(source) => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Structured Text", &["st"])
                    .set_file_name("program-source.st")
                    .save_file()
                {
                    self.project_message = match project_backup::write(&path, &source) {
                        Ok(()) => format!("Source exported: {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            Err(error) => self.project_message = error,
        }
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// A project with ST, FBD and Ladder programs in one task (also used by workflow_tests).
    pub(crate) fn ladder_fixture() -> Studio {
        let mut studio = Studio::new();
        let mut feed = objects::Object::new(
            None,
            "Feed".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        feed.source =
            "PROGRAM Feed VAR Count : INT; END_VAR Count := Count + 1; END_PROGRAM".into();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.fbd.document = networks::Document::demo();
        diagram.fbd.document.networks.truncate(1);
        let mut ladder = objects::Object::new(
            None,
            "Ladder".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        ladder.declarations = "VAR Enable, Stop, Lamp, HeldLamp, NegLamp, RisePulse, FallPulse, GatedRise, OnDelay, OffDelay, TimedPulse, ResetCount, LoadCount, CountReached, CountdownDone, CountWithDelay, Down, LoadBoth, ResetBoth, UpperBoth, LowerBoth : BOOL; CountUpValue, CountDownValue, BothValue : INT; OnDelayElapsed, OffDelayElapsed, TimedPulseElapsed : TIME; END_VAR".into();
        for (coil, output) in [
            (crate::ladder::Coil::Set, "HeldLamp"),
            (crate::ladder::Coil::Reset, "HeldLamp"),
            (crate::ladder::Coil::Negated, "NegLamp"),
        ] {
            let mut rung = crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                coil,
                output: output.into(),
                ..Default::default()
            };
            rung.branches[0].push(crate::ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Stop".into(),
                normally_closed: true,
                edge: Default::default(),
            });
            rung.branches.push(
                vec![crate::ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                    variable: "Lamp".into(),
                    normally_closed: false,
                    edge: Default::default(),
                }]
                .into(),
            );
            ladder.ladder.rungs.push(rung);
        }
        for (edge, output) in [
            (crate::ladder::Edge::Rising, "RisePulse"),
            (crate::ladder::Edge::Falling, "FallPulse"),
            (crate::ladder::Edge::Rising, "GatedRise"),
        ] {
            let mut contacts = vec![crate::ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Enable".into(),
                normally_closed: false,
                edge,
            }];
            if output == "GatedRise" {
                contacts.insert(
                    0,
                    crate::ladder::Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                        variable: "Stop".into(),
                        normally_closed: false,
                        edge: crate::ladder::Edge::Level,
                    },
                );
            }
            ladder.ladder.rungs.push(crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(), block: None, more_blocks: Vec::new(),
                name: output.into(),
                enabled: true,
                output: output.into(),
                coil: crate::ladder::Coil::Normal,
                comparison: None,
                comment: String::new(),
                branches: vec![contacts.into()],
                timer: None,
                counter: None,
            });
        }
        for (kind, output) in [
            (crate::ladder::TimerKind::Ton, "OnDelay"),
            (crate::ladder::TimerKind::Tof, "OffDelay"),
            (crate::ladder::TimerKind::Tp, "TimedPulse"),
        ] {
            ladder.ladder.rungs.push(crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                output: output.into(),
                timer: Some(crate::ladder::Timer {
                    kind,
                    elapsed: format!("{output}Elapsed"),
                    preset_ms: 100,
                }),
                ..Default::default()
            });
        }
        for (kind, output, control, value) in [
            (
                crate::ladder::CounterKind::Ctu,
                "CountReached",
                "ResetCount",
                "CountUpValue",
            ),
            (
                crate::ladder::CounterKind::Ctd,
                "CountdownDone",
                "LoadCount",
                "CountDownValue",
            ),
        ] {
            ladder.ladder.rungs.push(crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                output: output.into(),
                counter: Some(crate::ladder::Counter {
                    kind,
                    down: String::new(),
                    load: String::new(),
                    lower_output: false,
                    preset: 3,
                    control: control.into(),
                    value: value.into(),
                }),
                ..Default::default()
            });
        }
        ladder.ladder.rungs.push(crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            output: "CountWithDelay".into(),
            counter: Some(crate::ladder::Counter {
                down: String::new(),
                load: String::new(),
                lower_output: false,
                kind: crate::ladder::CounterKind::Ctu,
                preset: 2,
                control: "ResetCount".into(),
                value: "".into(),
            }),
            timer: Some(crate::ladder::Timer {
                elapsed: String::new(),
                kind: crate::ladder::TimerKind::Ton,
                preset_ms: 100,
            }),
            ..Default::default()
        });
        for (output, lower_output) in [("UpperBoth", false), ("LowerBoth", true)] {
            ladder.ladder.rungs.push(crate::ladder::Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                output: output.into(),
                counter: Some(crate::ladder::Counter {
                    kind: crate::ladder::CounterKind::Ctud,
                    preset: 3,
                    control: "ResetBoth".into(),
                    value: "BothValue".into(),
                    down: "Down".into(),
                    load: "LoadBoth".into(),
                    lower_output,
                }),
                ..Default::default()
            });
        }
        ladder.ladder.rungs[0].comment =
            "Local scan verification (* comment delimiters are escaped *).\nNo physical I/O."
                .into();
        studio.objects = vec![feed, diagram, ladder];
        studio.active = Tab::Object(2);
        studio.runtime.task.set_calls(vec![
            task::Call {
                program: "Feed".into(),
                instance: "FeedInstance".into(),
            },
            task::Call {
                program: "Diagram".into(),
                instance: "DiagramInstance".into(),
            },
            task::Call {
                program: "Ladder".into(),
                instance: "LadderInstance".into(),
            },
        ]);
        studio
    }
    #[test]
    fn mixed_ladder_task_uses_diagram_source_and_rejects_invalid_bool_bindings() {
        let mut studio = ladder_fixture();
        let source = studio.configured_build_source().unwrap();
        assert!(source.contains("PROGRAM Feed"));
        assert!(source.contains("PROGRAM Diagram"));
        assert!(source.contains("PROGRAM Ladder"));
        assert!(source.contains("Lamp := ((Enable));"));
        assert!(source.contains("LadderInstance"));
        assert!(
            !source.contains("END_VAR\n\nEND_PROGRAM\n(* @procerion-end-source *)\nCONFIGURATION")
        );
        studio.objects[2].ladder.rungs[0].output = "Missing".into();
        assert!(studio
            .configured_build_source()
            .unwrap_err()
            .contains("Network 1"));
    }
    #[test]
    fn ladder_build_diagnostic_selects_network_and_refuses_stale_snapshot() {
        let mut studio = ladder_fixture();
        let source = studio.configured_build_source().unwrap();
        let line = source
            .lines()
            .position(|line| line.starts_with("Lamp :="))
            .unwrap()
            + 1;
        let issue = build_diagnostics::locate(&source, line, 1, "test".into());
        studio.runtime.set_build_snapshot_for_test(source);
        studio.active = Tab::Libraries;
        studio.reveal_build_diagnostic(issue.clone());
        assert_eq!(studio.active, Tab::Object(2));
        assert_eq!(studio.objects[2].ladder_reveal, Some(0));
        studio.active = Tab::Libraries;
        studio.objects[2].ladder.rungs[0].coil = crate::ladder::Coil::Negated;
        studio.reveal_build_diagnostic(issue);
        assert_eq!(studio.active, Tab::Libraries);
        assert!(studio.project_message.contains("changed"));
    }
    #[test]
    #[ignore = "requires cached STruC++ and PROCERION_TEST_ROOT/PROCERION_LADDER_OUTPUT; no runtime traffic"]
    fn cached_compiler_generates_cpp_for_mixed_ladder_task() {
        let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
        let output = std::path::PathBuf::from(std::env::var("PROCERION_LADDER_OUTPUT").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        let source = ladder_fixture().configured_build_source().unwrap();
        let input = output.join("mixed-task.st");
        std::fs::write(&input, source).unwrap();
        let result = std::process::Command::new("node")
            .arg(root.join("scripts/compile-openplc.mjs"))
            .arg(root.join(".studio/toolchains/strucpp-0.7.0/node_modules/strucpp"))
            .arg(&input)
            .arg(output.join("cpp"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(output.join("cpp/generated.hpp").exists());
        assert!(output.join("cpp/debug-map.json").exists());
        let cpp = std::fs::read_to_string(output.join("cpp/pou_LADDER.cpp")).unwrap();
        for line in cpp
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
        {
            assert_eq!(
                line.matches('(').count(),
                line.matches(')').count(),
                "Unbalanced generated C++: {line}"
            );
        }
    }
    #[test]
    fn build_navigation_opens_only_unchanged_sources_and_reports_invalid_locations() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM".into();
        let mut object = objects::Object::new(
            None,
            "Twin".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        object.source = studio.source.clone();
        studio.objects = vec![object];
        for target in [Tab::Main, Tab::Object(0)] {
            studio.active = target;
            let built = studio.active_build_source().unwrap();
            let issue = build_diagnostics::locate(&built, 2, 1, "test".into());
            studio.runtime.set_build_snapshot_for_test(built);
            studio.active = Tab::Libraries;
            studio.reveal_build_diagnostic(issue.clone());
            assert_eq!(studio.active, target);
            studio.active = Tab::Libraries;
            let source = match target {
                Tab::Main => &mut studio.source,
                _ => &mut studio.objects[0].source,
            };
            source.push_str("\n// changed");
            studio.reveal_build_diagnostic(issue.clone());
            assert_eq!(studio.active, Tab::Libraries);
            assert!(!studio.project_message.is_empty());
            let source = match target {
                Tab::Main => &mut studio.source,
                _ => &mut studio.objects[0].source,
            };
            *source = "PROGRAM Main\nEND_PROGRAM".into();
            let mut invalid = issue;
            invalid.line = 999;
            studio.project_message.clear();
            studio.reveal_build_diagnostic(invalid);
            assert_eq!(studio.active, Tab::Libraries);
            assert!(!studio.project_message.is_empty());
        }
    }

    #[test]
    fn identical_main_and_object_sources_keep_distinct_build_locations() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    Motor :\nEND_VAR\nEND_PROGRAM".into();
        let mut object = objects::Object::new(
            None,
            "Twin".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        object.source = studio.source.clone();
        studio.objects = vec![object];
        studio.active = Tab::Main;
        let main = studio.active_build_source().unwrap();
        let issues = build_diagnostics::preflight(&main);
        assert!(!issues.is_empty());
        assert!(issues
            .iter()
            .all(|issue| issue.object.is_none() && issue.source == "Entry program"));
        studio.active = Tab::Object(0);
        let object = studio.active_build_source().unwrap();
        let issues = build_diagnostics::preflight(&object);
        assert!(!issues.is_empty());
        assert!(issues
            .iter()
            .all(|issue| issue.object == Some(0) && issue.source == "Twin"));
    }

    #[test]
    fn fresh_hover_model_is_removed_when_dependency_changes() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.active = Tab::Object(1);
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.task_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[],
            "symbols":[{"name":"RUNS","kind":"variable","scope":"PRODUCER","datatype":"DINT",
                "location":{"source":"Producer","object":1,"line":3,"column":5,"message":"Declaration","code_line":"    Runs : DINT := 0;"}}]
        })).unwrap()));
        studio.update_semantic_marks();
        let source = &studio.objects[1].source;
        let byte = source.find("Runs").unwrap();
        let cursor = source[..byte].chars().count();
        assert!(studio.objects[1]
            .editor
            .semantic_hover
            .as_ref()
            .unwrap()
            .at(source, cursor)
            .is_some());
        studio.objects[0].source.push_str("\n// changed dependency");
        studio.update_semantic_marks();
        assert!(studio.objects[1].editor.semantic_hover.is_none());
    }

    #[test]
    fn inline_task_errors_are_visible_and_disappear_after_dependency_change() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.active = Tab::Object(1);
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.task_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":1, "diagnostics":[{
                "source":"Producer", "object":1, "line":5,"column":1,
                "message":"Invalid assignment", "code_line":"Runs := Runs + 1;",
                "severity":"error", "suggestion":""
            }]
        }))
        .unwrap()));
        studio.update_semantic_marks();
        assert_eq!(
            studio.objects[1]
                .editor
                .semantic_marks
                .as_ref()
                .unwrap()
                .items
                .len(),
            1
        );
        assert!(studio.objects[0].editor.semantic_marks.is_none());
        studio.objects[0].source.push_str("\n// changed dependency");
        studio.update_semantic_marks();
        assert!(studio.objects[1].editor.semantic_marks.is_none());
    }

    #[test]
    fn standalone_fbd_analysis_keeps_identity_and_rejects_changed_dependency() {
        let mut studio = Studio::new();
        let (objects, _) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.semantic_entry = Some(2);
        let source = studio.analysis_source();
        let line = source
            .lines()
            .position(|line| line.contains("N1_B2_") && line.contains("NOT N1_B1_"))
            .unwrap()
            + 1;
        let issue = build_diagnostics::locate(&source, line, 1, "test".into());
        assert_eq!(issue.object, Some(2));
        assert_eq!(issue.source, "Diagram");
        studio.semantic.result_source = source;
        studio.active = Tab::Main;
        studio.reveal_diagnostic(issue.clone());
        assert_eq!(studio.active, Tab::Object(2));
        studio.active = Tab::Main;
        studio.objects[0].source.push_str("\n// dependency changed");
        studio.reveal_diagnostic(issue);
        assert_eq!(studio.active, Tab::Main);
    }
    #[test]
    fn analysis_identity_does_not_depend_on_equal_source_text() {
        let mut studio = Studio::new();
        let mut first = objects::Object::new(
            None,
            "First".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        first.source = studio.source.clone();
        let mut second = objects::Object::new(
            None,
            "Second".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        second.source = studio.source.clone();
        studio.objects = vec![first, second];
        studio.semantic_entry = Some(1);
        assert!(studio
            .analysis_source()
            .starts_with(&build_diagnostics::marker("Second", Some(1))));
        studio.semantic_entry = None;
        assert!(studio
            .analysis_source()
            .starts_with(&build_diagnostics::marker("Entry program", None)));
    }

    #[test]
    fn multiple_calls_share_program_declarations_and_keep_order_and_device_scope() {
        let mut studio = Studio::new();
        let mut logic = objects::Object::new(
            None,
            "Logic".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        logic.source = "PROGRAM Logic\nVAR Value:INT; END_VAR\nValue:=Value+1;\nEND_PROGRAM".into();
        studio.objects = vec![
            logic,
            objects::Object::new(
                Some(99),
                "OtherDevice".into(),
                objects::Kind::Function,
                objects::Language::St,
                "BOOL",
            ),
        ];
        studio.runtime.task.set_calls(vec![
            task::Call {
                program: "Logic".into(),
                instance: "First".into(),
            },
            task::Call {
                program: "Logic".into(),
                instance: "Second".into(),
            },
        ]);
        studio.active = Tab::Tasks;
        let source = studio.configured_build_source().unwrap();
        assert_eq!(source.matches("PROGRAM Logic\n").count(), 1);
        assert!(!source.contains("OtherDevice"));
        assert!(
            source.find("PROGRAM First WITH").unwrap()
                < source.find("PROGRAM Second WITH").unwrap()
        );
        studio.runtime.task.calls.swap(0, 1);
        let reordered = studio.configured_build_source().unwrap();
        assert!(
            reordered.find("PROGRAM Second WITH").unwrap()
                < reordered.find("PROGRAM First WITH").unwrap()
        );
        studio.runtime.task.calls[1].program = "Missing".into();
        assert!(studio
            .configured_build_source()
            .unwrap_err()
            .contains("Missing"));
        // A second task: its own TASK line, its call WITH it, and in priority order.
        studio.runtime.task.calls[1].program = "Logic".into();
        let fast = studio.runtime.task.add_task().unwrap();
        let mut task = studio.runtime.task.task(fast).unwrap();
        task.name = "Fast".into();
        task.interval_ms = 10;
        task.priority = 0;
        task.calls = vec![task::Call { program: "Logic".into(), instance: "Third".into() }];
        studio.runtime.task.set_task(fast, task);
        studio.runtime.task.priority = 3;
        let source = studio.configured_build_source().unwrap();
        assert_eq!(source.matches("PROGRAM Logic
").count(), 1);
        assert!(source.contains("PROGRAM Third WITH Fast : Logic;"), "{source}");
        assert!(source.find("TASK Fast(INTERVAL := T#10ms, PRIORITY := 0);").unwrap() < source.find("PRIORITY := 3);").unwrap());
    }

    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run alone"]
    fn multiple_bound_instances_compile_with_ordered_scheduler_and_watch_paths() {
        let root = std::env::var("PROCERION_TEST_ROOT").expect("project root required");
        std::env::set_current_dir(root).unwrap();
        let mut studio = Studio::new();
        let mut logic = objects::Object::new(
            None,
            "Logic".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        logic.source =
            "PROGRAM Logic\nVAR Counter:INT; END_VAR\nCounter:=Counter+1;\nEND_PROGRAM".into();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.fbd.document.networks[0].graph = fbd::Graph::default();
        studio.objects = vec![logic, diagram];
        studio.runtime.task.set_calls(vec![
            task::Call {
                program: "Logic".into(),
                instance: "First".into(),
            },
            task::Call {
                program: "Diagram".into(),
                instance: "Graph".into(),
            },
            task::Call {
                program: "Logic".into(),
                instance: "Second".into(),
            },
        ]);
        let artifact = build::compile_with_task(
            studio.configured_build_source().unwrap(),
            studio.runtime.task.clone(),
        )
        .unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.path == "FIRST.COUNTER"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.path == "SECOND.COUNTER"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.path.starts_with("GRAPH.")));
        let build_root = std::path::Path::new(&artifact.zip).parent().unwrap();
        let generated = std::fs::read_dir(build_root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.is_dir()
                    && path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("build-")
            })
            .unwrap();
        let configuration =
            std::fs::read_to_string(generated.join("generated/configuration.cpp")).unwrap();
        for (index, instance) in ["FIRST", "GRAPH", "SECOND"].iter().enumerate() {
            assert!(
                configuration.contains(&format!("task_programs_storage[{index}] = &{instance};"))
            );
        }
    }

    #[test]
    #[ignore = "requires installed ST compiler, PROCERION_TEST_ROOT and PROCERION_CXX; run alone"]
    fn external_bool_bindings_execute_between_st_and_fbd_in_both_call_orders() {
        let root = std::env::var("PROCERION_TEST_ROOT").expect("project root required");
        std::env::var("PROCERION_CXX").expect("native C++ compiler required");
        std::env::set_current_dir(root).unwrap();
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        let scripts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
        for early in [false, true] {
            let mut calls = calls.clone();
            if early {
                calls.swap(1, 2);
            }
            studio.runtime.task.set_calls(calls);
            let artifact = build::compile_with_task(
                studio.configured_build_source().unwrap(),
                studio.runtime.task.clone(),
            )
            .unwrap();
            assert!(artifact
                .variables
                .iter()
                .any(|variable| variable.path == "LOGIC.N1_B3_LAMP"));
            let build_root = std::path::Path::new(&artifact.zip).parent().unwrap();
            let generated = std::fs::read_dir(build_root)
                .unwrap()
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| {
                    path.is_dir()
                        && path
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with("build-")
                })
                .unwrap()
                .join("generated");
            let mut command = std::process::Command::new("node");
            command
                .arg(scripts.join("run-native-check.mjs"))
                .arg(generated)
                .arg(scripts.join("task-fbd-native-harness.cpp"));
            if early {
                command.arg("early-reader");
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(result["scans"], 6);
            assert_eq!(result["mixed_fbd"], true);
            assert_eq!(result["early_reader"], early);
        }
    }

    #[test]
    fn saved_task_binding_selects_its_program_and_never_falls_back_to_another_device() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main VAR MainOnly:BOOL; END_VAR END_PROGRAM".into();
        let mut entry = objects::Object::new(
            None,
            "Logic".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        entry.source = "PROGRAM Logic VAR BoundOnly:BOOL; END_VAR END_PROGRAM".into();
        let helper = objects::Object::new(
            None,
            "Helper".into(),
            objects::Kind::Function,
            objects::Language::St,
            "BOOL",
        );
        studio.objects = vec![entry, helper];
        studio.runtime.task.program = Some("Logic".into());
        studio.active = Tab::Main;
        let built = studio.configured_build_source().unwrap();
        assert!(built.contains("BoundOnly"));
        assert!(built.contains("FUNCTION Helper"));
        assert!(!built.contains("MainOnly"));
        studio.objects.swap(0, 1);
        assert!(matches!(studio.task_entry().unwrap(), Some(Tab::Object(1))));
        studio.objects[1].owner = Some(99);
        assert!(studio
            .configured_build_source()
            .unwrap_err()
            .contains("missing"));
        studio.objects[1].owner = None;
        studio.objects[1].name = "Renamed".into();
        assert!(studio.configured_build_source().is_err());
        studio.runtime.task.program = None;
        assert!(studio
            .configured_build_source()
            .unwrap()
            .contains("MainOnly"));
        studio.runtime.task.program = Some("@main".into());
        studio.active = Tab::Tasks;
        assert!(studio
            .configured_build_source()
            .unwrap()
            .contains("MainOnly"));
        studio.source.clear();
        assert!(studio
            .configured_build_source()
            .unwrap_err()
            .contains("empty Main"));
    }

    #[test]
    fn dynamic_pt_requires_separate_runtime_opt_in_for_active_and_task_builds() {
        for kind in [crate::fbd::BlockKind::Ton,crate::fbd::BlockKind::Tof,crate::fbd::BlockKind::Tp] {for allowed in [false,true] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();package.devices[0].editor.fbd_dynamic_timer_pt=if allowed {vec![kind.id().into()]}else{vec![]};
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);let mut studio=Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();
            let index=studio.objects.len();let mut object=objects::Object::new(studio.active_device,"DynamicTimer".into(),objects::Kind::Program,objects::Language::Fbd,"BOOL");object.declarations="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR".into();object.fbd.document=crate::fbd_compile::dynamic_timer_fixture(kind);studio.objects.push(object);studio.active=Tab::Object(index);
            let active=studio.active_build_source();if allowed {assert!(active.is_ok());}else{assert!(active.unwrap_err().contains("does not support dynamic FBD"));}
            studio.current_runtime_mut().task.program=Some("DynamicTimer".into());studio.active=Tab::Tasks;let configured=studio.configured_build_source();if allowed {assert!(configured.is_ok());}else{assert!(configured.unwrap_err().contains("does not support dynamic FBD"));}
        }}
    }
    #[test]
    fn ctud_fbd_target_gate_applies_to_active_and_task_builds() {
        for allowed in [false,true] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
            package.devices[0].editor.fbd_blocks.retain(|kind|kind!="ctud");if allowed {package.devices[0].editor.fbd_blocks.push("ctud".into());}
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
            let mut studio=Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();
            let index=studio.objects.len();let mut object=objects::Object::new(studio.active_device,"UpDown".into(),objects::Kind::Program,objects::Language::Fbd,"BOOL");
            object.declarations="VAR Up,Down,Reset,Load,Upper,Lower:BOOL; Count,Limit:INT; END_VAR".into();object.fbd.document=crate::fbd_compile::ctud_fixture(true);
            studio.objects.push(object);studio.active=Tab::Object(index);
            let active=studio.active_build_source();if allowed {assert!(active.unwrap().contains("CTUD"));}else{assert!(active.unwrap_err().contains("does not support FBD block CTUD"));}
            studio.current_runtime_mut().task.program=Some("UpDown".into());studio.active=Tab::Tasks;
            let configured=studio.configured_build_source();if allowed {assert!(configured.unwrap().contains("CTUD"));}else{assert!(configured.unwrap_err().contains("does not support FBD block CTUD"));}
        }
    }
    #[test]
    fn ld_target_block_gate_applies_to_active_and_task_builds() {
        for allowed in [false,true] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
            package.devices[0].editor.ld_blocks=Some(if allowed {vec!["ctud".into()]}else{vec![]});
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
            let mut studio=Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();
            let index=studio.objects.len();let mut object=objects::Object::new(studio.active_device,"UpDown".into(),objects::Kind::Program,objects::Language::Ld,"BOOL");
            object.declarations="VAR Enable,Down,Right,Load,Lamp:BOOL; Count:INT; END_VAR".into();object.ladder.schema_version=7;
            object.ladder.rungs[0].counter=Some(crate::ladder::Counter {kind:crate::ladder::CounterKind::Ctud,preset:2,control:"Right".into(),value:"Count".into(),down:"Down".into(),load:"Load".into(),lower_output:true});
            studio.objects.push(object);studio.active=Tab::Object(index);
            let active=studio.active_build_source();
            if allowed {assert!(active.unwrap().contains("CTUD"));}else{assert!(active.unwrap_err().contains("does not support LD counter CTUD"));}
            studio.current_runtime_mut().task.program=Some("UpDown".into());studio.active=Tab::Tasks;
            let configured=studio.configured_build_source();
            if allowed {assert!(configured.unwrap().contains("CTUD"));}else{assert!(configured.unwrap_err().contains("does not support LD counter CTUD"));}
        }
    }
    #[test]
    fn task_binding_builds_fbd_without_changing_the_active_editor() {
        let mut studio = Studio::new();
        studio.objects.push(objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        studio.objects[0].fbd.document.networks[0].graph = fbd::Graph::default();
        studio.runtime.task.program = Some("Diagram".into());
        studio.active = Tab::Tasks;
        let source = studio.configured_build_source().unwrap();
        assert!(source.contains("PROGRAM Diagram"));
        assert!(studio.active == Tab::Tasks);
        assert!(studio.task_or_active_program());
    }

    #[test]
    fn ctrl_i_uses_analyzed_cross_object_member_metadata_only_for_current_source() {
        let mut studio = Studio::new();
        studio.source =
            "PROGRAM Main\nVAR Motor:Drive; State:BOOL; END_VAR\nState:=Motor.Ready;\nEND_PROGRAM"
                .into();
        studio.active = Tab::Main;
        let mut block = objects::Object::new(
            None,
            "Drive".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        block.source =
            "FUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK".into();
        studio.objects = vec![block];
        studio.semantic.result_source = studio.analysis_source();
        studio.semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"DRIVE","kind":"functionBlock","scope":"GLOBAL","datatype":"functionBlock",
                "parameters":[{"name":"READY","datatype":"BOOL","direction":"VAR_OUTPUT",
                    "location":{"source":"Drive","object":0,"line":1,"column":33,"message":"Member declaration",
                        "code_line":"FUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK"}}],
                "location":{"source":"Drive","object":0,"line":1,"column":1,"message":"Declaration",
                    "code_line":"FUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK"}}]
        })).unwrap()));
        let cursor = studio.source.find("Motor.Ready").unwrap() + 8;
        studio.editor.info_request = Some(cursor);
        studio.semantic_info_requests();
        let info = studio.semantic_info.as_ref().unwrap();
        assert_eq!(info.symbol.name, "READY");
        assert_eq!(info.symbol.datatype, "BOOL");
        assert_eq!(info.symbol.signature, "VAR_OUTPUT");
        assert_eq!(info.symbol.location.source, "Drive");
        assert_eq!(info.symbol.member_location.as_ref().unwrap().column, 33);
        studio.active = Tab::Object(0);
        studio.objects[0].editor.references_request = Some(34);
        studio.semantic_info_requests();
        assert_eq!(studio.semantic_info.as_ref().unwrap().symbol.name, "READY");
        assert_eq!(studio.semantic_info.as_ref().unwrap().symbol.kind, "member");
        studio.active = Tab::Main;
        studio.editor.references_request = Some(cursor);
        studio.semantic_info_requests();
        assert_eq!(studio.semantic_info.as_ref().unwrap().symbol.kind, "member");
        studio.editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert!(studio.active == Tab::Object(0));
        assert!(studio.tabs.contains(&Tab::Object(0)));
        studio.active = Tab::Main;
        let report = studio.semantic.result.as_mut().unwrap().as_mut().unwrap();
        report.diagnostics.push(semantic::Finding {
            location: report.symbols[0].location.clone(),
            severity: "error".into(),
            suggestion: String::new(),
        });
        studio.editor.info_request = Some(cursor);
        studio.semantic_info_requests();
        assert!(studio.semantic_info.is_none());
        studio
            .semantic
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .diagnostics
            .clear();
        studio.source.push(' ');
        studio.editor.info_request = Some(cursor);
        studio.semantic_info_requests();
        assert!(studio.semantic_info.is_none());
    }

    #[test]
    fn inspector_reference_request_opens_results_and_rejects_changed_context() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR Flag:BOOL; END_VAR\nFlag:=TRUE;\nEND_PROGRAM".into();
        studio.active = Tab::Libraries;
        let report: semantic::Report = serde_json::from_value(serde_json::json!({
            "engine":"test", "diagnostics":[], "total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"MAIN","datatype":"BOOL",
                "location":{"source":"Main","object":null,"line":2,"column":5,
                    "message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"}}],
            "definitions":[{"name":"FLAG","object":null,"line":3,"column":1,"end_column":5,
                "target":{"source":"Main","object":null,"line":2,"column":5,
                    "message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"}}]
        }))
        .unwrap();
        let symbol = report.symbols[0].clone();
        studio.semantic.result_source = studio.analysis_source();
        studio.semantic.result = Some(Ok(report));
        studio.symbols.reference_request = Some(symbol.clone());
        studio.semantic_info_requests();
        let info = studio.semantic_info.as_ref().unwrap();
        assert_eq!(info.references.len(), 1);
        assert_eq!(info.references[0].line, 3);
        assert_eq!(info.references[0].code_line, "Flag:=TRUE;");
        assert!(studio.symbols.reference_request.is_none());
        studio.semantic_info = None;
        studio.source.push(' ');
        studio.symbols.reference_request = Some(symbol);
        studio.semantic_info_requests();
        assert!(studio.semantic_info.is_none());
    }

    #[test]
    fn semantic_f12_opens_dependency_tab_and_rejects_stale_analysis() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nShared:=TRUE;\nEND_PROGRAM".into();
        let mut gvl = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL Shared:BOOL; END_VAR".into();
        studio.objects = vec![gvl];
        studio.semantic.result_source = studio.analysis_source();
        studio.semantic.result=Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test","diagnostics":[],"total":0,
            "definitions":[{"object":null,"line":2,"column":1,"end_column":7,
                "target":{"source":"Globals","object":0,"line":1,"column":12,"message":"Declaration","code_line":"VAR_GLOBAL Shared:BOOL; END_VAR"}}]
        })).unwrap()));
        studio.active = Tab::Main;
        let cursor = studio.source.find("Shared").unwrap() + 3;
        studio.editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert!(studio.active == Tab::Object(0));
        assert!(studio.tabs.contains(&Tab::Object(0)));
        studio.active = Tab::Main;
        studio.source.push('\n');
        studio.editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert!(studio.active == Tab::Main);
    }

    #[test]
    fn analysis_keeps_entry_when_opening_dependency_and_detects_dependency_edits() {
        let mut studio = Studio::new();
        let mut entry = objects::Object::new(
            None,
            "Alpha".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        entry.source = "PROGRAM Alpha END_PROGRAM".into();
        let mut gvl = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL Enable:BOOL; END_VAR".into();
        studio.objects = vec![entry, gvl];
        studio.semantic_entry = Some(0);
        studio.active = Tab::Object(0);
        let checked = studio.analysis_source();
        assert!(checked.contains("PROGRAM Alpha"));
        assert!(!checked.contains("PROGRAM Main"));
        studio.active = Tab::Object(1);
        assert_eq!(studio.analysis_source(), checked);
        studio.objects[1].source.push('\n');
        assert_ne!(studio.analysis_source(), checked);
    }

    #[test]
    fn active_st_and_fbd_are_used_instead_of_main() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main END_PROGRAM".into();
        studio.objects.push(objects::Object::new(
            None,
            "Other".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        ));
        studio.active = Tab::Object(0);
        assert!(studio
            .active_build_source()
            .unwrap()
            .contains("PROGRAM Other"));
        assert!(!studio
            .active_build_source()
            .unwrap()
            .contains("PROGRAM Main"));
        studio.objects[0].language = objects::Language::Fbd;
        studio.objects[0].fbd.document.networks[0].graph = fbd::Graph::default();
        assert!(studio.active_build_source().unwrap().contains("NOT"));
        studio.objects[0].owner = Some(999);
        assert!(studio.active_build_source().is_err());
        studio.active = Tab::Libraries;
        assert!(!studio.active_is_program());
        // Outside an editor the build falls back to the device's Main.
        studio.objects[0].owner = studio.active_device;
        studio.source = "PROGRAM Main
VAR X : BOOL; END_VAR
X := TRUE;
END_PROGRAM
".into();
        for tab in [Tab::Libraries, Tab::Connection, Tab::ProjectInfo] {
            studio.active = tab;
            assert_eq!(studio.build_tab(), Some(Tab::Main));
            assert!(studio.active_build_source().unwrap().contains("PROGRAM Main"));
        }
        studio.source.clear();
        assert_eq!(studio.build_tab(), None);
    }
}
