//! Project function blocks in FBD: the interface data is in procerion-codegen (MIT); the
//! analysis with the language service is here.
use super::*;
pub use procerion_codegen::user_fb::*;

/// The interface of a project function block, from the language service's symbol.
pub(crate) fn definition_from_symbol(symbol: &semantic::Symbol, object: &objects::Object) -> Result<Definition, String> {
    // The language service names inline arrays `__INLINE_ARRAY_BYTE`, without bounds;
    // the FB's own declarations have the whole type.
    // An SFC block has its interface in the declarations only; its ST source is unused.
    let declared = declared_types(&if object.language == objects::Language::Sfc {
        object.declarations.clone()
    } else {
        format!("{}\n{}", object.declarations, object.source)
    });
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut bound = Vec::new();
    for parameter in &symbol.parameters {
        let direction = match parameter.direction.as_str() {
            "VAR_INPUT" => Direction::Input,
            "VAR_OUTPUT" => Direction::Output,
            "VAR_IN_OUT" => Direction::InOut,
            other => return Err(crate::i18n::format("{}: {} is not supported in project FB diagrams.", &[&parameter.name, other])),
        };
        // Wires carry the FBD signal types; everything else, and VAR_IN_OUT, is bound to
        // a declared variable.
        match fbd_types::SignalType::parse(&parameter.datatype) {
            Some(kind) if direction != Direction::InOut => {
                let port = Port {
                    name: parameter.name.clone(),
                    kind,
                };
                if direction == Direction::Input {
                    inputs.push(port);
                } else {
                    outputs.push(port);
                }
            }
            _ if parameter.datatype.trim().is_empty() => {
                return Err(crate::i18n::format("{}: the port has no type.", &[&parameter.name.to_string()]));
            }
            _ => {
                let datatype = if parameter.datatype.trim().to_ascii_uppercase().starts_with("__INLINE_") {
                    declared
                        .get(&parameter.name.to_ascii_uppercase())
                        .cloned()
                        .ok_or_else(|| crate::i18n::format("{}: the declaration of the array port was not found.", &[&parameter.name.to_string()]))?
                } else {
                    parameter.datatype.clone()
                };
                bound.push(BoundPort {
                    name: parameter.name.clone(),
                    datatype: type_key(&datatype),
                    direction,
                })
            }
        }
    }
    if outputs.is_empty() {
        return Err(crate::i18n::tr("Project FB requires at least one VAR_OUTPUT.").into());
    }
    let definition = Definition {
        object_name: object.name.clone(),
        type_name: symbol.name.clone(),
        inputs,
        output: outputs.remove(0),
        additional_outputs: outputs,
        bound,
    };
    definition.validate()?;
    Ok(definition)
}

#[derive(Default)]
pub(super) struct Catalog {
    pub client: semantic::Client,
    pub owner: Option<u64>,
}
impl Studio {
    pub(super) fn project_fb_source(&self) -> String {
        source_bundle::assemble_entries(
            &[(
                "Project block index".into(),
                None,
                "PROGRAM __ProcerionPalette END_PROGRAM".into(),
            )],
            self.active_device,
            &self.objects,
        )
    }
    pub(super) fn project_fb_definitions(&self) -> (Vec<Definition>, String) {
        if self.project_fbs.owner != self.active_device
            || self.project_fbs.client.result_source != self.project_fb_source()
        {
            return (
                vec![],
                i18n::tr("Oppdater prosjektblokker for å analysere ST-grensesnittene.").into(),
            );
        }
        let Some(Ok(report)) = &self.project_fbs.client.result else {
            return (vec![], "Project block analysis is unavailable.".into());
        };
        if let Some(error) = report
            .diagnostics
            .iter()
            .find(|issue| issue.severity == "error")
        {
            return (
                vec![],
                format!(
                    "{}:{}: {}",
                    error.location.source, error.location.line, error.location.message
                ),
            );
        }
        let mut definitions = Vec::new();
        let mut messages = Vec::new();
        for symbol in report
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == "functionBlock" && !symbol.external)
        {
            let Some(object) = symbol
                .location
                .object
                .and_then(|index| self.objects.get(index))
                .filter(|object| {
                    object.owner == self.active_device
                        && object.kind == objects::Kind::FunctionBlock
                        && matches!(object.language, objects::Language::St | objects::Language::Sfc)
                        && object.name == symbol.location.source
                })
            else {
                continue;
            };
            match definition_from_symbol(symbol, object) {
                Ok(definition) => definitions.push(definition),
                Err(error) => messages.push(format!("{}: {error}", object.name)),
            }
        }
        (definitions, messages.join("\n"))
    }
    pub(super) fn update_project_fbs(&mut self, ctx: &egui::Context) {
        self.project_fbs.client.poll();
        let mut requested = false;
        let mut open = None;
        for object in &mut self.objects {
            if object.owner == self.active_device {
                requested |= std::mem::take(&mut object.fbd.refresh_project_blocks);
                if let Some(name) = object.fbd.take_project_source_request() {
                    open = Some(name);
                }
            }
        }
        // Embedded library sources are already locked, and saved FBD diagrams may already hold
        // project blocks (a project from a template, 0.999.209): resolve their interfaces on
        // open/target change so they do not require a manual refresh before a build.
        if !self.project_fbs.client.busy
            && self.objects.iter().any(|o| {
                o.owner == self.active_device && (o.library.is_some() || uses_project_blocks(o))
            })
        {
            requested |= self.project_fbs.owner != self.active_device
                || self.project_fbs.client.source != self.project_fb_source();
        }
        if requested && !self.project_fbs.client.busy {
            self.project_fbs.owner = self.active_device;
            self.project_fbs
                .client
                .request(self.project_fb_source(), ctx);
        }
        let (definitions, message) = self.project_fb_definitions();
        for object in &mut self.objects {
            object.fbd.project_blocks = if object.owner == self.active_device {
                definitions.clone()
            } else {
                vec![]
            };
            object.fbd.project_block_message = message.clone();
            object.fbd.project_blocks_busy = self.project_fbs.client.busy;
        }
        if let Some(name) = open {
            if let Some(index) = self.objects.iter().position(|object| {
                object.owner == self.active_device
                    && object.name == name
                    && object.kind == objects::Kind::FunctionBlock
            }) {
                self.open(Tab::Object(index));
            }
        }
    }
    pub(super) fn validate_project_fbs(&self, document: &networks::Document) -> Result<(), String> {
        let (definitions, _) = self.project_fb_definitions();
        match interface_findings(document, &definitions)
            .into_iter()
            .next()
        {
            Some(finding) => Err(finding.message),
            None => Ok(()),
        }
    }
}

