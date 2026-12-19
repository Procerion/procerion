//! FBD to ST is in procerion-codegen (MIT); here are the mapping of build diagnostics back to
//! the blocks and the tests that need Studio.
use crate::{fbd::BlockKind, networks::Document};
use std::collections::BTreeSet;
pub use procerion_codegen::fbd_compile::*;

/// Generated programs place user declarations immediately after PROGRAM.
pub fn declaration_range(
    declarations: &str,
    issue: &crate::build_diagnostics::Diagnostic,
) -> Option<std::ops::Range<usize>> {
    let mut local = issue.clone();
    local.line = issue.line.checked_sub(1)?;
    crate::build_diagnostics::range(declarations, &local)
}

/// Map a current generated Execute statement back to its local ST character range.
pub fn execute_range(
    document: &Document,
    program: &str,
    declarations: &str,
    issue: &crate::build_diagnostics::Diagnostic,
) -> Option<(u64, u64, std::ops::Range<usize>)> {
    let source = with_declarations(document, program, declarations).ok()?;
    crate::build_diagnostics::range(&source, issue)?;
    for network in document.networks.iter().filter(|network| network.enabled) {
        for block in network
            .graph
            .blocks
            .iter()
            .filter(|block| block.kind == BlockKind::Execute)
        {
            let marker = format!("(* @procerion-execute {} {} begin *)", network.id, block.id);
            let start = source.lines().position(|line| line == marker)? + 2;
            let Some(line) = issue.line.checked_sub(start) else {
                continue;
            };
            if line == 0 || line > block.execute_code.lines().count() {
                continue;
            }
            let mut local = issue.clone();
            local.line = line;
            if let Some(range) = crate::build_diagnostics::range(&block.execute_code, &local) {
                return Some((network.id, block.id, range));
            }
        }
    }
    None
}

/// Resolve only generated identifiers on an unchanged diagnostic line.
/// Prefer the generated statement owner over upstream signal references.
pub fn diagnostic_target(
    document: &Document,
    program: &str,
    declarations: &str,
    issue: &crate::build_diagnostics::Diagnostic,
) -> Option<(u64, u64)> {
    let source = with_declarations(document, program, declarations).ok()?;
    crate::build_diagnostics::range(&source, issue)?;
    let line = source.lines().nth(issue.line.checked_sub(1)?)?;
    // Execute statements use explicit generated regions rather than variable-name guesses.
    let mut execute_target = None;
    for (index, generated) in source.lines().enumerate() {
        if index >= issue.line {
            break;
        }
        if let Some(marker) = generated.strip_prefix("(* @procerion-execute ") {
            let fields: Vec<_> = marker.split_whitespace().collect();
            if fields.len() == 4 {
                if fields[2] == "begin" {
                    execute_target = Some((fields[0].parse().ok()?, fields[1].parse().ok()?));
                } else if fields[2] == "end" {
                    execute_target = None;
                }
            }
        }
    }
    if execute_target.is_some() {
        return execute_target;
    }
    let first = st_language::lex(line, st_language::Dialect::Portable)
        .into_iter()
        .find(|token| token.kind == st_language::Kind::Identifier)
        .map(|token| &line[token.bytes]);
    let identifiers: BTreeSet<_> = st_language::lex(line, st_language::Dialect::Portable)
        .into_iter()
        .filter(|token| token.kind == st_language::Kind::Identifier)
        .map(|token| line[token.bytes].to_owned())
        .collect();
    let mut targets = BTreeSet::new();
    for network in document.networks.iter().filter(|network| network.enabled) {
        for block in &network.graph.blocks {
            let label: String = block
                .name
                .chars()
                .take(32)
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let name = format!("N{}_B{}_{}", network.id, block.id, label);
            if first.is_some_and(|identifier| {
                identifier == name
                    || identifier == format!("{name}_Instance")
                    || identifier == format!("{name}_Previous")
                    || identifier == format!("{name}_Wide")
                    || (1..block.outputs()).any(|pin| identifier == output_signal(&name, pin))
            }) {
                return Some((network.id, block.id));
            }
            if identifiers.iter().any(|identifier| {
                identifier == &name
                    || identifier == &format!("{name}_Instance")
                    || identifier == &format!("{name}_Previous")
                    || identifier == &format!("{name}_Wide")
            }) {
                targets.insert((network.id, block.id));
            }
        }
    }
    if targets.len() == 1 {
        targets.into_iter().next()
    } else {
        None
    }
}

