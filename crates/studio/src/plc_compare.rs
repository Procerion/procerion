//! Compare with the PLC (Studio 0.999.331, runtime v0.88.0): each build for a runtime that keeps
//! a project copy carries the project text (gzip) in its package; «Sammenlign med PLS-en» fetches
//! the copy of the running program and shows the differences to the project in Studio now in
//! the comparison window of the versions.
use super::Studio;

impl Studio {
    /// The project text for the next build's package, only when the connected runtime keeps it
    /// (the project is serialized only then).
    pub(super) fn give_project_copy(&mut self) {
        if !self.current_runtime().takes_project_copy() {
            return;
        }
        let project = self.project_text().ok();
        self.current_runtime_mut().set_project_copy(project);
    }

    /// A build the runtime panel's own button asked for, with the project copy.
    pub(super) fn runtime_build_requests(&mut self) {
        if let Some(source) = self.current_runtime_mut().take_build_request() {
            self.give_project_copy();
            self.current_runtime_mut().build_source(source);
        }
    }

    /// Whether «Sammenlign med PLS-en» can be asked for, with the reason when not.
    pub(super) fn plc_compare_refusal(&self) -> Option<&'static str> {
        let runtime = self.current_runtime();
        if !runtime.connected() {
            return Some(crate::i18n::tr("Koble til PLS-en først."));
        }
        if !runtime.takes_project_copy() {
            return Some(crate::i18n::tr("Den tilkoblede runtimen har ingen prosjektkopi (Sammenlign med PLS-en krever runtime v0.88.0)."));
        }
        None
    }

    pub(super) fn compare_with_plc(&mut self) {
        if let Err(error) = self.current_runtime_mut().request_project_copy() {
            self.current_runtime_mut().set_message(error);
        }
    }

    /// The copy that came back: opens the comparison, or says why there is none.
    pub(super) fn plc_compare_tick(&mut self) {
        let Some(answer) = self.current_runtime_mut().take_project_copy() else {
            return;
        };
        let message = match answer {
            Err(error) => crate::i18n::format("Prosjektkopien kunne ikke hentes: {}", &[&error]),
            Ok(copy) => match copy.bytes {
                None => {
                    let built = self.current_runtime().last_build_program();
                    let same =
                        !copy.program.is_empty() && built.as_deref() == Some(copy.program.as_str());
                    if copy.program.is_empty() {
                        crate::i18n::tr("PLS-en har ikke noe program.").into()
                    } else if same {
                        crate::i18n::tr("PLS-en kjører det siste bygget fra Studio, men programmet ble lastet opp uten prosjektkopi. Last opp på nytt for å kunne sammenligne.").into()
                    } else {
                        crate::i18n::tr("PLS-en kjører et annet program enn det siste bygget i Studio, og det ble lastet opp uten prosjektkopi (fra en eldre Studio). Last opp fra denne Studio for å kunne sammenligne.").into()
                    }
                }
                Some(bytes) => {
                    match crate::build::gunzip(&bytes, plc_studio::visu_project::MAX_PROJECT_BYTES)
                    {
                        Err(error) => crate::i18n::format(
                            "Prosjektkopien fra PLS-en kunne ikke leses: {}",
                            &[&error],
                        ),
                        Ok(plc) => match self.project_text() {
                            Err(error) => error,
                            Ok(now) => {
                                let same = plc == now;
                                let path = self.project_path.clone();
                                self.project_git.compare_with_plc(
                                    path.as_deref(),
                                    plc,
                                    now,
                                    copy.program,
                                );
                                if same {
                                    crate::i18n::tr(
                                        "Prosjektet på PLS-en er det samme som i Studio.",
                                    )
                                    .into()
                                } else {
                                    crate::i18n::tr("Sammenligningen med PLS-en er åpnet.").into()
                                }
                            }
                        },
                    }
                }
            },
        };
        self.current_runtime_mut().set_message(message);
        self.message_tab = 1;
        self.show_messages = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::project_copy::ProjectCopy;

    fn snapshot(project_copy: bool) -> plc_runtime_client::Snapshot {
        plc_runtime_client::Snapshot::new(
            "procerion-runtime 0.88.0",
            plc_runtime_client::RunState::Running,
            plc_runtime_client::Capabilities {
                status: true,
                deploy: true,
                project_copy,
                ..Default::default()
            },
        )
    }

    /// The copy from the PLC opens the comparison with Studio's project now; a program without a
    /// copy, or a runtime without the capability, says why instead.
    #[test]
    fn the_copy_from_the_plc_is_compared_with_the_project_now() {
        let mut studio = Studio::new();
        studio.source =
            "PROGRAM Main\nVAR\n    Count : INT;\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n"
                .into();
        let on_plc = studio.project_text().unwrap();
        studio.source = studio.source.replace("Count + 1", "Count + 2");
        // A build gives the project text only to a runtime that keeps it.
        studio.runtime.answer_project_copy_for_test(
            snapshot(false),
            Ok(ProjectCopy {
                program: String::new(),
                bytes: None,
            }),
        );
        studio.runtime.take_project_copy();
        studio.give_project_copy();
        assert!(studio.runtime.project_copy_for_test().is_none());
        assert!(studio.plc_compare_refusal().is_some());
        let copy = ProjectCopy {
            program: "0123456789abcdef".into(),
            bytes: Some(crate::build::gzip(on_plc.as_bytes()).unwrap()),
        };
        studio
            .runtime
            .answer_project_copy_for_test(snapshot(true), Ok(copy));
        studio.give_project_copy();
        assert_eq!(
            studio.runtime.project_copy_for_test(),
            Some(studio.project_text().unwrap().as_str())
        );
        studio.plc_compare_tick();
        let (versions, sources) = studio.project_git.wait_comparison_for_test().unwrap();
        assert_eq!(versions.0, "PLC · program 0123456789ab");
        assert_eq!(sources, 1, "Main changed");
        // Without a copy.
        studio.runtime.answer_project_copy_for_test(
            snapshot(true),
            Ok(ProjectCopy {
                program: "old".into(),
                bytes: None,
            }),
        );
        studio.plc_compare_tick();
        assert_eq!(
            studio.runtime.message_for_test(),
            crate::i18n::tr("PLS-en kjører et annet program enn det siste bygget i Studio, og det ble lastet opp uten prosjektkopi (fra en eldre Studio). Last opp fra denne Studio for å kunne sammenligne.")
        );
        assert!(studio.project_git.wait_comparison_for_test().is_err());
    }

    #[test]
    fn a_gzip_copy_comes_back_as_its_text_within_the_limit() {
        let text = "schema_version = 17\n".repeat(1000);
        let packed = crate::build::gzip(text.as_bytes()).unwrap();
        assert!(packed.len() < text.len() / 10);
        assert_eq!(crate::build::gunzip(&packed, 1 << 20).unwrap(), text);
        assert!(
            crate::build::gunzip(&packed, 100).is_err(),
            "larger than the limit"
        );
        assert!(crate::build::gunzip(b"not gzip", 1 << 20).is_err());
    }
}
