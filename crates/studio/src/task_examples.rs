//! Reproducible, offline examples with no located variables or device actions.
use crate::{fbd, objects, task};
pub fn shared_signals(owner: Option<u64>) -> (Vec<objects::Object>, Vec<task::Call>) {
    let mut globals = objects::Object::new(
        owner,
        "Signals".into(),
        objects::Kind::Gvl,
        objects::Language::St,
        "BOOL",
    );
    globals.source = "VAR_GLOBAL\n    SharedInput : BOOL := FALSE;\n    SharedOutput : BOOL := FALSE;\nEND_VAR\n".into();
    let mut writer = objects::Object::new(
        owner,
        "Producer".into(),
        objects::Kind::Program,
        objects::Language::St,
        "BOOL",
    );
    writer.source = "PROGRAM Producer\nVAR\n    Runs : DINT := 0;\nEND_VAR\nRuns := Runs + 1;\nSharedInput := NOT SharedInput;\nEND_PROGRAM\n".into();
    let mut diagram = objects::Object::new(
        owner,
        "Diagram".into(),
        objects::Kind::Program,
        objects::Language::Fbd,
        "BOOL",
    );
    diagram.declarations =
        "VAR_EXTERNAL\n    SharedInput : BOOL;\n    SharedOutput : BOOL;\nEND_VAR\n".into();
    diagram.fbd.document.networks[0].graph = fbd::Graph::default();
    diagram.fbd.document.networks[0].graph.blocks[0].binding = "SharedInput".into();
    diagram.fbd.document.networks[0].graph.blocks[2].binding = "SharedOutput".into();
    let mut reader = objects::Object::new(
        owner,
        "Consumer".into(),
        objects::Kind::Program,
        objects::Language::St,
        "BOOL",
    );
    reader.source = "PROGRAM Consumer\nVAR\n    Seen : BOOL := FALSE;\n    TrueCount : DINT := 0;\nEND_VAR\nSeen := SharedOutput;\nIF Seen THEN\n    TrueCount := TrueCount + 1;\nEND_IF;\nEND_PROGRAM\n".into();
    (
        vec![globals, writer, diagram, reader],
        vec![
            task::Call {
                program: "Producer".into(),
                instance: "Writer".into(),
            },
            task::Call {
                program: "Diagram".into(),
                instance: "Logic".into(),
            },
            task::Call {
                program: "Consumer".into(),
                instance: "Reader".into(),
            },
        ],
    )
}
