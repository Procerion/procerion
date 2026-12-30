//! Lower supported BOOL logic and INT I/O networks to deterministic ST.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use crate::{fbd::BlockKind, networks::Document};
use std::collections::{BTreeMap, BTreeSet};
pub fn output_signal(name: &str, pin: usize) -> String {
    if pin == 0 {
        name.into()
    } else {
        format!("{name}_Out{}", pin + 1)
    }
}

#[derive(Debug)]
pub struct BlockFinding {
    pub network: u64,
    pub block: u64,
    pub message: String,
}
pub fn missing_input(block: &crate::fbd::Block, pin: usize) -> String {
    procerion_i18n::format(
        "Mangler kobling på inngang {} ({})",
        &[
            &block.input_name(pin),
            block.input_type(pin).expect("Existing input port").name(),
        ],
    )
}
/// Problems with a block's pin values; `writers` collects the variables written so far.
fn pin_value_errors(
    block: &crate::fbd::Block,
    variables: &BTreeMap<String, String>,
    writers: &mut BTreeSet<String>,
) -> Vec<String> {
    let mut errors: Vec<String> = block
        .stale_pin_values()
        .into_iter()
        .map(|port| {
            procerion_i18n::format("Pinnen {} finnes ikke lenger; fjern verdien.", &[&port])
        })
        .collect();
    for pin in 0..block.inputs() {
        if let (Some(text), Some(kind)) = (block.input_value(pin), block.input_type(pin)) {
            if let Err(error) = crate::pin_values::input(kind, text, variables) {
                errors.push(format!("{}: {error}", block.input_name(pin)));
            }
        }
    }
    for pin in 0..block.outputs() {
        if let (Some(text), Some(kind)) = (block.output_value(pin), block.output_type_at(pin)) {
            match crate::pin_values::output(kind, text, variables) {
                Err(error) => errors.push(format!("{}: {error}", block.output_name_at(pin))),
                Ok(name) if !writers.insert(name.to_uppercase()) => errors.push(
                    procerion_i18n::format("Flere utganger skriver til '{}'", &[&name]),
                ),
                Ok(_) => {}
            }
        }
    }
    errors
}

/// Structural findings use stable IDs directly, never compiler error text.
pub fn block_findings(document: &Document, declarations: &str) -> Vec<BlockFinding> {
    if document.validate().is_err() {
        return Vec::new();
    }
    let variables = crate::declarations::variables(declarations)
        .ok()
        .map(crate::structures::with_members);
    let ports = crate::module_ports::active();
    let mut writers = BTreeSet::new();
    let mut findings = Vec::new();
    for network in document.networks.iter().filter(|network| network.enabled) {
        for block in &network.graph.blocks {
            let mut messages = Vec::new();
            if block.kind == BlockKind::Input && block.binding.is_empty() {
                if let Err(error) = block.constant_literal() {
                    messages.push(error);
                }
            }
            for pin in 0..block.inputs() {
                if !block.input_required(pin) {
                    continue;
                }
                if !network
                    .graph
                    .wires
                    .iter()
                    .any(|wire| wire.to == block.id && wire.pin == pin)
                {
                    messages.push(missing_input(block, pin));
                }
            }
            if let Some(variables) = &variables {
                messages.extend(pin_value_errors(block, variables, &mut writers));
            }
            if let Err(error) = module_port(block, &ports) {
                messages.push(error);
            }
            if !block.binding.is_empty() {
                if !matches!(block.kind, BlockKind::Input | BlockKind::Output) {
                    messages.push(
                        procerion_i18n::tr("Bare IN/OUT-blokker støtter variabelbindinger.").into(),
                    );
                } else if let Some(variables) = &variables {
                    if !variables.iter().any(|(name, kind)| {
                        name.eq_ignore_ascii_case(&block.binding)
                            && crate::fbd_types::SignalType::parse(kind) == block.binding_type()
                    }) {
                        messages.push(procerion_i18n::format(
                            "Binding '{}' må ha type {}.",
                            &[&block.binding, block.signal_type.name()],
                        ));
                    }
                }
                if block.kind == BlockKind::Output && !writers.insert(block.binding.to_uppercase())
                {
                    messages.push(procerion_i18n::format(
                        "Flere utganger skriver til '{}'",
                        &[&block.binding],
                    ));
                }
            }
            if block.kind == BlockKind::Execute {
                if let Err(error) = crate::execute::validate(&block.execute_code) {
                    messages.push(error);
                }
            }
            if block.delay_ms > 86_400_000 || block.preset > 32767 {
                messages.push(
                    procerion_i18n::tr("Timer- eller tellerverdi overskrider støttet område").into(),
                );
            }
            for message in messages {
                findings.push(BlockFinding {
                    network: network.id,
                    block: block.id,
                    message: format!("{} / {}: {message}", network.name, block.name),
                });
            }
        }
    }
    findings
}