#[cfg(test)]
pub(super) fn ctud_fixture(dynamic: bool) -> Document {
    use crate::fbd::{Graph,Wire};use crate::fbd_types::SignalType;
    let mut d=Document::default();let g=&mut d.networks[0].graph;*g=Graph::default();
    g.blocks[0].binding="Up".into();g.blocks[1].kind=BlockKind::Ctud;g.blocks[1].preset=2;g.blocks[2].binding="Upper".into();
    for (id,binding,pin) in [(4,"Down",1),(5,"Reset",2),(6,"Load",3)] {
        let mut b=g.blocks[0].clone();b.id=id;b.name=binding.into();b.binding=binding.into();b.y=(id-3) as f32*70.;g.blocks.push(b);
        g.wires.push(Wire {from:id,from_pin:0,to:2,pin,inverted:false,feedback:false});
    }
    for (id,binding,pin,ty) in [(7,"Lower",1,SignalType::Bool),(8,"Count",2,SignalType::Int)] {
        let mut b=g.blocks[2].clone();b.id=id;b.name=binding.into();b.binding=binding.into();b.signal_type=ty;b.y=(id-6) as f32*70.;g.blocks.push(b);
        g.wires.push(Wire {from:2,from_pin:pin,to:id,pin:0,inverted:false,feedback:false});
    }
    if dynamic {let mut b=g.blocks[0].clone();b.id=9;b.name="Limit".into();b.binding="Limit".into();b.signal_type=SignalType::Int;b.y=280.;g.blocks.push(b);g.wires.push(Wire {from:9,from_pin:0,to:2,pin:4,inverted:false,feedback:false});}
    d
}
#[cfg(test)]
pub(super) fn dynamic_timer_fixture(kind:BlockKind) -> Document {
    use crate::fbd::{Graph,Wire};use crate::fbd_types::SignalType;
    let mut d=Document::default();let g=&mut d.networks[0].graph;*g=Graph::default();g.blocks[0].binding="Enable".into();g.blocks[1].kind=kind;g.blocks[1].delay_ms=1500;g.blocks[2].binding="Lamp".into();
    let mut input=g.blocks[0].clone();input.id=4;input.name="Delay".into();input.binding="Delay".into();input.signal_type=SignalType::Time;input.y=260.;
    let mut elapsed=g.blocks[2].clone();elapsed.id=5;elapsed.name="Elapsed".into();elapsed.binding="Elapsed".into();elapsed.signal_type=SignalType::Time;elapsed.y=260.;g.blocks.extend([input,elapsed]);
    g.wires.push(Wire {from:4,from_pin:0,to:2,pin:1,feedback:false,inverted:false});g.wires.push(Wire {from:2,from_pin:1,to:5,pin:0,feedback:false,inverted:false});d
}
#[cfg(test)]
mod tests {
    #[test]
    fn dynamic_time_pt_is_typed_optional_and_preserves_fixed_fallback() {
        use crate::fbd_types::SignalType;
        let decl="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR";let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-dynamic-pt-tests");std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ton,BlockKind::Tof,BlockKind::Tp] {for fallback in [0,1500] {
            let mut d=super::dynamic_timer_fixture(kind);d.networks[0].graph.blocks[1].delay_ms=fallback;let b=&d.networks[0].graph.blocks[1];assert_eq!(b.inputs(),2);assert_eq!(b.input_name(1),"PT");assert_eq!(b.input_type(1),Some(SignalType::Time));assert!(!b.input_required(1));
            let serialized=toml::to_string(&d).unwrap();assert_eq!(toml::from_str::<crate::networks::Document>(&serialized).unwrap(),d);
            let source=super::with_declarations(&d,"DynamicTimer",decl).unwrap();assert_eq!(source.matches("_Instance(IN :=").count(),1);assert!(!source.contains("PT := T#"));assert!(source.contains(".ET;"));
            assert!(crate::plcopen_fbd::body(&d,"DynamicTimer",decl).is_ok());
            if fallback==1500 {std::fs::write(folder.join(format!("{}.xml",kind.id())),crate::plcopen::export(&source,"2026-11-10T12:00:00Z").unwrap()).unwrap();}
            let mut fixed=d.clone();fixed.networks[0].graph.wires.retain(|w|!(w.to==2&&w.pin==1));let fixed_source=super::with_declarations(&fixed,"DynamicTimer",decl).unwrap();if fallback==0 {assert!(!fixed_source.contains("_Instance(IN :="));}else{assert!(fixed_source.contains("PT := T#1500ms"));}assert_eq!(fixed.networks[0].graph.blocks[1].delay_ms,fallback);
            let mut wrong=d.clone();wrong.networks[0].graph.blocks.iter_mut().find(|b|b.id==4).unwrap().signal_type=SignalType::Int;assert!(super::with_declarations(&wrong,"DynamicTimer",decl).is_err());
        }}
    }

    #[test]
    fn ctud_ports_compilation_serialization_and_st_xml_preserve_all_outputs() {
        use crate::fbd_types::SignalType;
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-ctud-core-tests");std::fs::create_dir_all(&folder).unwrap();
        let decl="VAR Up,Down,Reset,Load,Upper,Lower:BOOL; Count,Limit:INT; END_VAR";
        for dynamic in [false,true] {
            let d=super::ctud_fixture(dynamic);let b=&d.networks[0].graph.blocks[1];
            assert_eq!(b.inputs(),5);assert_eq!(b.outputs(),3);assert_eq!(b.counter_pv_pin(),Some(4));
            for (pin,name) in ["CU","CD","R","LD","PV"].iter().enumerate() {assert_eq!(b.input_name(pin),*name);assert_eq!(b.input_type(pin),Some(if pin==4 {SignalType::Int}else{SignalType::Bool}));assert_eq!(b.input_required(pin),pin!=4);}
            for (pin,name) in ["QU","QD","CV"].iter().enumerate() {assert_eq!(b.output_name_at(pin),*name);assert_eq!(b.output_type_at(pin),Some(if pin==2 {SignalType::Int}else{SignalType::Bool}));}
            let serialized=toml::to_string(&d).unwrap();assert_eq!(toml::from_str::<crate::networks::Document>(&serialized).unwrap(),d);
            let source=super::with_declarations(&d,"FbdCounter",decl).unwrap();assert_eq!(source.matches("_Instance(CU :=").count(),1);
            for pin in ["CU :=","CD :=","R :=","LD :=",".QU;",".QD;",".CV;"] {assert!(source.contains(pin),"missing {pin}");}
            assert!(crate::plcopen_fbd::body(&d,"FbdCounter",decl).is_ok());
            let xml=crate::plcopen::export(&source,"2026-11-10T12:00:00Z").unwrap();let parsed=crate::plcopen_import::parse(&xml).unwrap();assert!(parsed[0].source.contains("CTUD"));
            let label=if dynamic {"dynamic"}else{"fixed"};std::fs::write(folder.join(format!("{label}.xml")),xml).unwrap();
            let mut missing=d.clone();missing.networks[0].graph.wires.retain(|w|!(w.to==2&&w.pin==3));assert!(super::with_declarations(&missing,"FbdCounter",decl).unwrap_err().contains("LD"));
            let mut wrong=d.clone();wrong.networks[0].graph.blocks.iter_mut().find(|b|b.id==8).unwrap().signal_type=SignalType::Bool;assert!(super::with_declarations(&wrong,"FbdCounter",decl).is_err());
            if dynamic {let mut wrong=d.clone();wrong.networks[0].graph.blocks.iter_mut().find(|b|b.id==9).unwrap().signal_type=SignalType::Bool;assert!(super::with_declarations(&wrong,"FbdCounter",decl).is_err());}
        }
    }

    fn execute_document() -> Document {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.blocks[1].kind = BlockKind::Execute;
        document.networks[0].graph.blocks[1].execute_code =
            "IF Count < 100 THEN\n    Count := Count + 1;\nEND_IF;".into();
        document
    }
    #[test]
    fn execute_guards_code_maps_nested_statements_and_preserves_serialization() {
        let mut document = execute_document();
        let declarations = "VAR Count : INT := 0; END_VAR";
        let source = with_declarations(&document, "ExecuteDemo", declarations).unwrap();
        assert!(source.contains("IF N1_B1_Enable THEN\nIF Count < 100 THEN"));
        assert!(source.contains("N1_B2_Invert := N1_B1_Enable;"));
        assert_eq!(document.networks[0].graph.blocks[1].input_name(0), "EN");
        assert_eq!(document.networks[0].graph.blocks[1].output_name(), "ENO");
        assert!(document.networks[0].graph.evaluate().is_err());
        let line = source
            .lines()
            .position(|line| line.contains("Count := Count + 1;"))
            .unwrap()
            + 1;
        let issue = crate::build_diagnostics::locate(&source, line, 5, "test".into());
        assert_eq!(
            diagnostic_target(&document, "ExecuteDemo", declarations, &issue),
            Some((1, 2))
        );
        let (network, block, range) =
            execute_range(&document, "ExecuteDemo", declarations, &issue).unwrap();
        assert_eq!((network, block), (1, 2));
        assert_eq!(
            document.networks[0].graph.blocks[1]
                .execute_code
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Count"
        );
        let mut stale = issue.clone();
        stale.code_line = "Changed := 1;".into();
        assert!(execute_range(&document, "ExecuteDemo", declarations, &stale).is_none());
        let saved = toml::to_string(&document).unwrap();
        let restored: Document = toml::from_str(&saved).unwrap();
        assert_eq!(
            with_declarations(&restored, "ExecuteDemo", declarations).unwrap(),
            source
        );
        document.networks[0].graph.blocks[1].execute_code = "END_IF;".into();
        assert!(with_declarations(&document, "ExecuteDemo", declarations).is_err());
        assert!(block_findings(&document, declarations)
            .iter()
            .any(|issue| issue.block == 2));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_execute_example() {
        let source = with_declarations(
            &execute_document(),
            "ExecuteDemo",
            "VAR Count : INT := 0; END_VAR",
        )
        .unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".COUNT")
            && variable.kind == "INT"));
        println!("EXECUTE_PACKAGE={}", artifact.zip);
    }
    #[test]
    fn bundled_int_example_is_valid_and_generates_constant_42() {
        let document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-signal.toml")).unwrap();
        document.validate().unwrap();
        let source = super::with_declarations(&document, "Numbers", "").unwrap();
        assert!(source.contains(": INT := 42;"));
    }
    #[test]
    fn int_add_example_generates_typed_expression_and_rejects_bool_input() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-add.toml")).unwrap();
        document.validate().unwrap();
        let source = super::with_declarations(&document, "Addition", "").unwrap();
        assert!(source.contains("N1_B3_Sum := N1_B1_A + N1_B2_B;"));
        assert!(source.contains("N1_B3_Sum : INT := 0;"));
        document.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Bool;
        assert!(document.validate().is_err());
        document.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Int;
        document.networks[0].graph.blocks[2].input_count = 3;
        assert!(super::with_declarations(&document, "Addition", "").is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_int_add_example() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-add.toml")).unwrap();
        document.networks[0].graph.blocks[3].binding = "Result".into();
        let source =
            super::with_declarations(&document, "Addition", "VAR Result : INT; END_VAR").unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "INT"));
        println!("INT_ADD_PACKAGE={}", artifact.zip);
    }
    #[test]
    fn div_is_binary_and_guards_invalid_int_operations_before_division() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-math.toml")).unwrap();
        document.networks[0].graph.blocks[4].kind = BlockKind::Div;
        document.networks[0].graph.blocks[4].input_count = 8;
        assert_eq!(document.networks[0].graph.blocks[4].inputs(), 2);
        let source = super::with_declarations(&document, "Division", "").unwrap();
        assert!(
            source.contains("IF (N1_B4_C = 0) OR ((N1_B3_Sum = -32768) AND (N1_B4_C = -1)) THEN")
        );
        assert!(source.contains(
            "N1_B5_Difference := 0;\nELSE\n    N1_B5_Difference := N1_B3_Sum / N1_B4_C;\nEND_IF;"
        ));
        let saved = toml::to_string(&document).unwrap();
        let restored: crate::networks::Document = toml::from_str(&saved).unwrap();
        assert_eq!(restored.networks[0].graph.blocks[4].kind, BlockKind::Div);
        document.networks[0].graph.blocks[4].signal_type = crate::fbd_types::SignalType::Bool;
        assert!(document.validate().is_err());
    }
    #[test]
    fn int_math_example_preserves_operand_order_and_requires_int() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-math.toml")).unwrap();
        let source = super::with_declarations(&document, "Math", "").unwrap();
        assert!(source.contains("N1_B5_Difference := N1_B3_Sum - N1_B4_C;"));
        assert!(source.contains("N1_B7_Product := N1_B5_Difference * N1_B6_D;"));
        assert_eq!(document.networks[0].graph.blocks[4].inputs(), 2);
        document.networks[0].graph.blocks[4].input_count = 8;
        assert_eq!(document.networks[0].graph.blocks[4].inputs(), 2);
        document.networks[0].graph.blocks[6].signal_type = crate::fbd_types::SignalType::Bool;
        assert!(document.validate().is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_int_math_example() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-math.toml")).unwrap();
        document.networks[0].graph.blocks[7].binding = "Result".into();
        let source =
            super::with_declarations(&document, "Math", "VAR Result : INT; END_VAR").unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "INT"));
        println!("INT_MATH_PACKAGE={}", artifact.zip);
    }
    #[test]
    fn comparisons_have_int_inputs_bool_outputs_and_explicit_st_types() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-compare.toml")).unwrap();
        document.validate().unwrap();
        let source = super::with_declarations(&document, "Comparisons", "").unwrap();
        for (position, operator) in ["=", "<>", "<", "<=", ">", ">="].iter().enumerate() {
            let block = &document.networks[0].graph.blocks[position + 2];
            assert_eq!(block.input_type(0), Some(crate::fbd_types::SignalType::Int));
            assert_eq!(
                block.output_type(),
                Some(crate::fbd_types::SignalType::Bool)
            );
            assert_eq!(block.kind.input_name(0), "IN1");
            assert_eq!(block.kind.input_name(1), "IN2");
            assert!(source.contains(&format!("N1_B{}_{} : BOOL := FALSE;", block.id, block.name)));
            assert!(source.contains(&format!(
                "N1_B{}_{} := N1_B1_A {} N1_B2_B;",
                block.id, block.name, operator
            )));
        }
        document.networks[0].graph.blocks[8].signal_type = crate::fbd_types::SignalType::Int;
        assert!(document.validate().is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_int_comparison_example() {
        let mut document: crate::networks::Document =
            toml::from_str(include_str!("../../../examples/fbd/int-compare.toml")).unwrap();
        for block in document.networks[0]
            .graph
            .blocks
            .iter_mut()
            .filter(|block| block.kind == BlockKind::Output)
        {
            block.binding = block.name.clone();
        }
        let source = super::with_declarations(
            &document,
            "Comparisons",
            "VAR EqResult, NeResult, LtResult, LeResult, GtResult, GeResult : BOOL; END_VAR",
        )
        .unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        for name in [
            "EQRESULT", "NERESULT", "LTRESULT", "LERESULT", "GTRESULT", "GERESULT",
        ] {
            assert!(artifact.variables.iter().any(|variable| variable
                .path
                .to_uppercase()
                .ends_with(&format!(".{name}"))
                && variable.kind == "BOOL"));
        }
        println!("INT_COMPARE_PACKAGE={}", artifact.zip);
    }
    #[test]
    fn explicit_conversion_ports_and_generating_st_preserve_types() {
        let document: crate::networks::Document = toml::from_str(include_str!(
            "../../../examples/fbd/int-bool-conversion.toml"
        ))
        .unwrap();
        document.validate().unwrap();
        let graph = &document.networks[0].graph;
        assert!(graph.blocks[2].numeric_ports());
        assert!(graph.evaluate().is_err());
        assert_eq!(
            graph.blocks[1].output_type(),
            Some(crate::fbd_types::SignalType::Bool)
        );
        assert_eq!(
            graph.blocks[2].output_type(),
            Some(crate::fbd_types::SignalType::Int)
        );
        let source = super::with_declarations(&document, "Conversion", "").unwrap();
        assert!(source.contains("N1_B2_AsBool := N1_B1_Value <> 0;"));
        assert!(source.contains("N1_B3_AsInt := BOOL_TO_INT(N1_B2_AsBool);"));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_bool_int_conversions() {
        let mut document: crate::networks::Document = toml::from_str(include_str!(
            "../../../examples/fbd/int-bool-conversion.toml"
        ))
        .unwrap();
        document.networks[0].graph.blocks[3].binding = "Result".into();
        let source =
            super::with_declarations(&document, "Conversion", "VAR Result : INT; END_VAR").unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "INT"));
        println!("CONVERSION_PACKAGE={}", artifact.zip);
    }
    fn int_document() -> crate::networks::Document {
        let mut document = crate::networks::Document::default();
        let graph = &mut document.networks[0].graph;
        *graph = crate::fbd::Graph::default();
        graph.remove(2);
        for block in &mut graph.blocks {
            block.signal_type = crate::fbd_types::SignalType::Int;
        }
        graph.blocks[0].int_value = -32768;
        graph
            .connect(crate::fbd::Wire {
                from_pin: 0,
                from: 1,
                to: 3,
                pin: 0,
                feedback: false,
                inverted: false,
            })
            .unwrap();
        document
    }
    #[test]
    fn int_ports_roundtrip_generate_typed_bindings_and_reject_bool_connections() {
        let mut document = int_document();
        document.networks[0].graph.blocks[1].binding = "Result".into();
        let text = toml::to_string(&document).unwrap();
        let restored: crate::networks::Document = toml::from_str(&text).unwrap();
        assert_eq!(document, restored);
        assert!(restored.validate().is_ok());
        assert!(restored.networks[0].graph.evaluate().is_err());
        let source =
            super::with_declarations(&restored, "Numbers", "VAR Result : INT; END_VAR").unwrap();
        assert!(source.contains(": INT := -32768;"));
        assert!(source.contains("Result := N1_B3_Lamp;"));
        assert!(
            super::with_declarations(&restored, "Numbers", "VAR Result : BOOL; END_VAR")
                .unwrap_err()
                .contains("INT")
        );
        let graph = &mut document.networks[0].graph;
        graph.blocks[1].signal_type = crate::fbd_types::SignalType::Bool;
        assert!(graph.validate().is_err());
        graph.blocks[1].signal_type = crate::fbd_types::SignalType::Int;
        graph.wires[0].inverted = true;
        assert!(graph.validate().is_err());
        graph.wires[0].inverted = false;
        graph.wires[0].feedback = true;
        assert!(
            super::with_declarations(&document, "Numbers", "VAR Result : INT; END_VAR")
                .unwrap()
                .contains(": INT := 0;")
        );
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_builds_int_fbd_constants_and_variable_binding() {
        let mut document = int_document();
        document.networks[0].graph.blocks[1].binding = "Result".into();
        let source =
            super::with_declarations(&document, "Numbers", "VAR Result : INT; END_VAR").unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "INT"));
    }
    use super::*;
    use std::collections::BTreeMap;
    #[test]
    fn preflight_reports_all_missing_inputs_with_stable_ids() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.wires.clear();
        let findings = block_findings(&document, "");
        assert_eq!(findings.len(), 2);
        assert!(findings
            .iter()
            .any(|finding| finding.network == 1 && finding.block == 2));
        assert!(findings
            .iter()
            .any(|finding| finding.network == 1 && finding.block == 3));
        document.networks[0].enabled = false;
        assert!(block_findings(&document, "").is_empty());
    }
    #[test]
    fn preflight_reports_binding_types_and_duplicate_writers_across_networks() {
        let mut document = Document::demo();
        for network in &mut document.networks {
            network.graph.blocks[2].binding = "Lamp".into();
        }
        let findings = block_findings(&document, "VAR Lamp:BOOL; END_VAR");
        assert!(findings.iter().any(|finding| finding.network == 2
            && finding.block == 3
            && finding.message.contains("Multiple outputs")));
        let findings = block_findings(&document, "VAR Lamp:INT; END_VAR");
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.message.contains("must have type BOOL"))
                .count(),
            2
        );
        assert!(block_findings(&document, "VAR Lamp:")
            .iter()
            .all(|finding| !finding.message.contains("must have type BOOL")));
    }

    #[test]
    fn declaration_locations_map_crlf_unicode_and_reject_other_sections() {
        let declarations =
            "VAR\r\n    // m\u{00e5}ling\r\n    Sensor : MissingType;\r\nEND_VAR\r\n";
        let issue = crate::build_diagnostics::Diagnostic {
            source: "Diagram".into(),
            object: Some(2),
            line: 4,
            column: 14,
            message: "Unknown type".into(),
            code_line: "    Sensor : MissingType;".into(),
        };
        let range = declaration_range(declarations, &issue).unwrap();
        assert_eq!(
            declarations
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "MissingType"
        );
        let mut changed = issue.clone();
        changed.code_line = "    Sensor : BOOL;".into();
        assert!(declaration_range(declarations, &changed).is_none());
        changed.line = 1;
        assert!(declaration_range(declarations, &changed).is_none());
        changed.line = 8;
        assert!(declaration_range(declarations, &changed).is_none());
    }

    #[test]
    fn diagnostic_targets_are_unique_current_and_enabled() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        let source = to_st(&document, "Diagram").unwrap();
        let line = source
            .lines()
            .position(|line| line.contains("N1_B1_Enable : BOOL"))
            .unwrap()
            + 1;
        let issue = crate::build_diagnostics::locate(&source, line, 5, "test".into());
        assert_eq!(
            diagnostic_target(&document, "Diagram", "", &issue),
            Some((1, 1))
        );
        let mut changed = issue.clone();
        changed.code_line.push_str(" changed");
        assert_eq!(diagnostic_target(&document, "Diagram", "", &changed), None);
        let line = source
            .lines()
            .position(|line| line.contains("N1_B2_") && line.contains("NOT N1_B1_"))
            .unwrap()
            + 1;
        let ambiguous = crate::build_diagnostics::locate(&source, line, 5, "test".into());
        assert_eq!(
            diagnostic_target(&document, "Diagram", "", &ambiguous),
            Some((1, 2))
        );
        document.networks[0].enabled = false;
        assert_eq!(diagnostic_target(&document, "Diagram", "", &issue), None);
    }

    #[test]
    fn statement_ownership_covers_logic_timers_counters_and_edges() {
        for kind in [
            BlockKind::And,
            BlockKind::Or,
            BlockKind::Not,
            BlockKind::Xor,
            BlockKind::Nand,
            BlockKind::Nor,
            BlockKind::Sr,
            BlockKind::Rs,
            BlockKind::Rising,
            BlockKind::Falling,
            BlockKind::Ton,
            BlockKind::Tof,
            BlockKind::Tp,
            BlockKind::Ctu,
            BlockKind::Ctd,
        ] {
            let mut document = Document::default();
            let graph = &mut document.networks[0].graph;
            *graph = crate::fbd::Graph::default();
            graph.blocks[1].kind = kind;
            if graph.blocks[1].input_required(1) {
                graph.wires.push(crate::fbd::Wire {
                    from_pin: 0,
                    from: 1,
                    to: 2,
                    pin: 1,
                    feedback: false,
                    inverted: false,
                });
            }
            let source = to_st(&document, "Diagram").unwrap();
            let mut checked = 0;
            for (index, line) in source.lines().enumerate() {
                if line.starts_with("N1_B2_") {
                    let issue =
                        crate::build_diagnostics::locate(&source, index + 1, 1, "test".into());
                    assert_eq!(
                        diagnostic_target(&document, "Diagram", "", &issue),
                        Some((1, 2)),
                        "{kind:?}: {line}"
                    );
                    checked += 1;
                }
            }
            assert!(checked > 0, "{kind:?}");
        }
    }
    #[test]
    fn three_input_logic_uses_all_pins_and_survives_serialization() {
        for kind in [
            BlockKind::And,
            BlockKind::Or,
            BlockKind::Xor,
            BlockKind::Nand,
            BlockKind::Nor,
        ] {
            let mut document = Document::default();
            let graph = &mut document.networks[0].graph;
            *graph = crate::fbd::Graph::default();
            for id in [4, 5] {
                let mut block = graph.blocks[0].clone();
                block.id = id;
                graph.blocks.push(block);
            }
            graph.blocks[1].kind = kind;
            graph.blocks[1].input_count = 3;
            graph.wires.push(crate::fbd::Wire {
                from_pin: 0,
                from: 4,
                to: 2,
                pin: 1,
                feedback: false,
                inverted: false,
            });
            graph.wires.push(crate::fbd::Wire {
                from_pin: 0,
                from: 5,
                to: 2,
                pin: 2,
                feedback: false,
                inverted: false,
            });
            for mask in 0..8 {
                for (index, id) in [1, 4, 5].iter().enumerate() {
                    graph.blocks.iter_mut().find(|b| b.id == *id).unwrap().value =
                        mask & (1 << index) != 0;
                }
                let expected = match kind {
                    BlockKind::And => mask == 7,
                    BlockKind::Or => mask != 0,
                    BlockKind::Xor => (mask as u32).count_ones() % 2 == 1,
                    BlockKind::Nand => mask != 7,
                    _ => mask == 0,
                };
                assert_eq!(
                    graph.evaluate().unwrap()[&2],
                    expected,
                    "{kind:?} mask={mask}"
                );
            }
            let source = to_st(&document, "ThreeInputs").unwrap();
            assert!(source.contains("N1_B5_Enable"));
            let saved = toml::to_string(&document).unwrap();
            assert_eq!(
                Document::from_toml(&saved).unwrap().networks[0]
                    .graph
                    .blocks[1]
                    .inputs(),
                3
            );
        }
    }
    #[test]
    fn external_bool_bindings_preserve_external_declarations() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.blocks[0].binding = "SharedInput".into();
        document.networks[0].graph.blocks[2].binding = "SharedOutput".into();
        let declarations = "VAR_EXTERNAL SharedInput,SharedOutput:BOOL; END_VAR";
        let source = with_declarations(&document, "Diagram", declarations).unwrap();
        assert!(source.contains(declarations));
        assert!(source.contains("N1_B1_Enable := SharedInput;"));
        assert!(source.contains("SharedOutput := N1_B3_Lamp;"));
        assert!(with_declarations(
            &document,
            "Diagram",
            "VAR_EXTERNAL SharedInput:INT;SharedOutput:BOOL;END_VAR"
        )
        .is_err());
    }

    #[test]
    fn bindings_generate_reads_and_writes_and_validate_types() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.blocks[0].binding = "Enable".into();
        document.networks[0].graph.blocks[2].binding = "Lamp".into();
        let declarations = "VAR Enable : BOOL := TRUE; Lamp : BOOL; END_VAR";
        let source = with_declarations(&document, "Logic", declarations).unwrap();
        assert!(source.contains("N1_B1_Enable := Enable;"));
        assert!(source.contains("Lamp := N1_B3_Lamp;"));
        assert!(
            with_declarations(&document, "Logic", "VAR Enable : INT; Lamp : BOOL; END_VAR")
                .is_err()
        );
        document.add_network().unwrap();
        document.networks[1].graph = document.networks[0].graph.clone();
        assert!(with_declarations(&document, "Logic", declarations)
            .unwrap_err()
            .contains("Multiple outputs"));
    }
    /// Networks for the program flow tests: a jump over network 2 to "Later", a return in
    /// network 4, so network 5 never runs.
    fn flow_document() -> Document {
        let template = crate::fbd::Graph::default().blocks[0].clone();
        let block = |id: u64, kind: BlockKind, name: &str, binding: &str, target: &str| crate::fbd::Block {
            id,
            kind,
            name: name.into(),
            binding: binding.into(),
            target: target.into(),
            ..template.clone()
        };
        let wire = crate::fbd::Wire { from: 1, from_pin: 0, to: 2, pin: 0, feedback: false, inverted: false };
        let mut document = Document::default();
        let networks: [(&str, BlockKind, &str, &str, &str); 5] = [
            ("Skip", BlockKind::Jump, "", "Later", ""),
            ("Gate", BlockKind::Output, "A", "", ""),
            ("Gate", BlockKind::Output, "B", "", "Later"),
            ("Stop", BlockKind::Return, "", "", ""),
            ("Gate", BlockKind::Output, "C", "", ""),
        ];
        for (index, (input, kind, output, target, label)) in networks.into_iter().enumerate() {
            if index > 0 {
                document.add_network().unwrap();
            }
            let network = &mut document.networks[index];
            network.label = label.into();
            network.graph.blocks = vec![
                block(1, BlockKind::Input, &format!("Read{index}"), input, ""),
                block(2, kind, &format!("Act{index}"), output, target),
            ];
            network.graph.wires = vec![wire.clone()];
        }
        document
    }
    const FLOW_DECLARATIONS: &str = "VAR\n    Skip : BOOL := TRUE;\n    Stop : BOOL := TRUE;\n    Gate : BOOL := TRUE;\n    A, B, C : BOOL;\nEND_VAR";
    #[test]
    fn fbd_jumps_and_returns_guard_the_networks_they_pass_over() {
        let document = flow_document();
        let source = with_declarations(&document, "Flow", FLOW_DECLARATIONS).unwrap();
        let jump = block_signal_name(1, &document.networks[0].graph.blocks[1]);
        let ret = block_signal_name(4, &document.networks[3].graph.blocks[1]);
        let body = &source[source.find("END_VAR\nVAR").map_or(0, |n| n + 1)..];
        let body = &body[body.find("END_VAR").unwrap()..];
        assert!(body.contains(&format!("{jump} := FALSE;\n{ret} := FALSE;\n")), "{source}");
        let second = body.find("(* Network 2 *)").unwrap();
        let third = body.find("(* Network 3 *)").unwrap();
        let fourth = body.find("(* Network 4 *)").unwrap();
        let fifth = body.find("(* Network 5 *)").unwrap();
        assert!(body[second..third].contains(&format!("IF NOT ({jump}) THEN")), "{source}");
        assert!(!body[third..fourth].contains("IF NOT"), "the label runs: {source}");
        assert!(body[fifth..].contains(&format!("IF NOT ({ret}) THEN")), "{source}");
        // The project file keeps the label and the target.
        let saved = toml::to_string(&document).unwrap();
        assert_eq!(Document::from_toml(&saved).unwrap(), document);
        // In PLCopen: label, jump and return elements; import splits the networks at them.
        let xml = crate::plcopen_fbd::body(&document, "Flow", FLOW_DECLARATIONS).unwrap();
        assert!(xml.contains(" label=\"Later\" width=\"160\" height=\"30\""), "{xml}");
        assert!(xml.contains("<jump ") && xml.contains("<return "), "{xml}");
        let imported = through_plcopen(&document, "Flow", FLOW_DECLARATIONS);
        // Networks 3 and 4 have no label or jump between them, so they become one.
        assert_eq!(imported.networks.iter().map(|n| (n.label.as_str(), n.graph.blocks.len())).collect::<Vec<_>>(), [("", 2), ("", 2), ("Later", 4), ("", 2)]);
        let kinds = |d: &Document| d.networks.iter().flat_map(|n| n.graph.blocks.iter().map(|b| (b.kind, b.target.clone(), b.binding.clone()))).collect::<Vec<_>>();
        assert_eq!(kinds(&imported), kinds(&document));
        // A second exchange changes nothing but the notes.
        let again = through_plcopen(&imported, "Flow", FLOW_DECLARATIONS);
        assert_eq!(without_comments(&crate::plcopen_fbd::body(&again, "Flow", FLOW_DECLARATIONS).unwrap()), without_comments(&crate::plcopen_fbd::body(&imported, "Flow", FLOW_DECLARATIONS).unwrap()));
        // A connection across a split cannot be imported.
        let crossing = xml.replacen("<jump ", "<label localId=\"999\" executionOrderId=\"999\" label=\"Mid\"><position x=\"0\" y=\"0\"/></label><jump ", 1);
        let file = crate::plcopen::export_graphical(&format!("PROGRAM Flow {FLOW_DECLARATIONS} END_PROGRAM"), "2026-12-05T12:00:00Z", "Flow", &crossing).unwrap();
        assert!(crate::plcopen_import::parse(&file).is_err());
    }
    /// Export to PLCopen XML and import again.
    fn through_plcopen(document: &Document, name: &str, declarations: &str) -> Document {
        let xml = crate::plcopen_fbd::body(document, name, declarations).unwrap();
        let file = crate::plcopen::export_graphical(&format!("PROGRAM {name} {declarations} END_PROGRAM"), "2026-12-05T12:00:00Z", name, &xml).unwrap();
        crate::plcopen_import::parse(&file).unwrap()[0].fbd.clone().unwrap()
    }
    /// The XML without its network comments (names and notes change on import).
    fn without_comments(xml: &str) -> String {
        let mut rest = xml;
        let mut kept = String::new();
        while let Some(start) = rest.find("<comment ") {
            kept.push_str(&rest[..start]);
            rest = &rest[start + rest[start..].find("</comment>").unwrap() + "</comment>".len()..];
        }
        kept + rest
    }
    #[test]
    fn fbd_jumps_must_go_forward_to_one_label() {
        let mut document = flow_document();
        document.networks[0].graph.blocks[1].target = "Nowhere".into();
        let error = with_declarations(&document, "Flow", FLOW_DECLARATIONS).unwrap_err();
        assert!(error.contains("no network has the label"), "{error}");
        let mut document = flow_document();
        document.networks[0].label = "Later2".into();
        document.networks[3].graph.blocks[1].kind = BlockKind::Jump;
        document.networks[3].graph.blocks[1].target = "later2".into();
        let source = with_declarations(&document, "Flow", FLOW_DECLARATIONS).unwrap();
        assert!(source.contains(&format!("    {PROGRAM_COUNTER} : DINT;")), "{source}");
        assert!(source.contains(&format!("WHILE {PROGRAM_COUNTER} <> 0 DO")), "{source}");
        let mut document = flow_document();
        document.networks[4].label = "LATER".into();
        let error = with_declarations(&document, "Flow", FLOW_DECLARATIONS).unwrap_err();
        assert!(error.contains("used twice"), "{error}");
        let mut document = flow_document();
        document.networks[4].label = "1st".into();
        let error = with_declarations(&document, "Flow", FLOW_DECLARATIONS).unwrap_err();
        assert!(error.contains("must be a name"), "{error}");
    }
    /// N1 (label Top): Mirror := Pass. N2: Pass := NOT Pass. N3: jump back to Top when Pass.
    /// Each scan runs N1–N3 twice, so Mirror ends TRUE and Pass FALSE.
    fn loop_document() -> Document {
        let template = crate::fbd::Graph::default().blocks[0].clone();
        let block = |id: u64, kind: BlockKind, binding: &str, target: &str| crate::fbd::Block {
            id,
            kind,
            name: format!("B{id}"),
            binding: binding.into(),
            target: target.into(),
            ..template.clone()
        };
        let wire = |from: u64, to: u64| crate::fbd::Wire { from, from_pin: 0, to, pin: 0, feedback: false, inverted: false };
        let mut document = Document::default();
        document.add_network().unwrap();
        document.add_network().unwrap();
        document.networks[0].label = "Top".into();
        document.networks[0].graph.blocks = vec![block(1, BlockKind::Input, "Pass", ""), block(2, BlockKind::Output, "Mirror", "")];
        document.networks[0].graph.wires = vec![wire(1, 2)];
        document.networks[1].graph.blocks = vec![block(1, BlockKind::Input, "Pass", ""), block(2, BlockKind::Not, "", ""), block(3, BlockKind::Output, "Pass", "")];
        document.networks[1].graph.wires = vec![wire(1, 2), wire(2, 3)];
        document.networks[2].graph.blocks = vec![block(1, BlockKind::Input, "Pass", ""), block(2, BlockKind::Jump, "", "Top")];
        document.networks[2].graph.wires = vec![wire(1, 2)];
        document
    }
    /// `cargo test fbd_compile::tests::fbd_jump_back -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn fbd_jump_back_runs_on_the_procerion_runtime() {
        let source = with_declarations(&loop_document(), "Loop", "VAR Pass, Mirror : BOOL; END_VAR").unwrap();
        let values = crate::sfc::tests::run_native(&source, 3, "MAININSTANCE.MIRROR,MAININSTANCE.PASS");
        assert_eq!(values["MAININSTANCE.MIRROR"], true, "the second pass ran: {values}");
        assert_eq!(values["MAININSTANCE.PASS"], false, "the scan ended: {values}");
        // The same after PLCopen export and import.
        let declarations = "VAR Pass, Mirror : BOOL; END_VAR";
        let source = with_declarations(&through_plcopen(&loop_document(), "Loop", declarations), "Loop", declarations).unwrap();
        let values = crate::sfc::tests::run_native(&source, 3, "MAININSTANCE.MIRROR,MAININSTANCE.PASS");
        assert_eq!(values["MAININSTANCE.MIRROR"], true, "after PLCopen: {values}");
        assert_eq!(values["MAININSTANCE.PASS"], false, "after PLCopen: {values}");
    }
    /// The flow document built with STruC++ and run on the runtime:
    /// `cargo test fbd_compile::tests::fbd_program_flow_runs -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn fbd_program_flow_runs_on_the_procerion_runtime() {
        let source = with_declarations(&flow_document(), "Flow", FLOW_DECLARATIONS).unwrap();
        let values = crate::sfc::tests::run_native(&source, 3, "MAININSTANCE.A,MAININSTANCE.B,MAININSTANCE.C");
        assert_eq!(values["MAININSTANCE.A"], false, "skipped by the jump: {values}");
        assert_eq!(values["MAININSTANCE.B"], true, "the label runs: {values}");
        assert_eq!(values["MAININSTANCE.C"], false, "after the return: {values}");
    }
    /// Network 1: AND with EN from `Allow` (FALSE), its result and ENO to variables.
    /// Network 2: NOT with an unwired EN.
    fn en_eno_document() -> Document {
        let template = crate::fbd::Graph::default().blocks[0].clone();
        let block = |id: u64, kind: BlockKind, binding: &str| crate::fbd::Block {
            id,
            kind,
            name: format!("B{id}"),
            binding: binding.into(),
            ..template.clone()
        };
        let wire = |from: u64, from_pin: usize, to: u64, pin: usize| crate::fbd::Wire { from, from_pin, to, pin, feedback: false, inverted: false };
        let mut document = Document::default();
        let mut and = block(3, BlockKind::And, "");
        and.en_eno = true;
        document.networks[0].graph.blocks = vec![
            block(1, BlockKind::Input, "Gate"),
            block(2, BlockKind::Input, "Allow"),
            and,
            block(4, BlockKind::Output, "Res"),
            block(5, BlockKind::Output, "Ran"),
        ];
        document.networks[0].graph.wires = vec![wire(1, 0, 3, 0), wire(1, 0, 3, 1), wire(2, 0, 3, 2), wire(3, 0, 4, 0), wire(3, 1, 5, 0)];
        document.add_network().unwrap();
        let mut not = block(2, BlockKind::Not, "");
        not.en_eno = true;
        document.networks[1].graph.blocks = vec![block(1, BlockKind::Input, "Low"), not, block(3, BlockKind::Output, "Inv"), block(4, BlockKind::Output, "Ran2")];
        document.networks[1].graph.wires = vec![wire(1, 0, 2, 0), wire(2, 0, 3, 0), wire(2, 1, 4, 0)];
        document
    }
    const EN_DECLARATIONS: &str = "VAR\n    Gate : BOOL := TRUE;\n    Allow : BOOL := FALSE;\n    Low : BOOL := FALSE;\n    Res, Ran, Inv, Ran2 : BOOL;\nEND_VAR";
    #[test]
    fn en_runs_the_block_only_when_true_and_eno_says_it_ran() {
        let document = en_eno_document();
        let and = &document.networks[0].graph.blocks[2];
        assert_eq!((and.pin_inputs(), and.pin_outputs()), (3, 2));
        assert_eq!((and.input_name(2).as_str(), and.output_name_at(1).as_str()), ("EN", "ENO"));
        let source = with_declarations(&document, "Enabled", EN_DECLARATIONS).unwrap();
        let name = block_signal_name(1, and);
        let eno = output_signal(&name, 1);
        assert!(source.contains(&format!("    {eno} : BOOL := FALSE;")), "{source}");
        assert!(source.contains(&format!("{eno} := {};\nIF {eno} THEN\n    {name} := ", block_signal_name(1, &document.networks[0].graph.blocks[1]))), "{source}");
        let not_eno = output_signal(&block_signal_name(2, &document.networks[1].graph.blocks[1]), 1);
        assert!(source.contains(&format!("{not_eno} := TRUE;\nIF {not_eno} THEN")), "an unwired EN is TRUE: {source}");
        let saved = toml::to_string(&document).unwrap();
        assert!(saved.contains("en_eno = true"));
        assert_eq!(Document::from_toml(&saved).unwrap(), document);
        // In PLCopen: EN after the block's inputs (left out when unwired) and ENO after its outputs.
        let xml = crate::plcopen_fbd::body(&document, "Enabled", EN_DECLARATIONS).unwrap();
        assert_eq!(xml.matches("formalParameter=\"EN\"").count(), 1, "{xml}");
        assert_eq!(xml.matches("<variable formalParameter=\"ENO\"").count(), 2, "{xml}");
        let imported = through_plcopen(&document, "Enabled", EN_DECLARATIONS);
        let flags = |d: &Document| d.networks.iter().flat_map(|n| n.graph.blocks.iter().map(|b| (b.kind, b.en_eno))).collect::<Vec<_>>();
        assert_eq!(flags(&imported), flags(&document));
        let graph = &imported.networks[0].graph;
        let eno_wires = graph.wires.iter().filter(|w| graph.blocks.iter().any(|b| b.id == w.from && b.eno_pin() == Some(w.from_pin))).count();
        assert_eq!(eno_wires, 2);
        assert!(graph.wires.iter().any(|w| graph.blocks.iter().any(|b| b.id == w.to && b.en_pin() == Some(w.pin))), "EN keeps its wire");
        let mut falling = document.clone();
        falling.networks[0].graph.blocks[2].kind = BlockKind::Falling;
        assert!(crate::plcopen_fbd::body(&falling, "Enabled", EN_DECLARATIONS).is_err());
        let mut output = document.clone();
        output.networks[0].graph.blocks[3].en_eno = true;
        assert!(output.validate().is_err(), "a variable block has no EN/ENO");
    }
    /// `cargo test fbd_compile::tests::en_eno_runs -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn en_eno_runs_on_the_procerion_runtime() {
        let source = with_declarations(&en_eno_document(), "Enabled", EN_DECLARATIONS).unwrap();
        let values = crate::sfc::tests::run_native(&source, 3, "MAININSTANCE.RES,MAININSTANCE.RAN,MAININSTANCE.INV,MAININSTANCE.RAN2");
        assert_eq!(values["MAININSTANCE.RES"], false, "the AND did not run: {values}");
        assert_eq!(values["MAININSTANCE.RAN"], false, "ENO: {values}");
        assert_eq!(values["MAININSTANCE.INV"], true, "the NOT ran: {values}");
        assert_eq!(values["MAININSTANCE.RAN2"], true, "ENO: {values}");
    }
    #[test]
    fn disabled_networks_are_saved_but_not_compiled() {
        let mut document = Document::demo();
        document.networks[1].graph.blocks[2].binding = "MissingVariable".into();
        assert!(to_st(&document, "Test").is_err());
        document.networks[1].enabled = false;
        let source = to_st(&document, "Test").unwrap();
        assert!(source.contains("N1_B1"));
        assert!(!source.contains("N2_B"));
        let saved = toml::to_string(&document).unwrap();
        assert!(!Document::from_toml(&saved).unwrap().networks[1].enabled);
        let legacy = saved
            .replace("enabled = true\n", "")
            .replace("enabled = false\n", "");
        assert!(Document::from_toml(&legacy)
            .unwrap()
            .networks
            .iter()
            .all(|n| n.enabled));
        document.networks[0].enabled = false;
        assert!(to_st(&document, "Test").unwrap_err().contains("No enabled"));
    }
    #[test]
    fn inverted_inputs_work_in_preview_and_st_including_feedback() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.wires[0].inverted = true;
        assert!(!document.networks[0].graph.evaluate().unwrap()[&2]);
        assert!(to_st(&document, "Inverted")
            .unwrap()
            .contains("(NOT N1_B1_Enable)"));
        document.networks[0]
            .graph
            .connect(crate::fbd::Wire {
                from_pin: 0,
                from: 2,
                to: 2,
                pin: 0,
                feedback: true,
                inverted: true,
            })
            .unwrap();
        assert!(
            !document.networks[0]
                .graph
                .evaluate_scan(&BTreeMap::new())
                .unwrap()[&2]
        );
        let source = to_st(&document, "InvertedFeedback").unwrap();
        assert!(source.contains("N1_B2_Invert := NOT (NOT N1_Feedback_2_0);"));
        assert!(source.contains("N1_Feedback_2_0 := N1_B2_Invert;"));
        let saved = toml::to_string(&document).unwrap();
        assert!(Document::from_toml(&saved).unwrap().networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.inverted));
        let legacy = saved
            .replace("inverted = true\n", "")
            .replace("inverted = false\n", "");
        assert!(Document::from_toml(&legacy).unwrap().networks[0]
            .graph
            .wires
            .iter()
            .all(|w| !w.inverted));
    }
    #[test]
    fn feedback_reads_previous_scan_and_is_committed_after_evaluation() {
        let mut document = Document::default();
        let graph = &mut document.networks[0].graph;
        *graph = crate::fbd::Graph::default();
        graph
            .connect(crate::fbd::Wire {
                from_pin: 0,
                from: 2,
                to: 2,
                pin: 0,
                feedback: true,
                inverted: false,
            })
            .unwrap();
        let first = graph.evaluate_scan(&BTreeMap::new()).unwrap();
        assert!(first[&2]);
        let second = graph.evaluate_scan(&first).unwrap();
        assert!(!second[&2]);
        let source = to_st(&document, "FeedbackTest").unwrap();
        assert!(source.contains("N1_B2_Invert := NOT N1_Feedback_2_0;"));
        assert!(
            source.find("N1_B3_Lamp :=").unwrap()
                < source.find("N1_Feedback_2_0 := N1_B2_Invert").unwrap()
        );
        let saved = toml::to_string(&document).unwrap();
        assert!(Document::from_toml(&saved).unwrap().networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.feedback));
    }
    #[test]
    fn connected_graph_is_topological_and_names_cannot_inject_code() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].value = true;
        graph.blocks[0].name = "Enable; END_VAR (*".into();
        graph.blocks.reverse();
        let source = to_st(&document, "Logic").unwrap();
        assert!(source.contains("N1_B1_Enable__END_VAR___ : BOOL := TRUE;"));
        assert!(source.contains("N1_B2_Invert := NOT N1_B1_Enable__END_VAR___;"));
        assert!(source.find("N1_B2_Invert :=").unwrap() < source.find("N1_B3_Lamp :=").unwrap());
        let mut moved = document.clone();
        moved.networks[0].graph.blocks[0].x += 20.;
        assert_eq!(source, to_st(&moved, "Logic").unwrap());
    }
    #[test]
    fn missing_inputs_are_errors_and_network_order_is_retained() {
        let mut document = Document::demo();
        assert!(to_st(&document, "Logic").unwrap_err().contains("(BOOL)"));
        document.networks[1].graph.blocks[1].kind = BlockKind::Not;
        let first = to_st(&document, "Logic").unwrap();
        assert!(first.find("(* Network 1 *)").unwrap() < first.find("(* Network 2 *)").unwrap());
        document.networks.swap(0, 1);
        let second = to_st(&document, "Logic").unwrap();
        assert!(second.find("(* Network 2 *)").unwrap() < second.find("(* Network 1 *)").unwrap());
    }
    fn numeric_constants_document() -> Document {
        let mut document = Document::default();
        let template = crate::fbd::Graph::default().blocks.remove(0);
        document.networks[0].graph.blocks.clear();
        document.networks[0].graph.wires.clear();
        for (index, kind, value) in [
            (0, crate::fbd_types::SignalType::Real, "-1.25"),
            (1, crate::fbd_types::SignalType::Real, "1e-3"),
            (2, crate::fbd_types::SignalType::Dint, "-2147483648"),
            (3, crate::fbd_types::SignalType::Dint, "2147483647"),
        ] {
            let mut input = template.clone();
            input.id = index + 1;
            input.signal_type = kind;
            input.numeric_value = value.into();
            input.name = format!("Constant{index}");
            document.networks[0].graph.blocks.push(input);
        }
        document
    }
    #[test]
    fn numeric_constants_roundtrip_and_invalid_values_point_to_the_block() {
        let mut document = numeric_constants_document();
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
        let source = to_st(&document, "Constants").unwrap();
        assert!(source.contains(": REAL := -1.25;"));
        assert!(source.contains(": DINT := 2147483647;"));
        document.networks[0].graph.blocks[0].numeric_value = "NaN".into();
        let findings = block_findings(&document, "");
        assert_eq!(findings.len(), 1);
        assert_eq!((findings[0].network, findings[0].block), (1, 1));
        assert!(to_st(&document, "Constants").is_err());
        document.networks[0].graph.blocks[0].binding = "BoundReal".into();
        let source =
            with_declarations(&document, "Constants", "VAR BoundReal : REAL; END_VAR").unwrap();
        assert!(source.contains("N1_B1_Constant0 := BoundReal;"));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_real_and_dint_constants() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = to_st(&numeric_constants_document(), "Constants").unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "REAL"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "DINT"));
    }
    fn real_math_document() -> Document {
        use crate::fbd_types::SignalType;
        let mut document = Document::default();
        let graph = &mut document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        for (id, kind, name) in [
            (1, BlockKind::Input, "First"),
            (2, BlockKind::Input, "Second"),
            (3, BlockKind::Add, "Sum"),
            (4, BlockKind::Sub, "Difference"),
            (5, BlockKind::Mul, "Product"),
            (6, BlockKind::Div, "Ratio"),
            (7, BlockKind::Lt, "Compare"),
            (8, BlockKind::Output, "Condition"),
            (9, BlockKind::Output, "Result"),
        ] {
            let mut block = template.clone();
            block.id = id;
            block.kind = kind;
            block.name = name.into();
            block.signal_type = if id == 8 {
                SignalType::Bool
            } else {
                SignalType::Real
            };
            if id == 1 {
                block.numeric_value = "12.5".into();
            }
            if id == 2 {
                block.numeric_value = "2.0".into();
            }
            if id == 9 {
                block.binding = "Result".into();
            }
            graph.blocks.push(block);
        }
        for (from, to, pin) in [
            (1, 3, 0),
            (2, 3, 1),
            (3, 4, 0),
            (2, 4, 1),
            (4, 5, 0),
            (2, 5, 1),
            (5, 6, 0),
            (2, 6, 1),
            (6, 7, 0),
            (3, 7, 1),
            (7, 8, 0),
            (6, 9, 0),
        ] {
            graph
                .connect(crate::fbd::Wire {
                    from,
                    from_pin: 0,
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
    fn real_arithmetic_and_comparisons_have_exact_ports_and_real_division_guard() {
        let mut document = real_math_document();
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(restored, document);
        let source = with_declarations(&document, "RealMath", "VAR Result:REAL; END_VAR").unwrap();
        assert!(source.contains("N1_B3_Sum := N1_B1_First + N1_B2_Second;"));
        assert!(source.contains("N1_B4_Difference := N1_B3_Sum - N1_B2_Second;"));
        assert!(source.contains("N1_B5_Product := N1_B4_Difference * N1_B2_Second;"));
        assert!(source.contains("IF N1_B2_Second = 0.0 THEN"));
        assert!(!source.contains("-32768"));
        assert_eq!(
            document.networks[0].graph.blocks[6].output_type(),
            Some(crate::fbd_types::SignalType::Bool)
        );
        for kind in [
            BlockKind::Eq,
            BlockKind::Ne,
            BlockKind::Lt,
            BlockKind::Le,
            BlockKind::Gt,
            BlockKind::Ge,
        ] {
            document.networks[0].graph.blocks[6].kind = kind;
            document.validate().unwrap();
            with_declarations(&document, "RealMath", "VAR Result:REAL; END_VAR").unwrap();
        }
        document.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Int;
        assert!(document.validate().is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_real_math_pipeline() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &real_math_document(),
            "RealMath",
            "VAR Result:REAL; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "REAL"));
    }
    fn real_int_conversion_document() -> Document {
        use crate::fbd_types::SignalType;
        let mut document = Document::default();
        let graph = &mut document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        for (id, kind, signal, name) in [
            (1, BlockKind::Input, SignalType::Real, "Decimal"),
            (2, BlockKind::RealToInt, SignalType::Real, "AsInt"),
            (3, BlockKind::IntToReal, SignalType::Int, "AsReal"),
            (4, BlockKind::Output, SignalType::Real, "Result"),
        ] {
            let mut block = template.clone();
            block.id = id;
            block.kind = kind;
            block.name = name.into();
            block.signal_type = signal;
            if id == 1 {
                block.numeric_value = "-1.5".into();
            }
            if id == 4 {
                block.binding = "Result".into();
            }
            graph.blocks.push(block);
        }
        for (from, to) in [(1, 2), (2, 3), (3, 4)] {
            graph
                .connect(crate::fbd::Wire {
                    from,
                    from_pin: 0,
                    to,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn real_int_conversion_ports_roundtrip_and_guard_before_narrowing() {
        let document = real_int_conversion_document();
        document.validate().unwrap();
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(restored, document);
        let source =
            with_declarations(&document, "Conversions", "VAR Result:REAL; END_VAR").unwrap();
        assert!(source.contains("IF (N1_B1_Decimal > -32768.5) AND (N1_B1_Decimal < 32767.5) THEN"));
        assert!(source.contains("ELSE\n    N1_B2_AsInt := 0;"));
        assert!(source.contains("N1_B3_AsReal := INT_TO_REAL(N1_B2_AsInt);"));
        assert!(source.find("IF (N1_B1_Decimal").unwrap() < source.find("REAL_TO_INT(").unwrap());
        let mut invalid = document;
        invalid.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Int;
        assert!(invalid.validate().is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_real_int_conversions() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &real_int_conversion_document(),
            "Conversions",
            "VAR Result:REAL; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "REAL"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "INT"));
    }
    fn dint_conversion_document() -> Document {
        use crate::fbd_types::SignalType;
        let mut document = real_int_conversion_document();
        let blocks = &mut document.networks[0].graph.blocks;
        blocks[0].signal_type = SignalType::Dint;
        blocks[0].numeric_value = "-2147483648".into();
        blocks[0].name = "Wide".into();
        blocks[1].kind = BlockKind::DintToInt;
        blocks[1].signal_type = SignalType::Dint;
        blocks[2].kind = BlockKind::IntToDint;
        blocks[2].signal_type = SignalType::Int;
        blocks[2].name = "AsDint".into();
        blocks[3].signal_type = SignalType::Dint;
        document
    }
    #[test]
    fn dint_conversions_keep_exact_ports_and_guard_signed_int_limits() {
        let mut document = dint_conversion_document();
        document.validate().unwrap();
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
        let source =
            with_declarations(&document, "WideConversion", "VAR Result:DINT; END_VAR").unwrap();
        assert!(source.contains("IF (N1_B1_Wide >= -32768) AND (N1_B1_Wide <= 32767) THEN"));
        assert!(source.contains("N1_B2_AsInt := DINT_TO_INT(N1_B1_Wide);"));
        assert!(source.contains("ELSE\n    N1_B2_AsInt := 0;"));
        assert!(source.contains("N1_B3_AsDint := INT_TO_DINT(N1_B2_AsInt);"));
        assert!(source.find("IF (N1_B1_Wide").unwrap() < source.find("DINT_TO_INT(").unwrap());
        document.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Real;
        assert!(document.validate().is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_dint_conversions() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &dint_conversion_document(),
            "WideConversion",
            "VAR Result:DINT; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|variable| variable
            .path
            .to_uppercase()
            .ends_with(".RESULT")
            && variable.kind == "DINT"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "INT"));
    }
    fn real_dint_conversion_document() -> Document {
        use crate::fbd_types::SignalType;
        let mut document = real_int_conversion_document();
        let blocks = &mut document.networks[0].graph.blocks;
        blocks[0].numeric_value = "-2147483648.0".into();
        blocks[1].kind = BlockKind::RealToDint;
        blocks[2].kind = BlockKind::DintToReal;
        blocks[2].signal_type = SignalType::Dint;
        document
    }
    #[test]
    fn real_dint_conversions_guard_binary32_upper_boundary() {
        let document = real_dint_conversion_document();
        document.validate().unwrap();
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
        let source =
            with_declarations(&document, "RealWideConversion", "VAR Result:REAL; END_VAR").unwrap();
        assert!(source.contains(" >= -2147483648.0) AND ("));
        assert!(source.contains(" < 2147483648.0) THEN"));
        assert!(source.contains(" := REAL_TO_DINT("));
        assert!(source.contains(" := DINT_TO_REAL("));
        assert!(source.contains("ELSE\n    N1_B2_AsInt := 0;"));
        assert!(source.find("IF (").unwrap() < source.find("REAL_TO_DINT(").unwrap());
        // The greatest binary32 value below the excluded upper boundary fits DINT.
        let upper = 2147483648.0_f32;
        let previous = f32::from_bits(upper.to_bits() - 1);
        assert!(f64::from(previous.round()) <= f64::from(i32::MAX));
        assert!(f64::from(upper) > f64::from(i32::MAX));
        assert_eq!(f64::from(-2147483648.0_f32), f64::from(i32::MIN));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_real_dint_conversions() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &real_dint_conversion_document(),
            "RealWideConversion",
            "VAR Result:REAL; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "DINT"));
        assert!(artifact
            .variables
            .iter()
            .any(|variable| variable.kind == "REAL"));
    }
    fn dint_comparison_document(kind: BlockKind) -> Document {
        use crate::fbd_types::SignalType;
        let mut document = real_math_document();
        let graph = &mut document.networks[0].graph;
        graph.blocks.retain(|b| [1, 2, 7, 8].contains(&b.id));
        graph.wires.retain(|w| w.to == 8);
        for block in &mut graph.blocks {
            block.signal_type = if block.id == 8 {
                SignalType::Bool
            } else {
                SignalType::Dint
            };
            if block.id == 1 {
                block.numeric_value = "2147483647".into();
            }
            if block.id == 2 {
                block.numeric_value = "2147483646".into();
            }
            if block.id == 7 {
                block.kind = kind;
            }
            if block.id == 8 {
                block.binding = "Result".into();
            }
        }
        for (from, pin) in [(1, 0), (2, 1)] {
            graph
                .connect(crate::fbd::Wire {
                    from,
                    from_pin: 0,
                    to: 7,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn dint_comparisons_preserve_integer_precision_and_require_matching_inputs() {
        for (kind, operator) in [
            (BlockKind::Eq, "="),
            (BlockKind::Ne, "<>"),
            (BlockKind::Lt, "<"),
            (BlockKind::Le, "<="),
            (BlockKind::Gt, ">"),
            (BlockKind::Ge, ">="),
        ] {
            let mut document = dint_comparison_document(kind);
            document.validate().unwrap();
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(restored, document);
            let source =
                with_declarations(&document, "DintCompare", "VAR Result:BOOL; END_VAR").unwrap();
            assert!(source.contains(&format!(
                "N1_B7_Compare := N1_B1_First {operator} N1_B2_Second;"
            )));
            assert!(source.contains(": DINT := 2147483647;"));
            assert!(source.contains(": DINT := 2147483646;"));
            assert!(!source.contains("DINT_TO_REAL"));
            assert_eq!(
                document.networks[0].graph.blocks[2].label(),
                format!("{} · DINT", kind.label())
            );
            document.networks[0].graph.blocks[0].signal_type = crate::fbd_types::SignalType::Real;
            assert!(document.validate().is_err());
        }
        assert!(BlockKind::Mul
            .numeric_types()
            .contains(&crate::fbd_types::SignalType::Dint));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_dint_comparisons() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &dint_comparison_document(BlockKind::Gt),
            "DintCompare",
            "VAR Result:BOOL; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|v| v.kind == "DINT"));
    }
    fn dint_division_document() -> Document {
        let mut document = dint_comparison_document(BlockKind::Gt);
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].numeric_value = "-2147483648".into();
        graph.blocks[1].numeric_value = "-1".into();
        graph.blocks[2].kind = BlockKind::Div;
        graph.blocks[3].signal_type = crate::fbd_types::SignalType::Dint;
        document
    }
    #[test]
    fn dint_division_guards_zero_and_signed_overflow_before_evaluation() {
        let document = dint_division_document();
        document.validate().unwrap();
        let source =
            with_declarations(&document, "DintDivide", "VAR Result:DINT; END_VAR").unwrap();
        assert!(source.contains(
            "IF (N1_B2_Second = 0) OR ((N1_B1_First = -2147483648) AND (N1_B2_Second = -1)) THEN"
        ));
        assert!(source.contains("ELSE\n    N1_B7_Compare := N1_B1_First / N1_B2_Second;"));
        assert!(source.find("IF (").unwrap() < source.find(" / ").unwrap());
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(restored, document);
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_dint_division() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &dint_division_document(),
            "DintDivide",
            "VAR Result:DINT; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|v| v.kind == "DINT"));
    }
    fn dint_add_sub_document() -> Document {
        let mut document = dint_division_document();
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].numeric_value = "2147483647".into();
        graph.blocks[1].numeric_value = "1".into();
        graph.blocks[2].kind = BlockKind::Add;
        document
    }
    #[test]
    fn dint_add_sub_use_wide_operands_before_range_checked_narrowing() {
        for (kind, operator) in [(BlockKind::Add, "+"), (BlockKind::Sub, "-")] {
            let mut document = dint_add_sub_document();
            document.networks[0].graph.blocks[2].kind = kind;
            document.validate().unwrap();
            let source =
                with_declarations(&document, "DintMath", "VAR Result:DINT; END_VAR").unwrap();
            assert!(source.contains("N1_B7_Compare_Wide : LINT := 0;"));
            assert!(source.contains(&format!("N1_B7_Compare_Wide := DINT_TO_LINT(N1_B1_First) {operator} DINT_TO_LINT(N1_B2_Second);")));
            assert!(source.contains("IF (N1_B7_Compare_Wide >= -2147483648) AND (N1_B7_Compare_Wide <= 2147483647) THEN"));
            assert!(source.contains("ELSE\n    N1_B7_Compare := 0;"));
            assert!(
                source.find("IF (N1_B7_Compare_Wide").unwrap()
                    < source.find("LINT_TO_DINT(").unwrap()
            );
            for (index, line) in source
                .lines()
                .enumerate()
                .filter(|(_, line)| line.contains("_Wide"))
            {
                let issue = crate::build_diagnostics::locate(&source, index + 1, 1, "test".into());
                assert_eq!(
                    diagnostic_target(&document, "DintMath", "VAR Result:DINT; END_VAR", &issue),
                    Some((1, 7)),
                    "{line}"
                );
            }
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(document, restored);
        }
    }
    #[test]
    fn dint_add_widens_all_sixteen_inputs() {
        let mut document = dint_add_sub_document();
        let graph = &mut document.networks[0].graph;
        graph.blocks[2].input_count = 16;
        for pin in 2..16 {
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: 0,
                    to: 7,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        let source = with_declarations(&document, "DintSum", "VAR Result:DINT; END_VAR").unwrap();
        assert_eq!(source.matches("DINT_TO_LINT(").count(), 16);
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_checked_dint_add_sub() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for kind in [BlockKind::Add, BlockKind::Sub] {
                let mut document = dint_add_sub_document();
                document.networks[0].graph.blocks[2].kind = kind;
                let source =
                    with_declarations(&document, "DintMath", "VAR Result:DINT; END_VAR").unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact.variables.iter().any(|v| v.kind == "DINT"));
                assert!(artifact.variables.iter().any(|v| v.kind == "LINT"));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn dint_multiply_document(inputs: usize) -> Document {
        let mut document = dint_add_sub_document();
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].numeric_value = "-2147483648".into();
        graph.blocks[1].numeric_value = "-1".into();
        graph.blocks[2].kind = BlockKind::Mul;
        graph.blocks[2].input_count = inputs;
        for pin in 2..inputs {
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: 0,
                    to: 7,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn dint_multiplication_checks_every_intermediate_and_final_result() {
        for inputs in [2, 16] {
            let document = dint_multiply_document(inputs);
            document.validate().unwrap();
            let source =
                with_declarations(&document, "DintProduct", "VAR Result:DINT; END_VAR").unwrap();
            assert!(source.contains("N1_B7_Compare_Wide : LINT := 0;"));
            assert_eq!(source.matches("_Wide * DINT_TO_LINT(").count(), inputs - 1);
            assert_eq!(source.matches("IF (N1_B7_Compare_Wide >= -2147483648) AND (N1_B7_Compare_Wide <= 2147483647) THEN").count(),inputs);
            assert_eq!(
                source.matches("ELSE\n    N1_B7_Compare_Wide := 0;").count(),
                inputs - 1
            );
            assert!(source.contains("ELSE\n    N1_B7_Compare := 0;"));
            assert_eq!(source.matches("LINT_TO_DINT(").count(), 1);
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(restored, document);
            for (index, line) in source
                .lines()
                .enumerate()
                .filter(|(_, line)| line.contains("_Wide"))
            {
                let issue = crate::build_diagnostics::locate(&source, index + 1, 1, "test".into());
                assert_eq!(
                    diagnostic_target(&document, "DintProduct", "VAR Result:DINT; END_VAR", &issue),
                    Some((1, 7)),
                    "{line}"
                );
            }
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_checked_dint_multiplication() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source = with_declarations(
            &dint_multiply_document(16),
            "DintProduct",
            "VAR Result:DINT; END_VAR",
        )
        .unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert!(artifact.variables.iter().any(|v| v.kind == "DINT"));
        assert!(artifact.variables.iter().any(|v| v.kind == "LINT"));
    }
    fn min_max_document(
        kind: BlockKind,
        signal_type: crate::fbd_types::SignalType,
        inputs: usize,
    ) -> Document {
        let mut document = dint_multiply_document(inputs);
        for block in &mut document.networks[0].graph.blocks {
            block.signal_type = signal_type;
        }
        let blocks = &mut document.networks[0].graph.blocks;
        blocks[0].numeric_value = "-7".into();
        blocks[0].int_value = -7;
        blocks[1].numeric_value = "12".into();
        blocks[1].int_value = 12;
        blocks[2].kind = kind;
        document
    }
    #[test]
    fn min_max_keep_all_numeric_types_and_select_from_every_input() {
        use crate::fbd_types::SignalType;
        for signal_type in [SignalType::Int, SignalType::Dint, SignalType::Real] {
            for (kind, operator) in [(BlockKind::Min, "<"), (BlockKind::Max, ">")] {
                for inputs in [2, 16] {
                    let mut document = min_max_document(kind, signal_type, inputs);
                    document.validate().unwrap();
                    let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                    let source = with_declarations(&document, "Extrema", &declarations).unwrap();
                    assert!(source.contains("N1_B7_Compare := N1_B1_First;"));
                    assert_eq!(
                        source
                            .matches(&format!(" {operator} N1_B7_Compare THEN"))
                            .count(),
                        inputs - 1
                    );
                    assert!(!source.contains("_Wide"));
                    assert_eq!(
                        document.networks[0].graph.blocks[2].output_type(),
                        Some(signal_type)
                    );
                    let restored: Document =
                        toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
                    assert_eq!(restored, document);
                    document.networks[0].graph.blocks[0].signal_type = SignalType::Bool;
                    assert!(document.validate().is_err());
                }
            }
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_typed_min_max() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for (kind, signal_type) in [
                (BlockKind::Min, SignalType::Int),
                (BlockKind::Max, SignalType::Dint),
                (BlockKind::Min, SignalType::Real),
            ] {
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source = with_declarations(
                    &min_max_document(kind, signal_type, 16),
                    "Extrema",
                    &declarations,
                )
                .unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn limit_document(signal_type: crate::fbd_types::SignalType) -> Document {
        let mut document = min_max_document(BlockKind::Min, signal_type, 2);
        let graph = &mut document.networks[0].graph;
        let mut upper = graph.blocks[1].clone();
        upper.id = 9;
        upper.name = "Upper".into();
        upper.int_value = 100;
        upper.numeric_value = "100".into();
        graph.blocks.push(upper);
        graph.blocks[2].kind = BlockKind::Limit;
        graph
            .connect(crate::fbd::Wire {
                from: 9,
                from_pin: 0,
                to: 7,
                pin: 2,
                feedback: false,
                inverted: false,
            })
            .unwrap();
        document
    }
    #[test]
    fn limit_has_three_named_typed_inputs_and_explicit_bad_bounds_policy() {
        use crate::fbd_types::SignalType;
        for signal_type in [SignalType::Int, SignalType::Dint, SignalType::Real] {
            let mut document = limit_document(signal_type);
            document.validate().unwrap();
            let block = &document.networks[0].graph.blocks[2];
            assert_eq!(block.inputs(), 3);
            assert_eq!(
                (
                    block.input_name(0),
                    block.input_name(1),
                    block.input_name(2)
                ),
                ("MN".into(), "IN".into(), "MX".into())
            );
            for pin in 0..3 {
                assert_eq!(block.input_type(pin), Some(signal_type));
            }
            assert_eq!(block.output_type(), Some(signal_type));
            let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
            let source = with_declarations(&document, "Clamp", &declarations).unwrap();
            assert!(source
                .contains("IF NOT (N1_B1_First <= N1_B9_Upper) THEN\n    N1_B7_Compare := 0;"));
            assert!(source.contains(
                "ELSIF N1_B2_Second < N1_B1_First THEN\n    N1_B7_Compare := N1_B1_First;"
            ));
            assert!(source.contains(
                "ELSIF N1_B2_Second > N1_B9_Upper THEN\n    N1_B7_Compare := N1_B9_Upper;"
            ));
            assert!(source.contains("ELSE\n    N1_B7_Compare := N1_B2_Second;"));
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(restored, document);
            document.networks[0].graph.wires.retain(|w| w.pin != 2);
            assert!(block_findings(&document, &declarations)
                .iter()
                .any(|f| f.block == 7));
            assert!(with_declarations(&document, "Clamp", &declarations).is_err());
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_typed_limit() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for signal_type in [SignalType::Int, SignalType::Dint, SignalType::Real] {
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source =
                    with_declarations(&limit_document(signal_type), "Clamp", &declarations)
                        .unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn sel_document(signal_type: crate::fbd_types::SignalType) -> Document {
        let mut document = limit_document(crate::fbd_types::SignalType::Int);
        let graph = &mut document.networks[0].graph;
        for block in &mut graph.blocks {
            block.signal_type = signal_type;
        }
        graph.blocks[0].signal_type = crate::fbd_types::SignalType::Bool;
        graph.blocks[0].value = true;
        graph.blocks[2].kind = BlockKind::Sel;
        document
    }
    #[test]
    fn sel_guard_is_bool_and_data_ports_match_selected_type() {
        use crate::fbd_types::SignalType;
        for signal_type in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
        ] {
            let mut document = sel_document(signal_type);
            document.validate().unwrap();
            let block = &document.networks[0].graph.blocks[2];
            assert_eq!(
                (
                    block.input_name(0),
                    block.input_name(1),
                    block.input_name(2)
                ),
                ("G".into(), "IN0".into(), "IN1".into())
            );
            assert_eq!(block.input_type(0), Some(SignalType::Bool));
            assert_eq!(block.input_type(1), Some(signal_type));
            assert_eq!(block.input_type(2), Some(signal_type));
            assert_eq!(block.output_type(), Some(signal_type));
            assert_eq!(block.input_type(3), None);
            let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
            let source = with_declarations(&document, "Selector", &declarations).unwrap();
            assert!(source.contains("IF N1_B1_First THEN\n    N1_B7_Compare := N1_B9_Upper;\nELSE\n    N1_B7_Compare := N1_B2_Second;"));
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(document, restored);
            document.networks[0].graph.blocks[0].signal_type = SignalType::Int;
            assert!(document.validate().is_err());
        }
    }
    #[test]
    fn bool_sel_preview_selects_in0_when_false_and_in1_when_true() {
        let mut document = sel_document(crate::fbd_types::SignalType::Bool);
        let graph = &mut document.networks[0].graph;
        graph.blocks[1].value = false;
        graph.blocks[4].value = true;
        graph.blocks[0].value = false;
        assert!(!graph.evaluate().unwrap()[&7]);
        graph.blocks[0].value = true;
        assert!(graph.evaluate().unwrap()[&7]);
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_typed_sel() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for signal_type in [
                SignalType::Bool,
                SignalType::Int,
                SignalType::Dint,
                SignalType::Real,
            ] {
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source =
                    with_declarations(&sel_document(signal_type), "Selector", &declarations)
                        .unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn mux_document(signal_type: crate::fbd_types::SignalType, inputs: usize) -> Document {
        let mut document = sel_document(signal_type);
        let graph = &mut document.networks[0].graph;
        graph.blocks[0].signal_type = crate::fbd_types::SignalType::Int;
        graph.blocks[0].int_value = 1;
        graph.blocks[2].kind = BlockKind::Mux;
        graph.blocks[2].input_count = inputs;
        for pin in 3..=inputs {
            graph
                .connect(crate::fbd::Wire {
                    from: 9,
                    from_pin: 0,
                    to: 7,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        document
    }
    #[test]
    fn mux_types_selector_and_numbers_all_data_inputs_from_zero() {
        use crate::fbd_types::SignalType;
        for signal_type in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
        ] {
            for inputs in [2, 16] {
                let mut document = mux_document(signal_type, inputs);
                document.validate().unwrap();
                let block = &document.networks[0].graph.blocks[2];
                assert_eq!(block.inputs(), inputs + 1);
                assert_eq!(block.input_name(0), "K");
                assert_eq!(block.input_type(0), Some(SignalType::Int));
                for pin in 1..=inputs {
                    assert_eq!(block.input_name(pin), format!("IN{}", pin - 1));
                    assert_eq!(block.input_type(pin), Some(signal_type));
                }
                assert_eq!(block.output_type(), Some(signal_type));
                assert_eq!(block.input_type(inputs + 1), None);
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source = with_declarations(&document, "Multiplexer", &declarations).unwrap();
                assert!(source.contains("CASE N1_B1_First OF"));
                assert!(source.contains("0: N1_B7_Compare := N1_B2_Second;"));
                assert!(source.contains(&format!("{}: N1_B7_Compare := N1_B9_Upper;", inputs - 1)));
                assert!(source.contains(&format!(
                    "ELSE\n    N1_B7_Compare := {};\nEND_CASE;",
                    if signal_type.is_bool() { "FALSE" } else { "0" }
                )));
                let restored: Document =
                    toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
                assert_eq!(document, restored);
                document.networks[0].graph.blocks[0].signal_type = SignalType::Bool;
                assert!(document.validate().is_err());
            }
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_typed_mux() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for signal_type in [
                SignalType::Bool,
                SignalType::Int,
                SignalType::Dint,
                SignalType::Real,
            ] {
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source =
                    with_declarations(&mux_document(signal_type, 16), "Multiplexer", &declarations)
                        .unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    #[test]
    fn mod_uses_integer_ports_and_guards_zero_and_minimum_overflow() {
        use crate::fbd_types::SignalType;
        for signal_type in [SignalType::Int, SignalType::Dint] {
            let mut document = dint_division_document();
            for block in &mut document.networks[0].graph.blocks {
                block.signal_type = signal_type;
            }
            document.networks[0].graph.blocks[0].int_value = i16::MIN;
            document.networks[0].graph.blocks[1].int_value = -1;
            document.networks[0].graph.blocks[2].kind = BlockKind::Mod;
            document.validate().unwrap();
            let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
            let source = with_declarations(&document, "Remainder", &declarations).unwrap();
            let minimum = if signal_type == SignalType::Int {
                "-32768"
            } else {
                "-2147483648"
            };
            assert!(source.contains(&format!(
                "IF (N1_B2_Second = 0) OR ((N1_B1_First = {minimum}) AND (N1_B2_Second = -1)) THEN"
            )));
            assert!(source.contains("ELSE\n    N1_B7_Compare := N1_B1_First MOD N1_B2_Second;"));
            assert!(source.find("IF (").unwrap() < source.find(" MOD ").unwrap());
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(document, restored);
            for block in &mut document.networks[0].graph.blocks {
                block.signal_type = SignalType::Real;
            }
            assert!(document.validate().is_err());
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_mod() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for signal_type in [SignalType::Int, SignalType::Dint] {
                let mut document = dint_division_document();
                for block in &mut document.networks[0].graph.blocks {
                    block.signal_type = signal_type;
                }
                document.networks[0].graph.blocks[0].int_value = i16::MIN;
                document.networks[0].graph.blocks[1].int_value = -1;
                document.networks[0].graph.blocks[2].kind = BlockKind::Mod;
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source = with_declarations(&document, "Remainder", &declarations).unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn abs_document(signal_type: crate::fbd_types::SignalType) -> Document {
        let mut document = dint_division_document();
        let graph = &mut document.networks[0].graph;
        graph.blocks.retain(|b| b.id != 2);
        graph.wires.retain(|w| w.from != 2);
        for block in &mut graph.blocks {
            block.signal_type = signal_type;
        }
        graph.blocks[0].int_value = i16::MIN;
        graph.blocks[0].numeric_value = if signal_type == crate::fbd_types::SignalType::Real {
            "-12.5".into()
        } else {
            "-2147483648".into()
        };
        graph.blocks[1].kind = BlockKind::Abs;
        document
    }
    #[test]
    fn abs_has_one_numeric_input_and_guards_integer_minimum_before_abs() {
        use crate::fbd_types::SignalType;
        for signal_type in [SignalType::Int, SignalType::Dint, SignalType::Real] {
            let mut document = abs_document(signal_type);
            document.validate().unwrap();
            let block = &document.networks[0].graph.blocks[1];
            assert_eq!(block.inputs(), 1);
            assert_eq!(block.input_name(0), "IN");
            assert_eq!(block.input_type(0), Some(signal_type));
            assert_eq!(block.input_type(1), None);
            assert_eq!(block.output_type(), Some(signal_type));
            let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
            let source = with_declarations(&document, "Magnitude", &declarations).unwrap();
            assert!(source.contains("N1_B7_Compare := ABS(N1_B1_First);"));
            if signal_type == SignalType::Real {
                assert!(!source.contains("IF "));
            } else {
                let minimum = if signal_type == SignalType::Int {
                    "-32768"
                } else {
                    "-2147483648"
                };
                assert!(source.contains(&format!(
                    "IF N1_B1_First = {minimum} THEN\n    N1_B7_Compare := 0;"
                )));
                assert!(source.find("IF ").unwrap() < source.find("ABS(").unwrap());
            }
            let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
            assert_eq!(restored, document);
            for block in &mut document.networks[0].graph.blocks {
                block.signal_type = SignalType::Bool;
            }
            assert!(document.validate().is_err());
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_abs() {
        use crate::fbd_types::SignalType;
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for signal_type in [SignalType::Int, SignalType::Dint, SignalType::Real] {
                let declarations = format!("VAR Result:{}; END_VAR", signal_type.name());
                let source =
                    with_declarations(&abs_document(signal_type), "Magnitude", &declarations)
                        .unwrap();
                let artifact = crate::build::compile(source)?;
                assert!(artifact
                    .variables
                    .iter()
                    .any(|v| v.kind == signal_type.name()));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    fn sqrt_document() -> Document {
        let mut document = abs_document(crate::fbd_types::SignalType::Real);
        document.networks[0].graph.blocks[1].kind = BlockKind::Sqrt;
        document
    }
    #[test]
    fn sqrt_requires_real_and_checks_negative_input_before_evaluation() {
        use crate::fbd_types::SignalType;
        let mut document = sqrt_document();
        document.validate().unwrap();
        let block = &document.networks[0].graph.blocks[1];
        assert_eq!(block.inputs(), 1);
        assert_eq!(block.input_name(0), "IN");
        assert_eq!(block.input_type(0), Some(SignalType::Real));
        assert_eq!(block.output_type(), Some(SignalType::Real));
        let source = with_declarations(&document, "Root", "VAR Result:REAL; END_VAR").unwrap();
        assert!(source.contains("IF N1_B1_First < 0.0 THEN\n    N1_B7_Compare := 0.0;\nELSE\n    N1_B7_Compare := SQRT(N1_B1_First);"));
        assert!(source.find("IF ").unwrap() < source.find("SQRT(").unwrap());
        let restored: Document = toml::from_str(&toml::to_string(&document).unwrap()).unwrap();
        assert_eq!(document, restored);
        for signal_type in [SignalType::Bool, SignalType::Int, SignalType::Dint] {
            for block in &mut document.networks[0].graph.blocks {
                block.signal_type = signal_type;
            }
            assert!(document.validate().is_err());
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_guarded_sqrt() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source =
            with_declarations(&sqrt_document(), "Root", "VAR Result:REAL; END_VAR").unwrap();
        let result = crate::build::compile(source);
        std::env::set_current_dir(previous).unwrap();
        assert!(result.unwrap().variables.iter().any(|v| v.kind == "REAL"));
    }
    #[test]
    fn missing_input_diagnostics_name_each_mixed_type_port() {
        use crate::fbd_types::SignalType;
        for (mut document, ports) in [
            (
                sel_document(SignalType::Real),
                vec![("G", "BOOL"), ("IN0", "REAL"), ("IN1", "REAL")],
            ),
            (
                mux_document(SignalType::Dint, 2),
                vec![("K", "INT"), ("IN0", "DINT"), ("IN1", "DINT")],
            ),
            (
                limit_document(SignalType::Int),
                vec![("MN", "INT"), ("IN", "INT"), ("MX", "INT")],
            ),
        ] {
            document.networks[0].graph.wires.retain(|wire| wire.to != 7);
            let findings = block_findings(&document, "");
            let missing: Vec<_> = findings
                .iter()
                .filter(|finding| finding.block == 7)
                .collect();
            assert_eq!(missing.len(), 3);
            for (finding, (name, kind)) in missing.iter().zip(ports) {
                assert!(
                    finding.message.contains(&format!("{name} ({kind})")),
                    "{}",
                    finding.message
                );
                assert_eq!(finding.network, 1);
            }
            let declarations = format!(
                "VAR Result:{}; END_VAR",
                document.networks[0].graph.blocks[3].signal_type.name()
            );
            let error = with_declarations(&document, "MissingPorts", &declarations).unwrap_err();
            assert!(error.contains(&missing_input(&document.networks[0].graph.blocks[2], 0)));
        }
    }
    #[test]
    fn timer_et_is_typed_time_and_preserves_xml_connections() {
        use crate::fbd::Wire;
        use crate::fbd_types::SignalType;
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-timer-et-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for preset in [0, 1, 1500, 86_400_000] {
            for kind in [BlockKind::Ton, BlockKind::Tof, BlockKind::Tp] {
                let stem = if preset == 1500 {
                    kind.id().to_string()
                } else {
                    format!("{}-pt{preset}", kind.id())
                };
                let mut d = Document::default();
                let g = &mut d.networks[0].graph;
                *g = crate::fbd::Graph::default();
                g.blocks[0].binding = "Enable".into();
                g.blocks[1].kind = kind;
                g.blocks[1].delay_ms = preset;
                g.blocks[2].binding = "Lamp".into();
                let mut elapsed = g.blocks[2].clone();
                elapsed.id = 4;
                elapsed.binding = "Elapsed".into();
                elapsed.name = "Elapsed".into();
                elapsed.signal_type = SignalType::Time;
                g.blocks.push(elapsed);
                g.wires.push(Wire {
                    from: 2,
                    from_pin: 1,
                    to: 4,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                });
                assert_eq!(g.blocks[1].outputs(), 2);
                assert_eq!(g.blocks[1].output_name_at(1), "ET");
                assert_eq!(g.blocks[1].output_type_at(1), Some(SignalType::Time));
                let decl = "VAR Enable,Lamp:BOOL; Elapsed:TIME; END_VAR";
                let st = with_declarations(&d, "TimerEt", decl).unwrap();
                assert!(st.contains(": TIME := T#0ms;"));
                assert_eq!(st.contains("_Instance.ET;"), preset != 0);
                std::fs::write(folder.join(format!("{stem}.st")), st).unwrap();
                let export_document = if preset == 0 {
                    let zero_body = crate::plcopen_fbd::body(&d, "TimerEt", decl).unwrap();
                    assert!(!zero_body.contains(&format!("typeName=\"{}\"", kind.label())));
                    let native_folder =
                        folder.parent().unwrap().join("fbd-timer-zero-native-tests");
                    std::fs::create_dir_all(&native_folder).unwrap();
                    let zero_xml = crate::plcopen::export_graphical(
                        &format!("PROGRAM TimerEt {decl} END_PROGRAM"),
                        "2026-11-09T12:00:00Z",
                        "TimerEt",
                        &zero_body,
                    )
                    .unwrap();
                    std::fs::write(native_folder.join(format!("{}.xml", kind.id())), &zero_xml)
                        .unwrap();
                    let imported = crate::plcopen_import::parse(&zero_xml).unwrap();
                    let again = crate::plcopen_fbd::body(
                        imported[0].fbd.as_ref().unwrap(),
                        "TimerEt",
                        &imported[0].declarations,
                    )
                    .unwrap();
                    assert_eq!(again.matches("typeName=\"SEL\"").count(), 1);
                    let zero_folder = folder.parent().unwrap().join("fbd-timer-zero-tests");
                    std::fs::create_dir_all(&zero_folder).unwrap();
                    let zero_st = with_declarations(&d, "TimerEt", decl).unwrap();
                    assert!(!zero_st.contains("_Instance(IN :="));
                    std::fs::write(
                        zero_folder.join(format!("{}.xml", kind.id())),
                        crate::plcopen::export(&zero_st, "2026-11-09T12:00:00Z").unwrap(),
                    )
                    .unwrap();
                    let mut standard = d.clone();
                    standard.networks[0].graph.blocks[1].delay_ms = 1500;
                    standard
                } else {
                    d.clone()
                };
                let body = crate::plcopen_fbd::body(&export_document, "TimerEt", decl).unwrap();
                let xml = crate::plcopen::export_graphical(
                    &format!("PROGRAM TimerEt {decl} END_PROGRAM"),
                    "2026-11-09T12:00:00Z",
                    "TimerEt",
                    &body,
                )
                .unwrap();
                // Keep raw standard zero-PT fixtures to expose the external consumer difference.
                let xml = if preset == 0 {
                    xml.replace("T#1500ms", "T#0ms")
                } else {
                    xml
                };
                std::fs::write(folder.join(format!("{stem}.xml")), &xml).unwrap();
                if preset==0 {
                    assert!(crate::plcopen_import::parse(&xml).err().unwrap().contains("zero-time"));
                    continue; // Preserve raw consumer-difference evidence without silently normalizing it.
                }
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
                let wire = graph.wires.iter().find(|w| w.from_pin == 1).unwrap();
                assert_eq!(
                    graph
                        .blocks
                        .iter()
                        .find(|b| b.id == wire.to)
                        .unwrap()
                        .signal_type,
                    SignalType::Time
                );
                with_declarations(
                    imported[0].fbd.as_ref().unwrap(),
                    "TimerEt",
                    &imported[0].declarations,
                )
                .unwrap();
                let et = "<variable formalParameter=\"ET\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"72\"/></connectionPointOut></variable>";
                for bad in [
                    xml.replace(et, ""),
                    xml.replace(et, &format!("{et}{et}")),
                    xml.replace(et, &et.replace("negated=\"false\"", "negated=\"true\"")),
                ] {
                    assert!(crate::plcopen_import::parse(&bad).is_err());
                }
                let mut invalid = d.clone();
                invalid.networks[0].graph.wires.last_mut().unwrap().inverted = true;
                assert!(invalid.validate().is_err());
                let mut invalid = d.clone();
                invalid.networks[0]
                    .graph
                    .blocks
                    .last_mut()
                    .unwrap()
                    .signal_type = SignalType::Int;
                assert!(invalid.validate().is_err());
            }
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --timer-et first"]
    fn timer_et_consumer_resave_preserves_ports() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let mut names: Vec<_> = std::fs::read_dir(root.join("fbd-timer-et-tests"))
            .unwrap()
            .map(|p| p.unwrap().file_name())
            .filter(|p| {
                std::path::Path::new(p)
                    .extension()
                    .is_some_and(|e| e == "xml")
            })
            .collect();
        names.sort();
        assert_eq!(names.len(), 12);
        for name in names {
            let before = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-timer-et-tests").join(&name)).unwrap(),
            )
            .unwrap();
            let after = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-timer-et-beremiz").join(&name)).unwrap(),
            )
            .unwrap();
            assert_eq!(before.len(), after.len());
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --timer-zero-native first"]
    fn native_zero_timer_consumer_resaves_preserve_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["ton.xml", "tof.xml", "tp.xml"] {
            let before = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-timer-zero-native-tests").join(name))
                    .unwrap(),
            )
            .unwrap();
            let after = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-timer-zero-native-beremiz").join(name))
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run alone"]
    fn real_compiler_exposes_timer_et_as_time_watch_symbols() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-timer-et-tests");
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for name in ["ton", "tof", "tp"] {
                let artifact = crate::build::compile(
                    std::fs::read_to_string(folder.join(format!("{name}.st"))).unwrap(),
                )?;
                assert!(artifact.variables.iter().any(|v| v
                    .path
                    .to_ascii_uppercase()
                    .ends_with(".ELAPSED")
                    && v.kind == "TIME"));
                assert!(artifact.variables.iter().any(|v| v
                    .path
                    .to_ascii_uppercase()
                    .ends_with("_OUT2")
                    && v.kind == "TIME"));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
    #[test]
    fn dynamic_counter_pv_preserves_static_fallback_and_xml_wires() {
        use crate::{
            fbd::{Graph, Wire},
            fbd_types::SignalType,
        };
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/fbd-dynamic-counter-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ctu, BlockKind::Ctd] {
            let mut d = Document::default();
            let g = &mut d.networks[0].graph;
            *g = Graph::default();
            g.blocks[0].binding = "Clock".into();
            g.blocks[1].kind = kind;
            g.blocks[1].preset = 10;
            g.blocks[2].binding = "Q".into();
            let mut control = g.blocks[0].clone();
            control.id = 4;
            control.name = "Control".into();
            control.binding = "Control".into();
            let mut limit = control.clone();
            limit.id = 5;
            limit.name = "Limit".into();
            limit.binding = "Limit".into();
            limit.signal_type = SignalType::Int;
            let mut count = g.blocks[2].clone();
            count.id = 6;
            count.name = "Count".into();
            count.binding = "Count".into();
            count.signal_type = SignalType::Int;
            g.blocks.extend([control, limit, count]);
            g.wires.extend([
                Wire {
                    from: 4,
                    from_pin: 0,
                    to: 2,
                    pin: 1,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 5,
                    from_pin: 0,
                    to: 2,
                    pin: 2,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 2,
                    from_pin: 1,
                    to: 6,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                },
            ]);
            assert_eq!(g.blocks[1].inputs(), 3);
            assert_eq!(g.blocks[1].input_name(2), "PV");
            assert_eq!(g.blocks[1].input_type(2), Some(SignalType::Int));
            assert!(!g.blocks[1].input_required(2));
            let decl = "VAR Clock,Control,Q:BOOL; Limit,Count:INT; END_VAR";
            let source = with_declarations(&d, "DynamicCounter", decl).unwrap();
            assert!(!source.contains("PV := 10)"));
            std::fs::write(folder.join(format!("{}.st", kind.id())), &source).unwrap();
            let json = serde_json::to_string(&d).unwrap();
            assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), d);
            let body = crate::plcopen_fbd::body(&d, "DynamicCounter", decl).unwrap();
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM DynamicCounter {decl} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "DynamicCounter",
                &body,
            )
            .unwrap();
            std::fs::write(folder.join(format!("{}.xml", kind.id())), &xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
            assert!(graph.wires.iter().any(|w| w.pin == 2));
            with_declarations(
                imported[0].fbd.as_ref().unwrap(),
                "DynamicCounter",
                &imported[0].declarations,
            )
            .unwrap();
            let mut fixed = d.clone();
            fixed.networks[0]
                .graph
                .wires
                .retain(|w| !(w.to == 2 && w.pin == 2));
            assert!(block_findings(&fixed, decl).is_empty());
            assert!(with_declarations(&fixed, "DynamicCounter", decl)
                .unwrap()
                .contains("PV := 10)"));
            let fixed_xml = crate::plcopen_fbd::body(&fixed, "DynamicCounter", decl).unwrap();
            assert!(fixed_xml.contains("INT#10"));
            let mut invalid = d.clone();
            invalid.networks[0]
                .graph
                .wires
                .iter_mut()
                .find(|w| w.pin == 2)
                .unwrap()
                .inverted = true;
            assert!(invalid.validate().is_err());
            for value in ["INT#-32768", "INT#-1"] {
                let parsed = crate::plcopen_import::parse(&xml.replace(
                    "<expression>Limit</expression>",
                    &format!("<expression>{value}</expression>"),
                ))
                .unwrap();
                assert!(parsed[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .wires
                    .iter()
                    .any(|w| w.pin == 2));
            }
            assert!(crate::plcopen_import::parse(&xml.replace(
                "<expression>Limit</expression>",
                "<expression>REAL#1.0</expression>"
            ))
            .is_err());
            let mut shared = d.clone();
            let input = shared.networks[0]
                .graph
                .blocks
                .iter_mut()
                .find(|b| b.id == 5)
                .unwrap();
            input.binding.clear();
            input.int_value = 10;
            let mut duplicate = shared.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.id == 6)
                .unwrap()
                .clone();
            duplicate.id = 7;
            duplicate.name = "Echo".into();
            duplicate.binding = "Echo".into();
            shared.networks[0].graph.blocks.push(duplicate);
            shared.networks[0].graph.wires.push(Wire {
                from: 5,
                from_pin: 0,
                to: 7,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            let shared_decl = format!("{decl} VAR Echo:INT; END_VAR");
            let body = crate::plcopen_fbd::body(&shared, "DynamicCounter", &shared_decl).unwrap();
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM DynamicCounter {shared_decl} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "DynamicCounter",
                &body,
            )
            .unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            assert_eq!(
                imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .len(),
                shared.networks[0].graph.blocks.len()
            );
            let mut chain = d.clone();
            let g = &mut chain.networks[0].graph;
            let mut follower = g.blocks[1].clone();
            follower.id = 7;
            follower.name = "Follower".into();
            let mut q = g.blocks.iter().find(|b| b.id == 3).unwrap().clone();
            q.id = 8;
            q.name = "FollowerQ".into();
            q.binding = "FollowerQ".into();
            let mut count = g.blocks.iter().find(|b| b.id == 6).unwrap().clone();
            count.id = 9;
            count.name = "FollowerCount".into();
            count.binding = "FollowerCount".into();
            g.blocks.extend([follower, q, count]);
            g.wires.extend([
                Wire {
                    from: 1,
                    from_pin: 0,
                    to: 7,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 4,
                    from_pin: 0,
                    to: 7,
                    pin: 1,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 2,
                    from_pin: 1,
                    to: 7,
                    pin: 2,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 7,
                    from_pin: 0,
                    to: 8,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: 7,
                    from_pin: 1,
                    to: 9,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                },
            ]);
            let decl = format!("{decl} VAR FollowerQ:BOOL; FollowerCount:INT; END_VAR");
            let body = crate::plcopen_fbd::body(&chain, "DynamicCounter", &decl).unwrap();
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM DynamicCounter {decl} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "DynamicCounter",
                &body,
            )
            .unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            assert!(imported[0].fbd.as_ref().unwrap().networks[0]
                .graph
                .wires
                .iter()
                .any(|w| w.from_pin == 1 && w.pin == 2));
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --dynamic-counters first"]
    fn dynamic_counter_consumer_resaves_keep_pv_connections() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["ctu.xml", "ctd.xml"] {
            let before = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-dynamic-counter-tests").join(name))
                    .unwrap(),
            )
            .unwrap();
            let after = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-dynamic-counter-beremiz").join(name))
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    fn counter_cv_is_a_typed_connected_serializable_output() {
        use crate::fbd::{Graph, Wire};
        use crate::fbd_types::SignalType;
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-counter-cv-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ctu, BlockKind::Ctd] {
            let mut d = Document::default();
            let g = &mut d.networks[0].graph;
            *g = Graph::default();
            g.blocks[0].binding = "Clock".into();
            g.blocks[1].kind = kind;
            g.blocks[1].preset = 10;
            g.blocks[2].binding = "Q".into();
            let mut control = g.blocks[0].clone();
            control.id = 4;
            control.binding = "Control".into();
            control.y = 220.;
            g.blocks.push(control);
            let mut count = g.blocks[2].clone();
            count.id = 5;
            count.binding = "Count".into();
            count.signal_type = SignalType::Int;
            count.y = 220.;
            g.blocks.push(count);
            g.wires.push(Wire {
                from: 4,
                from_pin: 0,
                to: 2,
                pin: 1,
                feedback: false,
                inverted: false,
            });
            g.wires.push(Wire {
                from: 2,
                from_pin: 1,
                to: 5,
                pin: 0,
                feedback: false,
                inverted: false,
            });
            assert_eq!(g.blocks[1].outputs(), 2);
            assert_eq!(g.blocks[1].output_name_at(1), "CV");
            assert_eq!(g.blocks[1].output_type_at(1), Some(SignalType::Int));
            assert_eq!(g.blocks[1].output_type_at(2), None);
            g.validate().unwrap();
            let roundtrip: Document =
                serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
            assert_eq!(roundtrip, d);
            let declarations = "VAR Clock,Control,Q:BOOL; Count:INT; END_VAR";
            let source = with_declarations(&d, "CounterCv", declarations).unwrap();
            std::fs::write(folder.join(format!("{}.st", kind.id())), &source).unwrap();
            assert!(crate::plcopen::export(&source, "2026-11-09T12:00:00Z").is_ok());
            let body = crate::plcopen_fbd::body(&d, "CounterCv", declarations).unwrap();
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM CounterCv {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "CounterCv",
                &body,
            )
            .unwrap();
            std::fs::write(folder.join(format!("{}.xml", kind.id())), &xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
            assert!(graph.wires.iter().any(|w| w.from_pin == 1));
            let st = with_declarations(
                imported[0].fbd.as_ref().unwrap(),
                "CounterCv",
                &imported[0].declarations,
            )
            .unwrap();
            assert!(st.contains(".CV;"));
            assert_eq!(graph.wires.len(), d.networks[0].graph.wires.len());
            let cv_pin = "<variable formalParameter=\"CV\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"72\"/></connectionPointOut></variable>";
            for bad in [
                xml.replace(cv_pin, ""),
                xml.replace(cv_pin, &format!("{cv_pin}{cv_pin}")),
                xml.replace(
                    cv_pin,
                    &cv_pin.replace("negated=\"false\"", "negated=\"true\""),
                ),
                xml.replace("formalParameter=\"CV\"", "formalParameter=\"ET\""),
            ] {
                assert!(crate::plcopen_import::parse(&bad).is_err());
            }
            let mut numeric = d.clone();
            let g = &mut numeric.networks[0].graph;
            let mut minimum = g.blocks[1].clone();
            minimum.id = 6;
            minimum.kind = BlockKind::Min;
            minimum.name = "Minimum".into();
            minimum.signal_type = SignalType::Int;
            let mut destination = g.blocks.last().unwrap().clone();
            destination.id = 7;
            destination.binding = "MinimumCount".into();
            destination.name = "MinimumCount".into();
            g.blocks.extend([minimum, destination]);
            for pin in 0..2 {
                g.wires.push(Wire {
                    from: 2,
                    from_pin: 1,
                    to: 6,
                    pin,
                    feedback: false,
                    inverted: false,
                });
            }
            g.wires.push(Wire {
                from: 6,
                from_pin: 0,
                to: 7,
                pin: 0,
                feedback: false,
                inverted: false,
            });
            let decl = "VAR Clock,Control,Q:BOOL; Count,MinimumCount:INT; END_VAR";
            let body = crate::plcopen_fbd::body(&numeric, "CounterCv", decl).unwrap();
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM CounterCv {decl} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "CounterCv",
                &body,
            )
            .unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            assert_eq!(
                imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == BlockKind::Min)
                    .unwrap()
                    .signal_type,
                SignalType::Int
            );

            let mut invalid = d.clone();
            invalid.networks[0].graph.wires.last_mut().unwrap().inverted = true;
            assert!(invalid.validate().is_err());
            let mut invalid = d.clone();
            invalid.networks[0]
                .graph
                .blocks
                .last_mut()
                .unwrap()
                .signal_type = SignalType::Bool;
            assert!(invalid.validate().is_err());
            let mut invalid = d.clone();
            invalid.networks[0].graph.wires.last_mut().unwrap().from_pin = 2;
            assert!(invalid.validate().is_err());
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --counter-cv first"]
    fn counter_cv_consumer_resave_preserves_ports() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["ctu.xml", "ctd.xml"] {
            let before = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-counter-cv-tests").join(name)).unwrap(),
            )
            .unwrap();
            let after = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-counter-cv-beremiz").join(name)).unwrap(),
            )
            .unwrap();
            assert_eq!(before.len(), after.len());
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run alone"]
    fn real_compiler_exposes_connected_counter_cv_as_int_watch_symbols() {
        let fixture_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-counter-cv-tests");
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let result = (|| {
            for name in ["ctu.st", "ctd.st"] {
                let source =
                    std::fs::read_to_string(fixture_root.join(name)).map_err(|e| e.to_string())?;
                let artifact = crate::build::compile(source)?;
                assert!(artifact.variables.iter().any(|v| v
                    .path
                    .to_ascii_uppercase()
                    .ends_with(".COUNT")
                    && v.kind == "INT"));
                assert!(artifact.variables.iter().any(|v| v
                    .path
                    .to_ascii_uppercase()
                    .ends_with("_OUT2")
                    && v.kind == "INT"));
            }
            Ok::<_, String>(())
        })();
        std::env::set_current_dir(previous).unwrap();
        result.unwrap();
    }
}
#[cfg(test)]
mod pin_value_tests {
    use crate::fbd::{BlockKind, Graph, Wire};
    fn wire(from: u64, to: u64, pin: usize) -> Wire {
        Wire { from, from_pin: 0, to, pin, feedback: false, inverted: false }
    }
    #[test]
    fn builtin_blocks_take_constants_and_write_outputs_to_variables() {
        let mut document = crate::networks::Document::default();
        let template = Graph::default().blocks.remove(0);
        let block = |id: u64, kind: BlockKind, name: &str| {
            let mut block = template.clone();
            block.id = id;
            block.kind = kind;
            block.name = name.into();
            block.x = id as f32 * 200.;
            block
        };
        let mut and = block(2, BlockKind::And, "Both");
        and.set_pin_value(false, 1, "TRUE");
        let mut timer = block(3, BlockKind::Ton, "Delay");
        timer.set_pin_value(false, 1, "T#3s");
        timer.set_pin_value(true, 0, "Lamp");
        timer.set_pin_value(true, 1, "Elapsed");
        let graph = &mut document.networks[0].graph;
        graph.blocks = vec![block(1, BlockKind::Input, "Enable"), and, timer];
        graph.wires = vec![wire(1, 2, 0), wire(2, 3, 0)];
        let declarations = "VAR Lamp : BOOL; Elapsed : TIME; END_VAR";
        let source = super::with_declarations(&document, "Pins", declarations).unwrap();
        for expected in [
            "N1_B2_Both := N1_B1_Enable AND TRUE;",
            "N1_B3_Delay_Instance(IN := N1_B2_Both, PT := T#3000ms);",
            "Lamp := N1_B3_Delay;",
            "Elapsed := N1_B3_Delay_Out2;",
        ] {
            assert!(source.contains(expected), "{expected}\n{source}");
        }
        // Two writers to one variable are refused, also across pin values and OUT blocks.
        let graph = &mut document.networks[0].graph;
        graph.blocks[2].set_pin_value(true, 1, "");
        graph.blocks[1].set_pin_value(true, 0, "Lamp");
        let twice = super::with_declarations(&document, "Pins", declarations).unwrap_err();
        assert!(twice.contains("Lamp"), "{twice}");
        // Without its value the AND input is missing again; a wire replaces the value.
        let graph = &mut document.networks[0].graph;
        graph.blocks[1].set_pin_value(true, 0, "");
        graph.blocks[1].set_pin_value(false, 1, "");
        assert!(super::with_declarations(&document, "Pins", declarations).is_err());
        let graph = &mut document.networks[0].graph;
        graph.blocks[1].set_pin_value(false, 1, "TRUE");
        assert!(graph.blocks[1].input_values.contains_key("IN2"));
        graph.connect(wire(1, 2, 1)).unwrap();
        assert!(graph.blocks[1].input_values.is_empty());
        let mut both = graph.clone();
        both.blocks[1].set_pin_value(false, 1, "TRUE");
        assert!(both.validate().is_err());
        // PLCopen FBD export refuses rather than dropping the values.
        assert!(crate::plcopen_fbd::body(&document, "Pins", declarations).is_err());
    }
    #[test]
    fn bool_preview_reads_constants_on_pins() {
        let mut graph = Graph::default();
        graph.blocks[0].value = true;
        graph.blocks[1].kind = BlockKind::And;
        graph.blocks[1].set_pin_value(false, 1, "TRUE");
        assert_eq!(graph.evaluate().unwrap()[&3], true);
        graph.blocks[1].set_pin_value(false, 1, "FALSE");
        assert_eq!(graph.evaluate().unwrap()[&3], false);
    }
}
