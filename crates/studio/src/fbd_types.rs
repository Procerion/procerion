//! FBD signal types: in procerion-codegen (MIT).
pub use procerion_codegen::fbd_types::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_constants_use_explicit_bounded_milliseconds() {
        let mut block = crate::fbd::Graph::default().blocks[0].clone();
        block.signal_type = SignalType::Time;
        for text in ["0", "1500", "86400000"] {
            block.numeric_value = text.into();
            assert_eq!(block.constant_literal().unwrap(), format!("T#{text}ms"));
        }
        for text in ["-1", "86400001", "1.5", "T#1s", "1; END_PROGRAM"] {
            block.numeric_value = text.into();
            assert!(block.constant_literal().is_err());
        }
        assert_eq!(SignalType::Time.initial(), "T#0ms");
        let mut d = crate::networks::Document::default();
        let g = &mut d.networks[0].graph;
        *g = crate::fbd::Graph::default();
        g.blocks.retain(|b| b.kind != crate::fbd::BlockKind::Not);
        g.blocks[0].signal_type = SignalType::Time;
        g.blocks[0].numeric_value = "1500".into();
        g.blocks[1].signal_type = SignalType::Time;
        g.blocks[1].binding = "Elapsed".into();
        g.wires = vec![crate::fbd::Wire {
            from: 1,
            from_pin: 0,
            to: 3,
            pin: 0,
            feedback: false,
            inverted: false,
        }];
        let decl = "VAR Elapsed:TIME; END_VAR";
        let body = crate::plcopen_fbd::body(&d, "TimeConstant", decl).unwrap();
        let xml = crate::plcopen::export_graphical(
            &format!("PROGRAM TimeConstant {decl} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "TimeConstant",
            &body,
        )
        .unwrap();
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert_eq!(
            imported[0].fbd.as_ref().unwrap().networks[0].graph.blocks[0]
                .constant_literal()
                .unwrap(),
            "T#1500ms"
        );
    }
    #[test]
    fn exact_types_are_required_for_all_numeric_and_boolean_combinations() {
        for source in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
            SignalType::Time,
        ] {
            assert_eq!(SignalType::parse(source.name()), Some(source));
            for target in [
                SignalType::Bool,
                SignalType::Int,
                SignalType::Dint,
                SignalType::Real,
                SignalType::Time,
            ] {
                assert_eq!(connection(source, target, false).is_ok(), source == target);
                assert_eq!(
                    connection(source, target, true).is_ok(),
                    source == SignalType::Bool && target == SignalType::Bool
                );
            }
        }
        assert_eq!(SignalType::parse(" real "), Some(SignalType::Real));
        assert_eq!(SignalType::parse("ARRAY[0..3] OF BOOL"), None);
        assert_eq!(SignalType::parse("UserType"), None);
    }
}