#[doc(hidden)]
pub fn to_st(document: &Document, program: &str) -> Result<String, String> {
    with_declarations(document, program, "")
}
/// The block a port binding `@<network>.<block>` names, in an enabled network.
pub fn block_target<'a>(
    document: &'a Document,
    text: &str,
) -> Option<(u64, &'a crate::fbd::Block)> {
    let (network, block) = text.strip_prefix('@')?.split_once('.')?;
    let (network, block): (u64, u64) = (network.parse().ok()?, block.parse().ok()?);
    let owner = document.networks.iter().find(|n| n.id == network && n.enabled)?;
    owner
        .graph
        .blocks
        .iter()
        .find(|b| b.id == block && b.kind == BlockKind::UserFb)
        .map(|b| (network, b))
}

/// The ST expression for a port binding: the variable, or the instance of the named block.
fn binding_expression(document: &Document, text: &str) -> String {
    match block_target(document, text) {
        Some((network, block)) => format!("{}_Instance", block_signal_name(network, block)),
        None => text.to_owned(),
    }
}

/// The module a block names, checked against the device's modules and the FB's interface.
pub fn module_port<'a>(
    block: &crate::fbd::Block,
    ports: &'a [crate::module_ports::Port],
) -> Result<Option<&'a crate::module_ports::Port>, String> {
    let name = block.module.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let Some(definition) = &block.user_fb else {
        return Err(procerion_i18n::tr("Only project FBs take a module.").into());
    };
    let bytes = definition.module_bytes().ok_or_else(|| {
        procerion_i18n::format(
            "{} har ikke Inputs/Outputs som VAR_IN_OUT ARRAY OF BYTE og kan ikke ta en modul.",
            &[&definition.type_name],
        )
    })?;
    let port = crate::module_ports::find(ports, name).ok_or_else(|| {
        procerion_i18n::format(
            "Modulen {} finnes ikke i I/O-en til valgt enhet. Moduler på lokal K-bus heter S<spor>, moduler på en kobler R<kobler>_S<spor>.",
            &[name],
        )
    })?;
    if (port.input_bytes, port.output_bytes) != bytes {
        return Err(procerion_i18n::format(
            "Modulen {} ({}) har {}/{} byte, {} venter {}/{}.",
            &[
                &port.name,
                &port.model,
                &port.input_bytes.to_string(),
                &port.output_bytes.to_string(),
                &definition.type_name,
                &bytes.0.to_string(),
                &bytes.1.to_string(),
            ],
        ));
    }
    if let Some(bound) = crate::user_fb::Definition::MODULE_PORTS
        .iter()
        .find(|port| block.port_bindings.keys().any(|key| key.eq_ignore_ascii_case(port)))
    {
        return Err(procerion_i18n::format(
            "{} kommer fra modulen {}; fjern variabelbindingen.",
            &[bound, name],
        ));
    }
    Ok(Some(port))
}

pub fn with_declarations(
    document: &Document,
    program: &str,
    user_declarations: &str,
) -> Result<String, String> {
    with_ports(document, program, user_declarations, &crate::module_ports::active())
}