/// An FBD diagram with a project block placed in it.
fn uses_project_blocks(object: &objects::Object) -> bool {
    object.language == objects::Language::Fbd
        && object.fbd.document.networks.iter().any(|network| {
            network.graph.blocks.iter().any(|block| block.kind == fbd::BlockKind::UserFb)
        })
}

pub(super) fn interface_findings(
    document: &networks::Document,
    definitions: &[Definition],
) -> Vec<crate::fbd_compile::BlockFinding> {
    document.networks.iter().filter(|network|network.enabled).flat_map(|network|network.graph.blocks.iter().filter(|block|block.kind==fbd::BlockKind::UserFb).filter_map(move |block| {
        let valid=block.user_fb.as_ref().is_some_and(|definition|definitions.contains(definition));
        (!valid).then(||crate::fbd_compile::BlockFinding {network:network.id,block:block.id,message:crate::i18n::format("{}: refresh Project blocks. The ST interface is missing, changed or not analyzed. Select an affected instance and use Update interface after refreshing Project blocks.", &[&block.name.to_string()])})
    })).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn definition() -> Definition {
        Definition {
            object_name: "Accumulator".into(),
            type_name: "ACCUMULATOR".into(),
            inputs: vec![
                Port {
                    name: "ENABLE".into(),
                    kind: fbd_types::SignalType::Bool,
                },
                Port {
                    name: "STEP".into(),
                    kind: fbd_types::SignalType::Int,
                },
            ],
            additional_outputs: vec![],
            bound: vec![],
            output: Port {
                name: "TOTAL".into(),
                kind: fbd_types::SignalType::Int,
            },
        }
    }
    fn diagram(definition: &Definition) -> networks::Document {
        let mut document = networks::Document::default();
        let template = fbd::Graph::default().blocks.remove(0);
        let graph = &mut document.networks[0].graph;
        graph.blocks.clear();
        graph.wires.clear();
        for (id, kind, name, signal, value) in [
            (
                1,
                fbd::BlockKind::Input,
                "Enable",
                fbd_types::SignalType::Bool,
                0,
            ),
            (
                2,
                fbd::BlockKind::Input,
                "StepOne",
                fbd_types::SignalType::Int,
                1,
            ),
            (
                3,
                fbd::BlockKind::UserFb,
                "First",
                fbd_types::SignalType::Bool,
                0,
            ),
            (
                4,
                fbd::BlockKind::UserFb,
                "Second",
                fbd_types::SignalType::Bool,
                0,
            ),
            (
                5,
                fbd::BlockKind::Input,
                "StepTwo",
                fbd_types::SignalType::Int,
                2,
            ),
            (
                6,
                fbd::BlockKind::Output,
                "FirstResult",
                fbd_types::SignalType::Int,
                0,
            ),
            (
                7,
                fbd::BlockKind::Output,
                "SecondResult",
                fbd_types::SignalType::Int,
                0,
            ),
        ] {
            let mut block = template.clone();
            block.id = id;
            block.kind = kind;
            block.name = name.into();
            block.signal_type = signal;
            block.int_value = value;
            block.value = true;
            block.x = (id % 4) as f32 * 240.;
            block.y = (id / 4) as f32 * 220. + 40.;
            if kind == fbd::BlockKind::UserFb {
                block.user_fb = Some(definition.clone());
            }
            if kind == fbd::BlockKind::Output {
                block.binding = name.into();
            }
            graph.blocks.push(block);
        }
        for (from, to, pin) in [
            (1, 3, 0),
            (2, 3, 1),
            (1, 4, 0),
            (5, 4, 1),
            (3, 6, 0),
            (4, 7, 0),
        ] {
            graph
                .connect(fbd::Wire {
                    from_pin: 0,
                    from,
                    to,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn project_fb_interfaces_roundtrip_and_generate_independent_named_calls() {
        let example: networks::Document = toml::from_str(include_str!(
            "../../../examples/fbd/project-fb-instances.toml"
        ))
        .unwrap();
        example.validate().unwrap();
        assert!(example.networks[0]
            .graph
            .blocks
            .iter()
            .filter(|block| block.kind == fbd::BlockKind::UserFb)
            .all(|block| block.user_fb.as_ref() == Some(&definition())));
        let document = diagram(&definition());
        document.validate().unwrap();
        let text = toml::to_string(&document).unwrap();
        let restored: networks::Document = toml::from_str(&text).unwrap();
        assert_eq!(document, restored);
        let source = fbd_compile::with_declarations(
            &restored,
            "Instances",
            "VAR FirstResult, SecondResult : INT; END_VAR",
        )
        .unwrap();
        assert!(source.contains("N1_B3_First_Instance : ACCUMULATOR;"));
        assert!(source.contains("N1_B4_Second_Instance : ACCUMULATOR;"));
        assert!(
            source.contains("N1_B3_First_Instance(ENABLE := N1_B1_Enable, STEP := N1_B2_StepOne);")
        );
        assert!(source.contains("N1_B4_Second_Instance.TOTAL"));
        let mut invalid = definition();
        invalid.inputs[0].kind = fbd_types::SignalType::Real;
        invalid.validate().unwrap();
        invalid.inputs[0].name = invalid.output.name.clone();
        assert!(invalid.validate().is_err());
    }
    pub(crate) const PUMP_SOURCE: &str = "FUNCTION_BLOCK FB_PumpControl
VAR_INPUT Enable : BOOL; Pressure : REAL; Setpoint : REAL; END_VAR
VAR_OUTPUT PumpRunning : BOOL; Alarm : BOOL; END_VAR
VAR StartDelay : TON; END_VAR
PumpRunning := Enable AND (Pressure < Setpoint);
Alarm := Enable AND (Pressure > Setpoint);
END_FUNCTION_BLOCK";
    pub(crate) fn pump_definition() -> Definition {
        Definition {
            object_name: "FB_PumpControl".into(),
            type_name: "FB_PumpControl".into(),
            inputs: vec![
                Port {
                    name: "Enable".into(),
                    kind: fbd_types::SignalType::Bool,
                },
                Port {
                    name: "Pressure".into(),
                    kind: fbd_types::SignalType::Real,
                },
                Port {
                    name: "Setpoint".into(),
                    kind: fbd_types::SignalType::Real,
                },
            ],
            output: Port {
                name: "PumpRunning".into(),
                kind: fbd_types::SignalType::Bool,
            },
            additional_outputs: vec![Port {
                name: "Alarm".into(),
                kind: fbd_types::SignalType::Bool,
            }],
            bound: vec![],
        }
    }
    pub(crate) fn pump_diagram(definition: &Definition) -> networks::Document {
        let mut document = networks::Document::default();
        let template = fbd::Graph::default().blocks.remove(0);
        let graph = &mut document.networks[0].graph;
        graph.blocks.clear();
        graph.wires.clear();
        for (id, kind, name, signal, binding) in [
            (
                1,
                fbd::BlockKind::Input,
                "Enable",
                fbd_types::SignalType::Bool,
                "Enable",
            ),
            (
                2,
                fbd::BlockKind::Input,
                "Pressure",
                fbd_types::SignalType::Real,
                "Pressure",
            ),
            (
                3,
                fbd::BlockKind::Input,
                "Setpoint",
                fbd_types::SignalType::Real,
                "Setpoint",
            ),
            (
                4,
                fbd::BlockKind::UserFb,
                "Pump",
                fbd_types::SignalType::Bool,
                "",
            ),
            (
                5,
                fbd::BlockKind::Output,
                "Running",
                fbd_types::SignalType::Bool,
                "PumpRunning",
            ),
            (
                6,
                fbd::BlockKind::Output,
                "Alarm",
                fbd_types::SignalType::Bool,
                "Alarm",
            ),
        ] {
            let mut block = template.clone();
            block.id = id;
            block.kind = kind;
            block.name = name.into();
            block.signal_type = signal;
            block.binding = binding.into();
            block.x = if id <= 3 {
                48.
            } else if id == 4 {
                350.
            } else {
                700.
            };
            block.y = if id <= 3 {
                (id - 1) as f32 * 144.
            } else if id == 6 {
                180.
            } else {
                24.
            };
            block.user_fb = (kind == fbd::BlockKind::UserFb).then(|| definition.clone());
            graph.blocks.push(block);
        }
        for (from, from_pin, to, pin) in [
            (1, 0, 4, 0),
            (2, 0, 4, 1),
            (3, 0, 4, 2),
            (4, 0, 5, 0),
            (4, 1, 6, 0),
        ] {
            graph
                .connect(fbd::Wire {
                    from,
                    from_pin,
                    to,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn pump_real_inputs_two_outputs_roundtrip_types_feedback_and_independent_calls() {
        let definition = pump_definition();
        definition.validate().unwrap();
        let document = pump_diagram(&definition);
        document.validate().unwrap();
        let restored: networks::Document =
            toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
        let declarations = "VAR Enable,PumpRunning,Alarm:BOOL; Pressure,Setpoint:REAL; END_VAR";
        let source = fbd_compile::with_declarations(&restored, "PumpDemo", declarations).unwrap();
        assert_eq!(source.matches("N1_B4_Pump_Instance(Enable :=").count(), 1);
        assert!(source.contains("Pressure := N1_B2_Pressure, Setpoint := N1_B3_Setpoint"));
        assert!(source.contains("N1_B4_Pump := N1_B4_Pump_Instance.PumpRunning;"));
        assert!(source.contains("N1_B4_Pump_Out2 := N1_B4_Pump_Instance.Alarm;"));
        assert!(source.contains("N1_B6_Alarm := N1_B4_Pump_Out2;"));
        let mut feedback = restored.clone();
        feedback.networks[0]
            .graph
            .wires
            .last_mut()
            .unwrap()
            .feedback = true;
        let compiled = fbd_compile::with_declarations(&feedback, "PumpDemo", declarations).unwrap();
        assert!(compiled.contains("N1_Feedback_6_0 := N1_B4_Pump_Out2;"));
        let mut invalid = restored.clone();
        invalid.networks[0].graph.wires.last_mut().unwrap().from_pin = 2;
        assert!(invalid.validate().is_err());
        invalid = restored.clone();
        invalid.networks[0].graph.blocks[2].signal_type = fbd_types::SignalType::Int;
        assert!(invalid.validate().is_err());
    }
    /// FB_MPBUS as the language service reports it: inline arrays without bounds, which
    /// come from the object's declarations.
    fn mpbus_object() -> objects::Object {
        let mut object = objects::Object::new(None, "FB_MPBUS".into(), objects::Kind::FunctionBlock, objects::Language::St, "BOOL");
        object.source = "FUNCTION_BLOCK FB_MPBUS
VAR_IN_OUT
    Inputs : ARRAY[0..7] OF BYTE;
    Outputs : ARRAY [0..7] OF BYTE; (* process image *)
END_VAR
VAR_INPUT
    Enable : BOOL := FALSE;
    TxData : ARRAY[0..9] OF BYTE;
END_VAR
VAR_OUTPUT
    Ready : BOOL;
    RxData : ARRAY[0..9] OF BYTE;
END_VAR
END_FUNCTION_BLOCK
".into();
        object
    }
    /// FB_MPBUS's interface in short: VAR_IN_OUT arrays, an array input and an array output.
    fn mpbus_symbol() -> semantic::Symbol {
        let parameter = |name: &str, datatype: &str, direction: &str| {
            serde_json::json!({"name": name, "datatype": datatype, "direction": direction})
        };
        serde_json::from_value(serde_json::json!({
            "name": "FB_MPBUS", "kind": "functionBlock", "scope": "", "datatype": "FB_MPBUS",
            "parameters": [
                parameter("Inputs", "__INLINE_ARRAY_BYTE", "VAR_IN_OUT"),
                parameter("Outputs", "__INLINE_ARRAY_BYTE", "VAR_IN_OUT"),
                parameter("Enable", "BOOL", "VAR_INPUT"),
                parameter("TxData", "__INLINE_ARRAY_BYTE", "VAR_INPUT"),
                parameter("Ready", "BOOL", "VAR_OUTPUT"),
                parameter("RxData", "__INLINE_ARRAY_BYTE", "VAR_OUTPUT"),
            ],
            "location": {"source": "FB_MPBUS", "object": 0, "line": 1, "column": 1, "message": "", "code_line": ""},
        }))
        .unwrap()
    }

    #[test]
    fn arrays_and_in_out_become_variable_bound_ports() {
        let object = mpbus_object();
        let definition = definition_from_symbol(&mpbus_symbol(), &object).unwrap();
        assert_eq!(definition.inputs.len(), 1);
        assert_eq!(definition.output.name, "Ready");
        let bound: Vec<_> = definition
            .bound
            .iter()
            .map(|p| (p.name.as_str(), p.datatype.as_str(), p.direction))
            .collect();
        assert_eq!(
            bound,
            [
                ("Inputs", "ARRAY[0..7]OFBYTE", Direction::InOut),
                ("Outputs", "ARRAY[0..7]OFBYTE", Direction::InOut),
                ("TxData", "ARRAY[0..9]OFBYTE", Direction::Input),
                ("RxData", "ARRAY[0..9]OFBYTE", Direction::Output),
            ]
        );
        assert_eq!(type_text("ARRAY[0..7]OFBYTE"), "ARRAY[0..7] OF BYTE");
        assert_eq!(definition.required().count(), 2);

        // In a diagram: the bound ports become call arguments and assignments.
        let mut document = networks::Document::default();
        let mut block = fbd::Graph::default().blocks.remove(0);
        let graph = &mut document.networks[0].graph;
        graph.blocks.clear();
        graph.wires.clear();
        block.id = 1;
        block.kind = fbd::BlockKind::Input;
        block.name = "Enable".into();
        graph.blocks.push(block.clone());
        block.id = 2;
        block.kind = fbd::BlockKind::UserFb;
        block.name = "Damper".into();
        block.x = 300.;
        block.user_fb = Some(definition.clone());
        graph.blocks.push(block.clone());
        block.id = 3;
        block.kind = fbd::BlockKind::Output;
        block.name = "Ready".into();
        block.x = 600.;
        block.user_fb = None;
        graph.blocks.push(block);
        for (from, to) in [(1, 2), (2, 3)] {
            graph
                .connect(fbd::Wire { from, from_pin: 0, to, pin: 0, feedback: false, inverted: false })
                .unwrap();
        }
        let declarations = "VAR_EXTERNAL MpIn, MpOut : ARRAY[0..7] OF BYTE; END_VAR VAR Tx, Rx : ARRAY [0..9] OF BYTE; Small : ARRAY[0..3] OF BYTE; END_VAR";
        let missing = fbd_compile::with_declarations(&document, "Mp", declarations).unwrap_err();
        assert!(missing.contains("Inputs") && missing.contains("Module"), "{missing}");
        let bindings = &mut document.networks[0].graph.blocks[1].port_bindings;
        bindings.insert("Inputs".into(), "MpIn".into());
        bindings.insert("Outputs".into(), "Small".into());
        let wrong = fbd_compile::with_declarations(&document, "Mp", declarations).unwrap_err();
        assert!(wrong.contains("ARRAY[0..7] OF BYTE") && wrong.contains("Small"), "{wrong}");
        let bindings = &mut document.networks[0].graph.blocks[1].port_bindings;
        bindings.insert("Outputs".into(), "MpOut".into());
        bindings.insert("TxData".into(), "Tx".into());
        bindings.insert("RxData".into(), "Rx".into());
        let source = fbd_compile::with_declarations(&document, "Mp", declarations).unwrap();
        assert!(
            source.contains("_Damper_Instance(Enable := N1_B1_Enable, Inputs := MpIn, Outputs := MpOut, TxData := Tx);"),
            "{source}"
        );
        assert!(source.contains("Rx := N1_B2_Damper_Instance.RxData;"), "{source}");
        let restored: networks::Document =
            toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
    }

    #[test]
    fn a_module_as_port_declares_its_areas_and_feeds_inputs_and_outputs() {
        let object = mpbus_object();
        let definition = definition_from_symbol(&mpbus_symbol(), &object).unwrap();
        assert_eq!(definition.module_bytes(), Some((8, 8)));
        let port = |name: &str, model: &str, bytes: usize| crate::module_ports::Port {
            name: name.into(),
            model: model.into(),
            input: "%IB32".into(),
            output: "%QB4".into(),
            input_bytes: bytes,
            output_bytes: bytes,
            mapped: None,
        };
        let ports = [port("S8", "750-643", 8), port("R1_S2", "750-652", 24)];
        let mut document = networks::Document::default();
        let mut block = fbd::Graph::default().blocks.remove(0);
        block.id = 1;
        block.kind = fbd::BlockKind::UserFb;
        block.name = "Master".into();
        block.user_fb = Some(definition);
        block.set_pin_value(false, 0, "TRUE");
        block.module = "s8".into();
        let graph = &mut document.networks[0].graph;
        graph.blocks = vec![block.clone()];
        graph.wires.clear();
        let source = fbd_compile::with_ports(&document, "Mp", "", &ports).unwrap();
        assert!(
            source.contains("N1_B1_Master_In AT %IB32 : ARRAY[0..7] OF BYTE; (* S8 750-643 *)"),
            "{source}"
        );
        assert!(source.contains("N1_B1_Master_Out AT %QB4 : ARRAY[0..7] OF BYTE;"), "{source}");
        assert!(
            source.contains("N1_B1_Master_Instance(Enable := TRUE, Inputs := N1_B1_Master_In, Outputs := N1_B1_Master_Out);"),
            "{source}"
        );
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].module = "R1_S2".into();
        let size = fbd_compile::with_ports(&document, "Mp", "", &ports).unwrap_err();
        assert!(size.contains("R1_S2") && size.contains("24"), "{size}");
        document.networks[0].graph.blocks[0].module = "S9".into();
        assert!(fbd_compile::with_ports(&document, "Mp", "", &ports).unwrap_err().contains("S9"));
        // One master per module.
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].module = "S8".into();
        block.id = 2;
        block.y = 300.;
        graph.blocks.push(block);
        let twice = fbd_compile::with_ports(&document, "Mp", "", &ports).unwrap_err();
        assert!(twice.contains("S8"), "{twice}");
        // Inputs comes from the module, so a variable binding for it is refused.
        let graph = &mut document.networks[0].graph;
        graph.blocks.truncate(1);
        graph.blocks[0].port_bindings.insert("Inputs".into(), "MpIn".into());
        let bound = fbd_compile::with_ports(
            &document,
            "Mp",
            "VAR MpIn : ARRAY[0..7] OF BYTE; END_VAR",
            &ports,
        )
        .unwrap_err();
        assert!(bound.contains("Inputs"), "{bound}");
        let restored: networks::Document =
            toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
    }

    #[test]
    fn a_device_block_takes_the_master_block_on_its_master_port() {
        let parameter = |name: &str, datatype: &str, direction: &str| {
            serde_json::json!({"name": name, "datatype": datatype, "direction": direction})
        };
        let symbol = |name: &str, parameters: Vec<serde_json::Value>| -> semantic::Symbol {
            serde_json::from_value(serde_json::json!({
                "name": name, "kind": "functionBlock", "scope": "", "datatype": name,
                "parameters": parameters,
                "location": {"source": name, "object": 0, "line": 1, "column": 1, "message": "", "code_line": ""},
            }))
            .unwrap()
        };
        let object = |name: &str, source: &str| {
            let mut object = objects::Object::new(None, name.into(), objects::Kind::FunctionBlock, objects::Language::St, "BOOL");
            object.source = source.into();
            object
        };
        let master = definition_from_symbol(
            &symbol("FB_MPBUS_MASTER", vec![
                parameter("Inputs", "__INLINE_ARRAY_BYTE", "VAR_IN_OUT"),
                parameter("Outputs", "__INLINE_ARRAY_BYTE", "VAR_IN_OUT"),
                parameter("Enable", "BOOL", "VAR_INPUT"),
                parameter("Ready", "BOOL", "VAR_OUTPUT"),
            ]),
            &object("FB_MPBUS_MASTER", "FUNCTION_BLOCK FB_MPBUS_MASTER\nVAR_IN_OUT\n    Inputs : ARRAY[0..7] OF BYTE;\n    Outputs : ARRAY[0..7] OF BYTE;\nEND_VAR\nEND_FUNCTION_BLOCK\n"),
        )
        .unwrap();
        let vav = definition_from_symbol(
            &symbol("FB_MPBUS_VAV", vec![
                parameter("Master", "FB_MPBUS_MASTER", "VAR_IN_OUT"),
                parameter("Enable", "BOOL", "VAR_INPUT"),
                parameter("AirVolume", "REAL", "VAR_INPUT"),
                parameter("Ready", "BOOL", "VAR_OUTPUT"),
            ]),
            &object("FB_MPBUS_VAV", ""),
        )
        .unwrap();
        assert_eq!(vav.bound[0].datatype, "FB_MPBUS_MASTER");
        let port = crate::module_ports::Port {
            name: "S13".into(),
            model: "750-643".into(),
            input: "%IB32".into(),
            output: "%QB0".into(),
            input_bytes: 8,
            output_bytes: 8,
            mapped: None,
        };
        let mut document = networks::Document::default();
        let mut block = fbd::Graph::default().blocks.remove(0);
        block.kind = fbd::BlockKind::UserFb;
        block.id = 1;
        block.name = "Master".into();
        block.user_fb = Some(master);
        block.module = "S13".into();
        block.set_pin_value(false, 0, "TRUE");
        let mut device = block.clone();
        device.id = 2;
        device.name = "Box".into();
        device.y = 300.;
        device.module.clear();
        device.input_values.clear();
        device.user_fb = Some(vav);
        device.set_pin_value(false, 0, "TRUE");
        device.set_pin_value(false, 1, "50.0");
        let graph = &mut document.networks[0].graph;
        graph.blocks = vec![block, device];
        graph.wires.clear();
        let ports = [port];
        let missing = fbd_compile::with_ports(&document, "Air", "", &ports).unwrap_err();
        assert!(missing.contains("Master"), "{missing}");
        document.networks[0].graph.blocks[1].port_bindings.insert("Master".into(), "@1.1".into());
        let source = fbd_compile::with_ports(&document, "Air", "", &ports).unwrap();
        assert!(
            source.contains("N1_B2_Box_Instance(Enable := TRUE, AirVolume := 50.0, Master := N1_B1_Master_Instance);"),
            "{source}"
        );
        // A binding to a block that is gone, or to the device itself, is refused.
        document.networks[0].graph.blocks[1].port_bindings.insert("Master".into(), "@1.9".into());
        assert!(fbd_compile::with_ports(&document, "Air", "", &ports).is_err());
        document.networks[0].graph.blocks[1].port_bindings.insert("Master".into(), "@1.2".into());
        assert!(fbd_compile::with_ports(&document, "Air", "", &ports).is_err());
    }

    #[test]
    fn mpbus_library_0_4_0_reads_with_its_device_blocks() {
        let package = crate::library_repository::read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../libraries/wago-mpbus/0.4.0/library.toml"),
        )
        .unwrap();
        let names: Vec<_> = package.manifest.exports.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["FB_MPBUS_MASTER", "FB_MPBUS_VAV", "FB_MPBUS_CAV", "FB_MPBUS_DAMPER", "FB_MPBUS_COMMAND", "FB_MPBUS_ADDRESS", "FB_MPBUS"]
        );
        assert_eq!(package.manifest.version, "0.4.0");
    }

    #[test]
    fn constants_and_variables_on_pins_need_no_wires() {
        let parameter = |name: &str, datatype: &str, direction: &str| {
            serde_json::json!({"name": name, "datatype": datatype, "direction": direction})
        };
        let symbol: semantic::Symbol = serde_json::from_value(serde_json::json!({
            "name": "FB_Vav", "kind": "functionBlock", "scope": "", "datatype": "FB_Vav",
            "parameters": [
                parameter("Enable", "BOOL", "VAR_INPUT"),
                parameter("Address", "INT", "VAR_INPUT"),
                parameter("CycleTime", "TIME", "VAR_INPUT"),
                parameter("AirVolume", "REAL", "VAR_INPUT"),
                parameter("Reset", "BOOL", "VAR_INPUT"),
                parameter("Ready", "BOOL", "VAR_OUTPUT"),
                parameter("Position", "REAL", "VAR_OUTPUT"),
            ],
            "location": {"source": "FB_Vav", "object": 0, "line": 1, "column": 1, "message": "", "code_line": ""},
        }))
        .unwrap();
        let object = objects::Object::new(
            None,
            "FB_Vav".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        let definition = definition_from_symbol(&symbol, &object).unwrap();
        let mut document = networks::Document::default();
        let mut block = fbd::Graph::default().blocks.remove(0);
        block.id = 1;
        block.kind = fbd::BlockKind::UserFb;
        block.name = "Vav".into();
        block.user_fb = Some(definition);
        for (pin, text) in [(0, "true"), (1, "1"), (2, "T#3S"), (3, "Flow")] {
            block.set_pin_value(false, pin, text);
        }
        block.set_pin_value(true, 1, "Pos");
        let graph = &mut document.networks[0].graph;
        graph.blocks = vec![block];
        graph.wires.clear();
        let declarations = "VAR Flow, Pos : REAL; Count : INT; END_VAR";
        // A lone block with only pin values builds; Reset keeps the FB's initial value.
        let source = fbd_compile::with_declarations(&document, "Air", declarations).unwrap();
        assert!(
            source.contains("N1_B1_Vav_Instance(Enable := TRUE, Address := 1, CycleTime := T#3000ms, AirVolume := Flow);"),
            "{source}"
        );
        assert!(source.contains("Pos := N1_B1_Vav_Out2;"), "{source}");
        assert!(fbd_compile::block_findings(&document, declarations).is_empty());

        let block = &mut document.networks[0].graph.blocks[0];
        block.set_pin_value(false, 3, "Count");
        let wrong = fbd_compile::with_declarations(&document, "Air", declarations).unwrap_err();
        assert!(wrong.contains("AirVolume") && wrong.contains("INT"), "{wrong}");
        let findings = fbd_compile::block_findings(&document, declarations);
        assert!(findings.iter().any(|f| f.message.contains("AirVolume")));
        let block = &mut document.networks[0].graph.blocks[0];
        block.set_pin_value(false, 3, "");
        block.set_pin_value(true, 0, "Flow");
        let wrong = fbd_compile::with_declarations(&document, "Air", declarations).unwrap_err();
        assert!(wrong.contains("Ready"), "{wrong}");
        let block = &mut document.networks[0].graph.blocks[0];
        block.set_pin_value(true, 0, "");
        block.output_values.insert("Gone".into(), "Pos".into());
        let stale = fbd_compile::with_declarations(&document, "Air", declarations).unwrap_err();
        assert!(stale.contains("Gone"), "{stale}");
        document.networks[0].graph.blocks[0].output_values.remove("Gone");

        let restored: networks::Document =
            toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
    }

    #[test]
    fn an_sfc_function_block_is_a_project_block_for_fbd() {
        let mut studio = Studio::new();
        let mut block = objects::Object::new(studio.active_device, "Seq".into(), objects::Kind::FunctionBlock, objects::Language::Sfc, "BOOL");
        block.declarations = "VAR_INPUT\n    Go : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Busy : BOOL;\nEND_VAR".into();
        studio.objects = vec![block];
        let source = studio.project_fb_source();
        assert!(source.contains("FUNCTION_BLOCK Seq"), "the chart is in the analysed source: {source}");
        let parameter = |name: &str, direction: &str| serde_json::json!({"name": name, "datatype": "BOOL", "direction": direction});
        let report: semantic::Report = serde_json::from_value(serde_json::json!({
            "engine": "test", "diagnostics": [], "total": 0,
            "symbols": [{
                "name": "Seq", "kind": "functionBlock", "scope": "", "datatype": "Seq",
                "parameters": [parameter("Go", "VAR_INPUT"), parameter("Busy", "VAR_OUTPUT")],
                "location": {"source": "Seq", "object": 0, "line": 1, "column": 1, "message": "", "code_line": ""},
            }],
        }))
        .unwrap();
        studio.project_fbs.owner = studio.active_device;
        studio.project_fbs.client.result_source = source;
        studio.project_fbs.client.result = Some(Ok(report));
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        assert_eq!(definitions[0].type_name, "Seq");
        // The FBD program calls it like any project block, and the build carries the chart.
        let mut document = networks::Document::default();
        let mut instance = fbd::Graph::default().blocks.remove(0);
        instance.id = 1;
        instance.kind = fbd::BlockKind::UserFb;
        instance.name = "Unit".into();
        instance.user_fb = Some(definitions[0].clone());
        instance.set_pin_value(false, 0, "Start");
        instance.set_pin_value(true, 0, "Lamp");
        document.networks[0].graph.blocks = vec![instance];
        document.networks[0].graph.wires.clear();
        let program = fbd_compile::with_declarations(&document, "Line", "VAR Start, Lamp : BOOL; END_VAR").unwrap();
        assert!(program.contains("(Go := Start)"), "{program}");
        let bundle = source_bundle::assemble_entries(&[("Line".into(), None, program)], studio.active_device, &studio.objects);
        assert!(bundle.find("FUNCTION_BLOCK Seq").unwrap() < bundle.find("PROGRAM Line").unwrap());
    }

    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_pump_real_inputs_and_two_outputs() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        let mut fb = objects::Object::new(
            None,
            "FB_PumpControl".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        fb.source = PUMP_SOURCE.into();
        studio.objects.push(fb);
        studio.project_fbs.owner = None;
        studio
            .project_fbs
            .client
            .request(studio.project_fb_source(), &egui::Context::default());
        poll(&mut studio);
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        assert_eq!(definitions[0].outputs().count(), 2);
        assert_eq!(definitions[0].inputs[1].kind, fbd_types::SignalType::Real);
        let mut program = objects::Object::new(
            None,
            "PumpDemo".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        program.fbd.document = pump_diagram(&definitions[0]);
        program.declarations =
            "VAR Enable,PumpRunning,Alarm:BOOL; Pressure,Setpoint:REAL; END_VAR".into();
        studio.objects.push(program);
        studio.open(Tab::Object(1));
        let result = build::compile(studio.active_build_source().unwrap());
        if let Ok(path) = std::env::var("PROCERION_PUMP_PREVIEW") {
            std::fs::write(path, studio.project_text().unwrap()).unwrap();
        }
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.path.to_uppercase().ends_with(".ALARM")));
        println!("PUMP_MULTI_OUTPUT_PACKAGE={}", artifact.zip);
    }
    fn poll(studio: &mut Studio) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!studio.project_fbs.client.busy);
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_analyzed_fb_can_build_two_independent_fbd_instances() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut studio = Studio::new();
        let mut fb = objects::Object::new(
            None,
            "Accumulator".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        fb.source = include_str!("../../../examples/st/Accumulator.st").into();
        studio.objects = vec![fb];
        studio.project_fbs.owner = None;
        studio
            .project_fbs
            .client
            .request(studio.project_fb_source(), &egui::Context::default());
        poll(&mut studio);
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        assert_eq!(definitions[0], definition());
        let mut program = objects::Object::new(
            None,
            "Instances".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        program.fbd.document = diagram(&definitions[0]);
        program.declarations = "VAR FirstResult, SecondResult : INT; END_VAR".into();
        studio.objects.push(program);
        studio.open(Tab::Object(1));
        let source = studio.active_build_source().unwrap();
        let built = build::compile(source);
        studio.objects[0].source = studio.objects[0].source.replace("Step", "Increment");
        assert!(studio
            .active_build_source()
            .unwrap_err()
            .contains("refresh Project blocks"));
        studio
            .project_fbs
            .client
            .request(studio.project_fb_source(), &egui::Context::default());
        poll(&mut studio);
        assert_eq!(
            studio.project_fb_definitions().0[0].inputs[1].name,
            "INCREMENT"
        );
        assert!(studio.active_build_source().is_err());
        std::env::set_current_dir(previous).unwrap();
        let artifact = built.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".FIRSTRESULT")
            && variable.kind == "INT"));
        println!("USER_FB_PACKAGE={}", artifact.zip);
    }
}