/// [`with_declarations`] with the device's modules given.
pub fn with_ports(
    document: &Document,
    program: &str,
    user_declarations: &str,
    ports: &[crate::module_ports::Port],
) -> Result<String, String> {
    let variables =
        crate::structures::with_members(crate::declarations::variables(user_declarations)?);
    let mut modules = BTreeSet::new();
    let mut writers = BTreeSet::new();
    for block in document
        .networks
        .iter()
        .filter(|n| n.enabled)
        .flat_map(|n| &n.graph.blocks)
        .filter(|b| !b.binding.is_empty())
    {
        if !matches!(block.kind, BlockKind::Input | BlockKind::Output) {
            return Err("Bare IN/OUT-blokker støtter variabelbindinger.".into());
        }
        if !variables.iter().any(|(name, kind)| {
            name.eq_ignore_ascii_case(&block.binding)
                && crate::fbd_types::SignalType::parse(kind) == block.binding_type()
        }) {
            return Err(procerion_i18n::format("Binding '{}' is not a declared {} variable.", &[&block.binding.to_string(), block.signal_type.name()]));
        }
        if block.kind == BlockKind::Output && !writers.insert(block.binding.to_uppercase()) {
            return Err(procerion_i18n::format("Multiple outputs write variable '{}'.", &[&block.binding.to_string()]));
        }
    }
    // A project FB's variable-bound ports: each binding names a declared variable of the
    // port's exact type, and VAR_IN_OUT must be bound.
    for (network, block) in document
        .networks
        .iter()
        .filter(|n| n.enabled)
        .flat_map(|n| n.graph.blocks.iter().map(move |b| (n, b)))
    {
        let Some(definition) = &block.user_fb else {
            if !block.port_bindings.is_empty() {
                return Err(procerion_i18n::format("{} / {}: only project FBs have bound ports.", &[&network.name.to_string(), &block.name.to_string()]));
            }
            continue;
        };
        for (port, variable) in &block.port_bindings {
            let Some(bound) = definition.bound.iter().find(|p| &p.name == port) else {
                return Err(procerion_i18n::format("{} / {}: {} is not a variable-bound port of {}.", &[&network.name.to_string(), &block.name.to_string(), &port.to_string(), &definition.type_name.to_string()]));
            };
            // A port that takes another block (a device block's Master).
            if variable.starts_with('@') {
                let target = block_target(document, variable).filter(|(_, other)| {
                    other.user_fb.as_ref().is_some_and(|d| crate::user_fb::type_key(&d.type_name) == bound.datatype)
                });
                if target.is_none() || bound.direction == crate::user_fb::Direction::Output {
                    return Err(format!(
                        "{} / {}: {}",
                        network.name,
                        block.name,
                        procerion_i18n::format(
                            "{} trenger en {}-blokk i dette programmet; den valgte blokken finnes ikke lenger.",
                            &[port, &crate::user_fb::type_text(&bound.datatype)]
                        )
                    ));
                }
                continue;
            }
            let declared = variables
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(variable))
                .map(|(_, kind)| crate::user_fb::type_key(kind));
            if declared.as_deref() != Some(bound.datatype.as_str()) {
                return Err(procerion_i18n::format("{} / {}: {} needs a declared variable of type {}; '{}' is not one.", &[&network.name.to_string(), &block.name.to_string(), &port.to_string(), &(crate::user_fb::type_text(&bound.datatype)).to_string(), &variable.to_string()]));
            }
        }
        let module = module_port(block, ports)
            .map_err(|error| format!("{} / {}: {error}", network.name, block.name))?;
        if let Some(port) = module {
            if !modules.insert(port.name.to_uppercase()) {
                return Err(format!(
                    "{} / {}: {}",
                    network.name,
                    block.name,
                    procerion_i18n::format(
                        "Modulen {} styres av to blokker. Én master per modul.",
                        &[&port.name]
                    )
                ));
            }
        }
        let from_module = |name: &str| {
            module.is_some()
                && crate::user_fb::Definition::MODULE_PORTS
                    .iter()
                    .any(|port| port.eq_ignore_ascii_case(name))
        };
        if let Some(missing) = definition
            .required()
            .find(|p| !block.port_bindings.contains_key(&p.name) && !from_module(&p.name))
        {
            // An FB that drives a module gets the module, not two separate bindings.
            if definition.module_bytes().is_some()
                && crate::user_fb::Definition::MODULE_PORTS
                    .iter()
                    .any(|port| port.eq_ignore_ascii_case(&missing.name))
            {
                return Err(format!(
                    "{} / {}: {}",
                    network.name,
                    block.name,
                    procerion_i18n::format(
                        "Velg modulen under «Module» i blokkens egenskaper (eller bind {} til en deklarert variabel).",
                        &[&missing.name]
                    )
                ));
            }
            return Err(procerion_i18n::format("{} / {}: bind {} ({}, {}) to a declared variable in the block's properties.", &[&network.name.to_string(), &block.name.to_string(), &missing.name.to_string(), missing.direction.keyword(), &(crate::user_fb::type_text(&missing.datatype)).to_string()]));
        }
    }
    // Pin values: each input value is a literal or declared variable of the pin's type, and
    // each output value a declared variable no other writer uses.
    for (network, block) in document
        .networks
        .iter()
        .filter(|n| n.enabled)
        .flat_map(|n| n.graph.blocks.iter().map(move |b| (n, b)))
    {
        if let Some(message) = pin_value_errors(block, &variables, &mut writers).first() {
            return Err(format!("{} / {}: {message}", network.name, block.name));
        }
    }
    crate::check_name(program)?;
    document.validate()?;
    let mut declarations = String::new();
    let mut body = String::new();
    let mut count = 0;
    let jumps = jumps(document)?;
    // (the network's place, where it starts in the body)
    let mut starts: Vec<(usize, usize)> = Vec::new();
    for (index, network) in document.networks.iter().enumerate() {
        if !network.enabled {
            continue;
        }
        starts.push((index, body.len()));
        let graph = &network.graph;
        let blocks: BTreeMap<_, _> = graph.blocks.iter().map(|b| (b.id, b)).collect();
        let names: BTreeMap<_, _> = blocks
            .iter()
            .map(|(&id, block)| (id, block_signal_name(network.id, block)))
            .collect();
        for (&id, block) in &blocks {
            if block.delay_ms > 86_400_000 || block.preset > 32767 {
                return Err(procerion_i18n::tr("Timer må være 0–86400000 ms og tellergrense 0–32767.").into());
            }
            if matches!(
                block.kind,
                BlockKind::Ton | BlockKind::Tof | BlockKind::Tp | BlockKind::Ctu | BlockKind::Ctd | BlockKind::Ctud
            ) {
                declarations.push_str(&format!(
                    "    {}_Instance : {};\n",
                    names[&id],
                    block.kind.label()
                ));
            }
            if let Some(definition) = &block.user_fb {
                declarations.push_str(&format!(
                    "    {}_Instance : {};\n",
                    names[&id], definition.type_name
                ));
                // The module's areas, located where the device view puts them.
                if let (Some(port), Some((input, output))) =
                    (module_port(block, ports)?, definition.module_bytes())
                {
                    declarations.push_str(&format!(
                        "    {name}_In AT {} : ARRAY[0..{}] OF BYTE; (* {} {} *)\n    {name}_Out AT {} : ARRAY[0..{}] OF BYTE;\n",
                        port.input,
                        input - 1,
                        port.name,
                        port.model,
                        port.output,
                        output - 1,
                        name = names[&id],
                    ));
                }
            }
            if let Some(definition) = &block.user_fb {
                for (pin, port) in definition.outputs().enumerate().skip(1) {
                    declarations.push_str(&format!(
                        "    {} : {} := {};\n",
                        output_signal(&names[&id], pin),
                        port.kind.name(),
                        port.kind.initial()
                    ));
                }
            }
            if let Some(eno) = block.eno_pin() {
                declarations.push_str(&format!("    {} : BOOL := FALSE;\n", output_signal(&names[&id], eno)));
            }
            if block.kind==BlockKind::Ctud {
                declarations.push_str(&format!("    {} : BOOL := FALSE;\n    {} : INT := 0;\n",output_signal(&names[&id],1),output_signal(&names[&id],2)));
            }
            if matches!(block.kind, BlockKind::Ctu | BlockKind::Ctd) {
                declarations.push_str(&format!(
                    "    {} : INT := 0;\n",
                    output_signal(&names[&id], 1)
                ));
            }
            if matches!(block.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp) {
                declarations.push_str(&format!(
                    "    {} : TIME := T#0ms;\n",
                    output_signal(&names[&id], 1)
                ));
            }
            count += 1;
            let output_type = block.output_type().unwrap_or(block.signal_type);
            let initial = if output_type.is_bool() {
                if block.kind == BlockKind::Input && block.value {
                    "TRUE".into()
                } else {
                    "FALSE".into()
                }
            } else if block.kind == BlockKind::Input && block.binding.is_empty() {
                block
                    .constant_literal()
                    .map_err(|error| format!("{} / {}: {error}", network.name, block.name))?
            } else {
                output_type.initial().into()
            };
            declarations.push_str(&format!(
                "    {} : {} := {};\n",
                names[&id],
                output_type.name(),
                initial
            ));
            if block.signal_type == crate::fbd_types::SignalType::Dint
                && matches!(block.kind, BlockKind::Add | BlockKind::Sub | BlockKind::Mul)
            {
                declarations.push_str(&format!("    {}_Wide : LINT := 0;\n", names[&id]));
            }
            if matches!(block.kind, BlockKind::Rising | BlockKind::Falling) {
                declarations.push_str(&format!("    {}_Previous : BOOL := FALSE;\n", names[&id]));
            }
        }
        let mut incoming: BTreeMap<_, _> = graph
            .wires
            .iter()
            .map(|w| {
                let name = if w.feedback {
                    format!("N{}_Feedback_{}_{}", network.id, w.to, w.pin)
                } else {
                    output_signal(&names[&w.from], w.from_pin)
                };
                if w.feedback {
                    let kind = blocks[&w.from].output_type_at(w.from_pin).unwrap();
                    declarations.push_str(&format!(
                        "    {name} : {} := {};\n",
                        kind.name(),
                        kind.initial()
                    ));
                }
                ((w.to, w.pin), name)
            })
            .collect();
        // A value written on an unwired input pin feeds it like a wire.
        for (&id, block) in &blocks {
            for pin in 0..block.inputs() {
                if let (Some(text), Some(kind), false) = (
                    block.input_value(pin),
                    block.input_type(pin),
                    incoming.contains_key(&(id, pin)),
                ) {
                    let value = crate::pin_values::input(kind, text, &variables)
                        .map_err(|error| format!("{} / {}: {error}", network.name, block.name))?;
                    incoming.insert((id, pin), value);
                }
            }
        }
        for (&id, block) in &blocks {
            for pin in 0..block.inputs() {
                if block.input_required(pin) && !incoming.contains_key(&(id, pin)) {
                    return Err(format!(
                        "{} / {}: {}",
                        network.name,
                        block.name,
                        missing_input(block, pin)
                    ));
                }
            }
        }
        body.push_str(&format!("(* Network {} *)\n", network.id));
        let mut done = BTreeSet::new();
        while done.len() < blocks.len() {
            let ready = blocks.iter().find(|(id, _)| {
                !done.contains(*id)
                    && graph
                        .wires
                        .iter()
                        .filter(|w| w.to == **id && !w.feedback)
                        .all(|w| done.contains(&w.from))
            });
            let Some((&id, block)) = ready else {
                return Err(procerion_i18n::tr("Tilbakekobling støttes ikke i FBD-bygg.").into());
            };
            let arg = |pin| {
                let name = &incoming[&(id, pin)];
                if graph
                    .wires
                    .iter()
                    .any(|w| w.to == id && w.pin == pin && w.inverted)
                {
                    format!("(NOT {name})")
                } else {
                    name.clone()
                }
            };
            // A block with EN runs inside IF EN THEN … END_IF (IEC 61131-3 table 18).
            let block_start = body.len();
            let expression = match block.kind {
                BlockKind::UserFb => {
                    let definition = block
                        .user_fb
                        .as_ref()
                        .ok_or(procerion_i18n::tr("Missing project FB interface."))?;
                    let bound = |direction: crate::user_fb::Direction| {
                        definition.bound.iter().filter(move |port| port.direction == direction).filter_map(|port| {
                            block.port_bindings.get(&port.name).map(|variable| (port, variable))
                        })
                    };
                    let arguments = definition
                        .inputs
                        .iter()
                        .enumerate()
                        // An input without wire or value keeps the FB's own initial value.
                        .filter(|(pin, _)| incoming.contains_key(&(id, *pin)))
                        .map(|(pin, port)| format!("{} := {}", port.name, arg(pin)))
                        .chain(
                            (!block.module.trim().is_empty())
                                .then(|| {
                                    let [input, output] = crate::user_fb::Definition::MODULE_PORTS;
                                    let name = &names[&id];
                                    [format!("{input} := {name}_In"), format!("{output} := {name}_Out")]
                                })
                                .into_iter()
                                .flatten(),
                        )
                        .chain(
                            bound(crate::user_fb::Direction::InOut)
                                .chain(bound(crate::user_fb::Direction::Input))
                                .map(|(port, variable)| {
                                    format!("{} := {}", port.name, binding_expression(document, variable))
                                }),
                        )
                        .collect::<Vec<_>>()
                        .join(", ");
                    body.push_str(&format!("{}_Instance({});\n", names[&id], arguments));
                    for (port, variable) in bound(crate::user_fb::Direction::Output) {
                        body.push_str(&format!("{variable} := {}_Instance.{};\n", names[&id], port.name));
                    }
                    for (pin, port) in definition.outputs().enumerate().skip(1) {
                        body.push_str(&format!(
                            "{} := {}_Instance.{};\n",
                            output_signal(&names[&id], pin),
                            names[&id],
                            port.name
                        ));
                    }
                    Some(format!(
                        "{}_Instance.{}",
                        names[&id], definition.output.name
                    ))
                }
                BlockKind::Execute => {
                    crate::execute::validate(&block.execute_code)
                        .map_err(|error| format!("{} / {}: {error}", network.name, block.name))?;
                    body.push_str(&format!(
                        "(* @procerion-execute {} {} begin *)\nIF {} THEN\n",
                        network.id,
                        block.id,
                        arg(0)
                    ));
                    body.push_str(&block.execute_code);
                    body.push_str(&format!(
                        "\nEND_IF;\n{} := {};\n(* @procerion-execute {} {} end *)\n",
                        names[&id],
                        arg(0),
                        network.id,
                        block.id
                    ));
                    None
                }
                BlockKind::BoolToInt => Some(format!("BOOL_TO_INT({})", arg(0))),
                BlockKind::IntToBool => Some(format!("{} <> 0", arg(0))),
                BlockKind::IntToReal => Some(format!("INT_TO_REAL({})", arg(0))),
                BlockKind::IntToDint => Some(format!("INT_TO_DINT({})", arg(0))),
                BlockKind::DintToReal => Some(format!("DINT_TO_REAL({})", arg(0))),
                BlockKind::RealToDint => {
                    // REAL is binary32: DINT_MAX rounds up to 2147483648.0.
                    // Reject that upper boundary before the compiler's integer cast.
                    body.push_str(&format!("IF ({} >= -2147483648.0) AND ({} < 2147483648.0) THEN\n    {} := REAL_TO_DINT({});\nELSE\n    {} := 0;\nEND_IF;\n",arg(0),arg(0),names[&id],arg(0),names[&id]));
                    None
                }
                BlockKind::DintToInt => {
                    body.push_str(&format!("IF ({} >= -32768) AND ({} <= 32767) THEN\n    {} := DINT_TO_INT({});\nELSE\n    {} := 0;\nEND_IF;\n",arg(0),arg(0),names[&id],arg(0),names[&id]));
                    None
                }
                BlockKind::RealToInt => {
                    // Check before conversion: compiler rounding must remain inside signed INT.
                    body.push_str(&format!("IF ({} > -32768.5) AND ({} < 32767.5) THEN\n    {} := REAL_TO_INT({});\nELSE\n    {} := 0;\nEND_IF;\n",arg(0),arg(0),names[&id],arg(0),names[&id]));
                    None
                }
                BlockKind::Eq => Some(format!("{} = {}", arg(0), arg(1))),
                BlockKind::Ne => Some(format!("{} <> {}", arg(0), arg(1))),
                BlockKind::Lt => Some(format!("{} < {}", arg(0), arg(1))),
                BlockKind::Le => Some(format!("{} <= {}", arg(0), arg(1))),
                BlockKind::Gt => Some(format!("{} > {}", arg(0), arg(1))),
                BlockKind::Ge => Some(format!("{} >= {}", arg(0), arg(1))),
                BlockKind::Add | BlockKind::Sub
                    if block.signal_type == crate::fbd_types::SignalType::Dint =>
                {
                    // At most 16 DINT operands: even their sum fits signed LINT.
                    let operator = if block.kind == BlockKind::Add {
                        " + "
                    } else {
                        " - "
                    };
                    let expression = (0..block.inputs())
                        .map(|pin| format!("DINT_TO_LINT({})", arg(pin)))
                        .collect::<Vec<_>>()
                        .join(operator);
                    let name = &names[&id];
                    body.push_str(&format!("{name}_Wide := {expression};\nIF ({name}_Wide >= -2147483648) AND ({name}_Wide <= 2147483647) THEN\n    {name} := LINT_TO_DINT({name}_Wide);\nELSE\n    {name} := 0;\nEND_IF;\n"));
                    None
                }
                BlockKind::Mux => {
                    let name = &names[&id];
                    body.push_str(&format!("CASE {} OF\n", arg(0)));
                    for pin in 1..block.inputs() {
                        body.push_str(&format!("    {}: {name} := {};\n", pin - 1, arg(pin)));
                    }
                    body.push_str(&format!(
                        "ELSE\n    {name} := {};\nEND_CASE;\n",
                        block.signal_type.initial()
                    ));
                    None
                }
                BlockKind::Sel => {
                    let name = &names[&id];
                    body.push_str(&format!(
                        "IF {} THEN\n    {name} := {};\nELSE\n    {name} := {};\nEND_IF;\n",
                        arg(0),
                        arg(2),
                        arg(1)
                    ));
                    None
                }
                BlockKind::Abs if block.signal_type == crate::fbd_types::SignalType::Real => {
                    Some(format!("ABS({})", arg(0)))
                }
                BlockKind::Abs => {
                    let minimum = if block.signal_type == crate::fbd_types::SignalType::Dint {
                        "-2147483648"
                    } else {
                        "-32768"
                    };
                    let name = &names[&id];
                    body.push_str(&format!("IF {} = {minimum} THEN\n    {name} := 0;\nELSE\n    {name} := ABS({});\nEND_IF;\n",arg(0),arg(0)));
                    None
                }
                BlockKind::Sqrt => {
                    let name = &names[&id];
                    body.push_str(&format!("IF {} < 0.0 THEN\n    {name} := 0.0;\nELSE\n    {name} := SQRT({});\nEND_IF;\n",arg(0),arg(0)));
                    None
                }
                BlockKind::Limit => {
                    let name = &names[&id];
                    let zero = block.signal_type.initial();
                    body.push_str(&format!("IF NOT ({} <= {}) THEN\n    {name} := {zero};\nELSIF {} < {} THEN\n    {name} := {};\nELSIF {} > {} THEN\n    {name} := {};\nELSE\n    {name} := {};\nEND_IF;\n",arg(0),arg(2),arg(1),arg(0),arg(0),arg(1),arg(2),arg(2),arg(1)));
                    None
                }
                BlockKind::Min | BlockKind::Max => {
                    let name = &names[&id];
                    let operator = if block.kind == BlockKind::Min {
                        "<"
                    } else {
                        ">"
                    };
                    body.push_str(&format!("{name} := {};\n", arg(0)));
                    for pin in 1..block.inputs() {
                        body.push_str(&format!(
                            "IF {} {operator} {name} THEN\n    {name} := {};\nEND_IF;\n",
                            arg(pin),
                            arg(pin)
                        ));
                    }
                    None
                }
                BlockKind::Sub => Some(format!("{} - {}", arg(0), arg(1))),
                BlockKind::Div if block.signal_type == crate::fbd_types::SignalType::Real => {
                    body.push_str(&format!(
                        "IF {} = 0.0 THEN\n    {} := 0.0;\nELSE\n    {} := {} / {};\nEND_IF;\n",
                        arg(1),
                        names[&id],
                        names[&id],
                        arg(0),
                        arg(1)
                    ));
                    None
                }
                BlockKind::Div | BlockKind::Mod => {
                    // Guard before evaluating division: zero and signed minimum / -1 return zero.
                    let operator = if block.kind == BlockKind::Mod {
                        "MOD"
                    } else {
                        "/"
                    };
                    let minimum = if block.signal_type == crate::fbd_types::SignalType::Dint {
                        "-2147483648"
                    } else {
                        "-32768"
                    };
                    body.push_str(&format!(
                        "IF ({} = 0) OR (({} = {minimum}) AND ({} = -1)) THEN\n    {} := 0;\nELSE\n    {} := {} {operator} {};\nEND_IF;\n",
                        arg(1), arg(0), arg(1), names[&id], names[&id], arg(0), arg(1)
                    ));
                    None
                }
                BlockKind::Mul if block.signal_type == crate::fbd_types::SignalType::Dint => {
                    // Each multiplication combines two in-range DINT values in LINT.
                    // Never multiply a previous wide result until its DINT range is checked.
                    let name = &names[&id];
                    body.push_str(&format!("{name}_Wide := DINT_TO_LINT({});\n", arg(0)));
                    for pin in 1..block.inputs() {
                        body.push_str(&format!("IF ({name}_Wide >= -2147483648) AND ({name}_Wide <= 2147483647) THEN\n    {name}_Wide := {name}_Wide * DINT_TO_LINT({});\nELSE\n    {name}_Wide := 0;\nEND_IF;\n",arg(pin)));
                    }
                    body.push_str(&format!("IF ({name}_Wide >= -2147483648) AND ({name}_Wide <= 2147483647) THEN\n    {name} := LINT_TO_DINT({name}_Wide);\nELSE\n    {name} := 0;\nEND_IF;\n"));
                    None
                }
                BlockKind::Mul => {
                    Some((0..block.inputs()).map(arg).collect::<Vec<_>>().join(" * "))
                }
                BlockKind::Add => {
                    Some((0..block.inputs()).map(arg).collect::<Vec<_>>().join(" + "))
                }
                BlockKind::Input => {
                    if block.binding.is_empty() {
                        None
                    } else {
                        Some(block.binding.clone())
                    }
                }
                BlockKind::And => Some(
                    (0..block.inputs())
                        .map(arg)
                        .collect::<Vec<_>>()
                        .join(" AND "),
                ),
                BlockKind::Or => Some(
                    (0..block.inputs())
                        .map(arg)
                        .collect::<Vec<_>>()
                        .join(" OR "),
                ),
                BlockKind::Not => Some(format!("NOT {}", arg(0))),
                BlockKind::Output | BlockKind::Jump | BlockKind::Return => Some(arg(0).to_owned()),
                BlockKind::Xor => Some(
                    (0..block.inputs())
                        .map(arg)
                        .collect::<Vec<_>>()
                        .join(" XOR "),
                ),
                BlockKind::Nand => Some(format!(
                    "NOT ({})",
                    (0..block.inputs())
                        .map(arg)
                        .collect::<Vec<_>>()
                        .join(" AND ")
                )),
                BlockKind::Nor => Some(format!(
                    "NOT ({})",
                    (0..block.inputs())
                        .map(arg)
                        .collect::<Vec<_>>()
                        .join(" OR ")
                )),
                BlockKind::Sr => Some(format!("{} OR ({} AND NOT {})", arg(0), names[&id], arg(1))),
                BlockKind::Rs => Some(format!("({} OR {}) AND NOT {}", names[&id], arg(0), arg(1))),
                BlockKind::Rising => Some(format!("{} AND NOT {}_Previous", arg(0), names[&id])),
                BlockKind::Falling => Some(format!("NOT {} AND {}_Previous", arg(0), names[&id])),
                BlockKind::Ton | BlockKind::Tof | BlockKind::Tp if block.delay_ms == 0 && !incoming.contains_key(&(id,1)) => {
                    // Explicit fixed-zero contract, independent of the runtime timer's first call.
                    body.push_str(&format!("{} := T#0ms;\n", output_signal(&names[&id], 1)));
                    Some(if block.kind == BlockKind::Tp {
                        "FALSE".into()
                    } else {
                        arg(0)
                    })
                }
                BlockKind::Ton | BlockKind::Tof | BlockKind::Tp => {
                    body.push_str(&format!(
                        "{}_Instance(IN := {}, PT := {});\n",
                        names[&id],
                        arg(0),
                        if incoming.contains_key(&(id,1)) {arg(1)}else{format!("T#{}ms",block.delay_ms)}
                    ));
                    body.push_str(&format!(
                        "{} := {}_Instance.ET;\n",
                        output_signal(&names[&id], 1),
                        names[&id]
                    ));
                    Some(format!("{}_Instance.Q", names[&id]))
                }
                BlockKind::Ctud => {
                    body.push_str(&format!("{}_Instance(CU := {}, CD := {}, R := {}, LD := {}, PV := {});\n",names[&id],arg(0),arg(1),arg(2),arg(3),if incoming.contains_key(&(id,4)) {arg(4)}else{block.preset.to_string()}));
                    body.push_str(&format!("{} := {}_Instance.QD;\n{} := {}_Instance.CV;\n",output_signal(&names[&id],1),names[&id],output_signal(&names[&id],2),names[&id]));
                    Some(format!("{}_Instance.QU",names[&id]))
                }
                BlockKind::Ctu | BlockKind::Ctd => {
                    let (clock, reset) = if block.kind == BlockKind::Ctu {
                        ("CU", "R")
                    } else {
                        ("CD", "LD")
                    };
                    body.push_str(&format!(
                        "{}_Instance({clock} := {}, {reset} := {}, PV := {});\n",
                        names[&id],
                        arg(0),
                        arg(1),
                        if incoming.contains_key(&(id, 2)) {
                            arg(2)
                        } else {
                            block.preset.to_string()
                        }
                    ));
                    body.push_str(&format!(
                        "{} := {}_Instance.CV;\n",
                        output_signal(&names[&id], 1),
                        names[&id]
                    ));
                    Some(format!("{}_Instance.Q", names[&id]))
                }
            };
            if let Some(expression) = expression {
                body.push_str(&format!("{} := {expression};\n", names[&id]));
            }
            if block.kind == BlockKind::Output && !block.binding.is_empty() {
                body.push_str(&format!("{} := {};\n", block.binding, names[&id]));
            }
            for pin in 0..block.outputs() {
                if let Some(text) = block.output_value(pin) {
                    body.push_str(&format!(
                        "{} := {};\n",
                        text,
                        output_signal(&names[&id], pin)
                    ));
                }
            }
            if matches!(block.kind, BlockKind::Rising | BlockKind::Falling) {
                body.push_str(&format!("{}_Previous := {};\n", names[&id], arg(0)));
            }
            if let (Some(en), Some(eno)) = (block.en_pin(), block.eno_pin()) {
                let enable = if incoming.contains_key(&(id, en)) { arg(en) } else { "TRUE".into() };
                let code = body.split_off(block_start);
                let eno = output_signal(&names[&id], eno);
                if code.is_empty() {
                    body.push_str(&format!("{eno} := {enable};\n"));
                } else {
                    let indented: String = code.lines().map(|line| format!("    {line}\n")).collect();
                    body.push_str(&format!("{eno} := {enable};\nIF {eno} THEN\n{indented}END_IF;\n"));
                }
            }
            done.insert(id);
        }
        for wire in graph.wires.iter().filter(|w| w.feedback) {
            body.push_str(&format!(
                "{} := {}; (* previous scan *)\n",
                incoming[&(wire.to, wire.pin)],
                output_signal(&names[&wire.from], wire.from_pin)
            ));
        }
    }
    if count == 0 {
        return Err(procerion_i18n::tr("No enabled FBD network contains blocks.").into());
    }
    // Jumps and returns: guards, or a loop on a program counter when a jump goes back.
    let segments: Vec<crate::program_flow::Segment> = starts
        .iter()
        .enumerate()
        .map(|(position, (network, start))| crate::program_flow::Segment {
            network: *network,
            code: body[*start..starts.get(position + 1).map_or(body.len(), |(_, next)| *next)].to_owned(),
            jumps: jumps.iter().filter(|(from, _, _)| from == network).map(|(_, to, flag)| (flag.clone(), *to)).collect(),
        })
        .collect();
    if crate::program_flow::backward(&segments) {
        declarations.push_str(&format!("    {PROGRAM_COUNTER} : DINT;\n"));
    }
    let guarded = crate::program_flow::assemble(&segments, PROGRAM_COUNTER);
    Ok(format!(
        "PROGRAM {program}\n{user_declarations}\nVAR\n{declarations}END_VAR\n{guarded}END_PROGRAM\n"
    ))
}

/// The jumps and returns of the enabled networks as (their network, the network they go to, the
/// flag that says the jump was taken), in document order. A return goes past the last network.
/// A jump goes forward to a network label that exists once (IEC 61131-3 table 75; ST has no
/// GOTO, so the networks in between go inside a guard).
pub fn jumps(document: &Document) -> Result<Vec<(usize, usize, String)>, String> {
    let mut labels: Vec<(&str, usize)> = Vec::new();
    for (index, network) in document.networks.iter().enumerate() {
        let label = network.label.trim();
        if label.is_empty() {
            continue;
        }
        if label.len() > 64 || !matches!(crate::lex::lex(label, crate::lex::Dialect::Portable).as_slice(), [token] if token.kind == crate::lex::Kind::Identifier) {
            return Err(procerion_i18n::format("{}: the label '{}' must be a name (letters, digits, _).", &[&network.name.to_string(), label]));
        }
        if labels.iter().any(|(other, _)| other.eq_ignore_ascii_case(label)) {
            return Err(procerion_i18n::format("{}: the label '{}' is used twice.", &[&network.name.to_string(), label]));
        }
        labels.push((label, index));
    }
    let mut jumps = Vec::new();
    for (index, network) in document.networks.iter().enumerate().filter(|(_, n)| n.enabled) {
        for block in network.graph.blocks.iter().filter(|b| b.kind.flow()) {
            let flag = block_signal_name(network.id, block);
            if block.kind == BlockKind::Return {
                jumps.push((index, document.networks.len(), flag));
                continue;
            }
            let target = block.target.trim();
            let (_, to) = labels
                .iter()
                .find(|(label, _)| label.eq_ignore_ascii_case(target))
                .ok_or_else(|| procerion_i18n::format("{} / {}: no network has the label '{}'.", &[&network.name.to_string(), &block.name.to_string(), target]))?;
            jumps.push((index, *to, flag));
        }
    }
    Ok(jumps)
}

/// The program counter for jumps back; no network has number 0, so no block signal has this name.
pub const PROGRAM_COUNTER: &str = "N0_ProgramCounter";

pub fn block_signal_name(network: u64, block: &crate::fbd::Block) -> String {
    let label: String = block
        .name
        .chars()
        .take(32)
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("N{}_B{}_{}", network, block.id, label)
}

