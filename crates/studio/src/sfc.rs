//! Sequential Function Chart: the model and its translation to ST are in procerion-codegen
//! (MIT); the editor is `sfc_ui`. The tests that need Studio (PLCopen, native runs) are here.
pub use procerion_codegen::sfc::*;

/// The generator's kind for an object kind: SFC is a PROGRAM or a FUNCTION_BLOCK.
pub fn pou_kind(kind: crate::objects::Kind) -> Result<procerion_codegen::PouKind, String> {
    match kind {
        crate::objects::Kind::Program => Ok(procerion_codegen::PouKind::Program),
        crate::objects::Kind::FunctionBlock => Ok(procerion_codegen::PouKind::FunctionBlock),
        _ => Err("a chart needs a PROGRAM or a FUNCTION_BLOCK.".into()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const DECLARATIONS: &str = "VAR\n    Start : BOOL;\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR";

    /// Init → (Start) → Fill + Mix (simultaneous) → both done → Init; Fill has a selective
    /// branch to Alarm.
    pub(crate) fn plant() -> Chart {
        let mut chart = Chart::default();
        chart.steps.clear();
        chart.transitions.clear();
        for (id, name, initial) in [(1, "Init", true), (2, "Fill", false), (3, "Mix", false), (4, "Fault", false)] {
            chart.steps.push(Step { id, name: name.into(), initial, actions: Vec::new(), comment: String::new(), body: None, offset: None });
        }
        chart.steps[1].actions.push(Action { qualifier: Qualifier::N, target: Target::Variable("Lamp".into()), time_ms: 0 });
        chart.steps[1].actions.push(Action { qualifier: Qualifier::P1, target: Target::Code("Count := Count + 1;".into()), time_ms: 0 });
        chart.steps[3].actions.push(Action { qualifier: Qualifier::S, target: Target::Variable("Alarm".into()), time_ms: 0 });
        chart.steps[0].actions.push(Action { qualifier: Qualifier::R, target: Target::Variable("Alarm".into()), time_ms: 0 });
        chart.transitions = vec![
            Transition { id: 1, from: vec![1], to: vec![2, 3], condition: "Start".into(), comment: String::new() },
            Transition { id: 2, from: vec![2], to: vec![4], condition: "Fill.T > T#10s".into(), comment: String::new() },
            Transition { id: 3, from: vec![2, 3], to: vec![1], condition: "Fill.T >= T#30ms AND Mix.X".into(), comment: String::new() },
            Transition { id: 4, from: vec![4], to: vec![1], condition: "NOT Start".into(), comment: String::new() },
        ];
        chart
    }

    #[test]
    fn the_default_chart_builds() {
        let source = Chart::default().compile("Blink", "VAR\nEND_VAR").unwrap();
        assert!(source.starts_with("PROGRAM Blink\n"));
        assert!(source.contains("Init_X : BOOL := TRUE;"));
        assert!(source.contains("ProcerionSfcFire1 := Init_X AND (Init_T >= T#1s);"));
        assert!(source.trim_end().ends_with("END_PROGRAM"));
    }

    fn step(id: u32, name: &str, initial: bool) -> Step {
        Step { id, name: name.into(), initial, actions: Vec::new(), comment: String::new(), body: None, offset: None }
    }

    fn transition(id: u32, from: u32, to: u32, condition: &str) -> Transition {
        Transition { id, from: vec![from], to: vec![to], condition: condition.into(), comment: String::new() }
    }

    /// Init → Work (a macro step: Fill → Heat → Done) → Init.
    pub(crate) fn with_macro() -> Chart {
        let mut body = Chart { uid: String::new(), schema_version: 1, reset: String::new(), steps: vec![step(1, "Fill", true), step(2, "Heat", false), step(3, "Done", false)], transitions: Vec::new() };
        body.steps[0].actions.push(Action { qualifier: Qualifier::N, target: Target::Variable("Lamp".into()), time_ms: 0 });
        body.steps[0].actions.push(Action { qualifier: Qualifier::P1, target: Target::Code("Count := Count + 1;".into()), time_ms: 0 });
        body.transitions = vec![transition(1, 1, 2, "Fill.T >= T#10ms"), transition(2, 2, 3, "Heat.T >= T#10ms")];
        let mut work = step(2, "Work", false);
        work.body = Some(body);
        Chart {
            uid: String::new(), schema_version: 1,
            reset: String::new(),
            steps: vec![step(1, "Init", true), work],
            transitions: vec![transition(1, 1, 2, "Start"), transition(2, 2, 1, "Work.T >= T#5ms")],
        }
    }

    #[test]
    fn a_macro_step_expands_into_its_steps() {
        let chart = with_macro();
        assert!(chart.problems(DECLARATIONS).is_empty(), "{:?}", chart.problems(DECLARATIONS));
        let flat = chart.flatten();
        let names: Vec<&str> = flat.chart.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Init", "Fill", "Heat", "Done"]);
        assert!(flat.chart.steps[0].initial && !flat.chart.steps[1].initial, "only the chart's initial step");
        let edges: Vec<String> = flat.chart.transitions.iter().map(|t| flat.chart.transition_name(t)).collect();
        assert_eq!(edges, ["Fill → Heat", "Heat → Done", "Init → Fill", "Done → Init"], "into the macro at its initial step, out of it from its final step");
        assert_eq!(flat.macros, [("Work".to_string(), vec!["Fill".to_string(), "Heat".to_string(), "Done".to_string()])]);
        let source = chart.compile("Plant", DECLARATIONS).unwrap();
        assert!(source.contains("Work_X := Fill_X OR Heat_X OR Done_X;"), "{source}");
        assert!(source.contains("Work_T := ProcerionSfcTimer_Work.ET;"));
        assert!(source.contains("Done_X AND (Work_T >= T#5ms)"), "Work.T is the macro's time: {source}");
        assert!(source.contains("Lamp := Fill_X;"));
        assert_eq!(chart.rewrite("Work.X AND Heat.T > T#1s"), "Work_X AND Heat_T > T#1s");
        // A macro step inside a macro step.
        let mut nested = with_macro();
        let inner = nested.clone();
        let body = nested.steps[1].body.as_mut().unwrap();
        body.steps[1].name = "Outer".into();
        body.steps[1].body = Some(Chart::macro_body("Outer", &inner.all_names()));
        let source = nested.compile("Plant", DECLARATIONS).unwrap();
        assert!(source.contains("Outer_X := OuterStart_X OR OuterDone_X;"), "{source}");
        assert!(source.contains("Work_X := Fill_X OR OuterStart_X OR OuterDone_X OR Done_X;"), "{source}");
    }

    #[test]
    fn macro_steps_need_one_entry_one_final_step_and_no_actions() {
        let mut chart = with_macro();
        chart.steps[1].actions.push(Action { qualifier: Qualifier::N, target: Target::Variable("Alarm".into()), time_ms: 0 });
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("cannot have actions")));
        let mut chart = with_macro();
        chart.steps[1].body.as_mut().unwrap().transitions.pop();
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("exactly one final step")));
        let mut chart = with_macro();
        chart.steps[1].body.as_mut().unwrap().steps[0].initial = false;
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("initial step")));
        let mut chart = with_macro();
        chart.steps[1].body.as_mut().unwrap().steps[2].name = "Init".into();
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("Two steps are called «Init»")));
        let mut chart = with_macro();
        chart.steps[1].body.as_mut().unwrap().steps.clear();
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("no steps inside")));
        assert!(chart.compile("Plant", DECLARATIONS).is_err());
        // A new body has names no step has.
        let body = Chart::macro_body("Init", &["InitStart".into()]);
        assert_eq!(body.steps[0].name, "InitStart2");
        assert_eq!(body.macro_ends(), Some((1, 2)));
        // Saved and opened again, the body stays.
        let chart = with_macro();
        let text = toml::to_string(&chart).unwrap();
        assert_eq!(toml::from_str::<Chart>(&text).unwrap(), chart);
    }

    #[test]
    fn a_chart_builds_as_a_function_block_but_not_as_a_function() {
        use crate::objects::Kind;
        let declarations = "VAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\nEND_VAR\nVAR\n    Count : DINT;\nEND_VAR";
        let source = plant().compile_as(pou_kind(Kind::FunctionBlock).unwrap(), "PlantFb", declarations).unwrap();
        assert!(source.starts_with("FUNCTION_BLOCK PlantFb\nVAR_INPUT"), "{source}");
        assert!(source.trim_end().ends_with("END_FUNCTION_BLOCK"));
        assert!(source.contains("Init_X : BOOL := TRUE;"), "the state is instance memory");
        let error = pou_kind(Kind::Function).unwrap_err();
        assert!(error.contains("FUNCTION_BLOCK"), "{error}");
    }

    #[test]
    fn the_plant_chart_translates_every_part() {
        let source = plant().compile("Plant", DECLARATIONS).unwrap();
        assert!(source.contains("Lamp := Fill_X;"), "N drives the variable");
        assert!(source.contains("IF (Fill_X AND NOT Fill_Xp) THEN\n    Count := Count + 1;\nEND_IF;"), "P1 code");
        let set = source.find("Alarm := TRUE").unwrap();
        let reset = source.find("Alarm := FALSE").unwrap();
        assert!(set < reset, "R after S wins");
        assert!(source.contains("ProcerionSfcFire3 := Fill_X AND Mix_X AND (Fill_T >= T#30ms AND Mix_X) AND NOT ProcerionSfcFire2;"), "{source}");
        assert!(source.contains("IF ProcerionSfcFire1 THEN\n    Fill_X := TRUE;\n    Mix_X := TRUE;\nEND_IF;"));
        let xp = source.find("Fill_Xp := Fill_X;").unwrap();
        assert!(xp < source.find("ProcerionSfcFire1 :=").unwrap());
    }

    #[test]
    fn stored_timed_qualifiers_run_on_their_own_timers_and_r_cancels_them() {
        let mut chart = plant();
        chart.steps[1].actions = vec![
            Action { qualifier: Qualifier::SD, target: Target::Variable("Alarm".into()), time_ms: 500 },
            Action { qualifier: Qualifier::DS, target: Target::Variable("Lamp".into()), time_ms: 200 },
        ];
        chart.steps[2].actions = vec![Action { qualifier: Qualifier::SL, target: Target::Variable("Lamp".into()), time_ms: 300 }];
        let source = chart.compile("Plant", DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionSfcAct1_Run : BOOL;"));
        assert!(source.contains("ProcerionSfcAct2_Timer : TON;"));
        assert!(source.contains("IF (Fill_X AND NOT Fill_Xp) THEN\n    ProcerionSfcAct1_Run := TRUE;"), "{source}");
        assert!(source.contains("IF ProcerionSfcAct1_Timer.Q THEN\n    Alarm := TRUE;"));
        assert!(source.contains("IF (Fill_X AND Fill_T >= T#200ms) THEN\n    Lamp := TRUE;"), "DS");
        assert!(source.contains("IF ProcerionSfcAct2_Timer.Q THEN\n    Lamp := FALSE;"), "SL");
        // Init's R on Alarm also cancels the waiting SD.
        assert!(source.contains("    Alarm := FALSE;\n    ProcerionSfcAct1_Run := FALSE;\n"), "{source}");
        chart.steps[1].actions[0].target = Target::Code("Count := 0;".into());
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("needs a BOOL variable")));
    }

    #[test]
    fn problems_are_found_before_a_build() {
        let mut chart = plant();
        chart.steps[1].name = "Init".into();
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("Two steps")));
        let mut chart = plant();
        chart.steps[0].initial = false;
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("initial")));
        let mut chart = plant();
        chart.steps[1].actions[0].target = Target::Variable("Count".into());
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("must be BOOL")));
        let mut chart = plant();
        chart.steps[1].actions.push(Action { qualifier: Qualifier::S, target: Target::Variable("Lamp".into()), time_ms: 0 });
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("both set/reset")));
        let mut chart = plant();
        chart.steps[1].actions.push(Action { qualifier: Qualifier::L, target: Target::Code("Count := 0;".into()), time_ms: 0 });
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("needs a time")));
        let mut chart = plant();
        chart.transitions.retain(|t| t.id != 4);
        chart.transitions.retain(|t| t.id != 2);
        assert!(chart.problems(DECLARATIONS).iter().any(|p| p.contains("Fault can never")));
        assert!(plant().compile("Plant", "VAR\n    Fill_X : BOOL;\nEND_VAR").is_err());
    }

    #[test]
    fn step_members_are_rewritten_but_not_inside_strings_or_other_names() {
        let chart = plant();
        assert_eq!(chart.rewrite("Fill.T > T#5s AND mix.x"), "Fill_T > T#5s AND Mix_X");
        assert_eq!(chart.rewrite("Other.T AND Fill.Q"), "Other.T AND Fill.Q");
        assert_eq!(chart.rewrite("Msg := 'Fill.X';"), "Msg := 'Fill.X';");
    }

    #[test]
    fn editing_keeps_ids_and_cleans_up_transitions() {
        let mut chart = plant();
        let id = chart.add_step();
        assert_eq!(chart.step(id).unwrap().name, "Step5");
        chart.add_transition(4, id);
        chart.remove_step(id);
        assert!(chart.transitions.iter().all(|t| !t.to.contains(&id)));
        assert_eq!(chart.transitions.len(), 4);
        chart.remove_step(3);
        // Fill + Mix → Init keeps Fill; Init → Fill + Mix keeps Fill.
        assert!(chart.transitions.iter().all(|t| !t.from.contains(&3) && !t.to.contains(&3)));
        let text = toml::to_string(&plant()).unwrap();
        assert_eq!(toml::from_str::<Chart>(&text).unwrap(), plant());
    }

    /// Builds the plant chart with STruC++ through the runtime's CLI and runs it: Start once,
    /// then the steps go round, Count counts Fill's activations and Lamp follows Fill.
    #[test]
    #[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
    fn the_generated_program_runs_on_the_procerion_runtime() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let runtime = root.join("target/release/procerion-runtime.exe");
        let dir = std::env::temp_dir().join(format!("procerion-sfc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Start stays TRUE: Init → Fill + Mix → (30 ms) → Init → … Fault is never reached.
        let declarations = "VAR\n    Start : BOOL := TRUE;\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\n    Pulse : BOOL;\n    Late : BOOL;\nEND_VAR";
        // SL and SD (phase 2): Pulse on for 20 ms from each Mix, Late set 15 ms after Fill.
        let mut chart = plant();
        chart.steps[2].actions.push(Action { qualifier: Qualifier::SL, target: Target::Variable("Pulse".into()), time_ms: 20 });
        chart.steps[1].actions.push(Action { qualifier: Qualifier::SD, target: Target::Variable("Late".into()), time_ms: 15 });
        let source = chart.compile("Plant", declarations).unwrap();
        std::fs::write(dir.join("Main.st"), &source).unwrap();
        let built = std::process::Command::new(&runtime)
            .arg("build")
            .arg(dir.join("Main.st"))
            .arg(dir.join("out"))
            .args(["--interval-ms", "10"])
            .current_dir(&dir)
            .env("PROCERION_SCRIPTS", root.join("scripts"))
            .output()
            .unwrap();
        assert!(built.status.success(), "{}\n{source}", String::from_utf8_lossy(&built.stderr));
        let paths: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
        let config = serde_json::json!({
            "program": {"library": paths["library"], "debug_map": paths["debug_map"]},
            "io": {"kind": "simulated"}, "run_switch": "none", "status_log_s": 0,
            "retain": {"enabled": false},
        });
        std::fs::write(dir.join("runtime.json"), config.to_string()).unwrap();
        let ran = std::process::Command::new(&runtime)
            .arg("--config")
            .arg(dir.join("runtime.json"))
            .args(["--scans", "100", "--read", "MAININSTANCE.COUNT,MAININSTANCE.FAULT_X,MAININSTANCE.ALARM,MAININSTANCE.LATE"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let result: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
        let count = result["values"]["MAININSTANCE.COUNT"].as_i64().unwrap();
        // 100 scans of 10 ms; a round is Init (1 scan) + Fill/Mix (about 4 scans).
        assert!((10..=50).contains(&count), "Fill became active {count} times: {result}");
        assert_eq!(result["values"]["MAININSTANCE.FAULT_X"], false);
        assert_eq!(result["values"]["MAININSTANCE.ALARM"], false);
        assert_eq!(result["values"]["MAININSTANCE.LATE"], true, "SD set it after Fill, and nothing resets it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds `source` with STruC++ and runs it `scans` cycles of 10 ms on the runtime; the
    /// values of `read`.
    pub(crate) fn run_native(source: &str, scans: u32, read: &str) -> serde_json::Value {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let runtime = root.join("target/release/procerion-runtime.exe");
        // Tests run side by side: each run its own folder.
        static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("procerion-sfc-run-{}-{run}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Main.st"), source).unwrap();
        let built = std::process::Command::new(&runtime)
            .arg("build")
            .arg(dir.join("Main.st"))
            .arg(dir.join("out"))
            .args(["--interval-ms", "10"])
            .current_dir(&dir)
            .env("PROCERION_SCRIPTS", root.join("scripts"))
            .output()
            .unwrap();
        assert!(built.status.success(), "{}\n{source}", String::from_utf8_lossy(&built.stderr));
        let paths: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
        let config = serde_json::json!({
            "program": {"library": paths["library"], "debug_map": paths["debug_map"]},
            "io": {"kind": "simulated"}, "run_switch": "none", "status_log_s": 0,
            "retain": {"enabled": false},
        });
        std::fs::write(dir.join("runtime.json"), config.to_string()).unwrap();
        let ran = std::process::Command::new(&runtime)
            .arg("--config")
            .arg(dir.join("runtime.json"))
            .args(["--scans", &scans.to_string(), "--read", read])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let _ = std::fs::remove_dir_all(&dir);
        serde_json::from_slice::<serde_json::Value>(&ran.stdout).unwrap()["values"].clone()
    }

    #[test]
    fn a_reset_puts_the_chart_back_to_its_initial_step() {
        let mut chart = with_macro();
        chart.reset = "Count >= 3 OR Fill.X AND Start = FALSE".into();
        assert!(chart.problems(DECLARATIONS).is_empty(), "{:?}", chart.problems(DECLARATIONS));
        let source = chart.compile("Plant", DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionSfcReset : BOOL;"));
        let reset = source.find("ProcerionSfcReset := Count >= 3 OR Fill_X AND Start = FALSE;").expect("the reset, with Step.X rewritten");
        assert!(reset < source.find("(* 0. Macro steps *)").unwrap(), "before everything else");
        let block = &source[reset..source.find("(* 0. Macro steps *)").unwrap()];
        for line in ["Init_X := TRUE;", "Fill_X := FALSE;", "Heat_X := FALSE;", "Done_X := FALSE;"] {
            assert!(block.contains(line), "{line} in {block}");
        }
        assert!(!block.contains("Work_X :="), "a macro step follows its steps");
        assert!(source.contains("ProcerionSfcFire1 := Fill_X AND (Fill_T >= T#10ms) AND NOT ProcerionSfcReset;"), "{source}");
        // Without a reset nothing changes.
        assert!(!with_macro().compile("Plant", DECLARATIONS).unwrap().contains("ProcerionSfcReset"));
        // Only the whole chart has one, and PLCopen has none.
        let mut inner = with_macro();
        inner.steps[1].body.as_mut().unwrap().reset = "Start".into();
        assert!(inner.problems(DECLARATIONS).iter().any(|p| p.contains("belongs to the whole chart")));
        assert!(crate::plcopen_sfc::body(&chart, "Plant", DECLARATIONS).unwrap_err().contains("no chart reset"));
        // It is kept in the project file, and left out when empty.
        let text = toml::to_string(&chart).unwrap();
        assert!(text.starts_with("schema_version = 1\nreset = "), "{text}");
        assert_eq!(toml::from_str::<Chart>(&text).unwrap(), chart);
        assert!(!toml::to_string(&with_macro()).unwrap().contains("reset"));
    }

    /// A step with a comment, a dragged position, timed actions and a macro step's body is
    /// saved and read back (TOML wants plain values before tables).
    #[test]
    fn a_chart_with_comments_timed_actions_and_macro_steps_is_saved() {
        let mut chart = with_macro();
        chart.reset = "Start".into();
        chart.steps[0].comment = "Waits".into();
        chart.steps[0].offset = Some([10, 20]);
        chart.steps[0].actions.push(Action { qualifier: Qualifier::L, target: Target::Variable("Lamp".into()), time_ms: 500 });
        chart.steps[0].actions.push(Action { qualifier: Qualifier::N, target: Target::Code("Count := 0;".into()), time_ms: 0 });
        chart.steps[1].comment = "Works".into();
        let body = chart.steps[1].body.as_mut().unwrap();
        body.steps[0].comment = "Fills".into();
        body.steps[0].offset = Some([0, 30]);
        body.transitions[0].comment = "Full".into();
        let text = toml::to_string(&chart).unwrap();
        assert_eq!(toml::from_str::<Chart>(&text).unwrap(), chart, "{text}");
    }

    /// `cargo test sfc::tests::a_reset_runs -- --ignored`.
    #[test]
    #[ignore]
    fn a_reset_runs_on_the_procerion_runtime() {
        let declarations = "VAR\n    Start : BOOL := TRUE;\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR";
        let mut chart = with_macro();
        // From the third round the chart is held in Init: Fill's P1 counts no more.
        chart.reset = "Count >= 3".into();
        let source = chart.compile("Plant", declarations).unwrap();
        let values = run_native(&source, 100, "MAININSTANCE.COUNT,MAININSTANCE.INIT_X,MAININSTANCE.WORK_X,MAININSTANCE.FILL_X,MAININSTANCE.LAMP");
        assert_eq!(values["MAININSTANCE.COUNT"], 3, "{values}");
        assert_eq!(values["MAININSTANCE.INIT_X"], true, "{values}");
        assert_eq!(values["MAININSTANCE.WORK_X"], false, "{values}");
        assert_eq!(values["MAININSTANCE.FILL_X"], false, "{values}");
        assert_eq!(values["MAININSTANCE.LAMP"], false, "Fill's N action ended with it: {values}");
    }

    /// A macro step run on the runtime: `cargo test sfc::tests::a_macro_step_runs -- --ignored`.
    #[test]
    #[ignore]
    fn a_macro_step_runs_on_the_procerion_runtime() {
        let declarations = "VAR\n    Start : BOOL := TRUE;\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR";
        let source = with_macro().compile("Plant", declarations).unwrap();
        // A round: Init (1 scan), Fill (2), Heat (2), Done (1): Count goes up once per round.
        let values = run_native(&source, 100, "MAININSTANCE.COUNT,MAININSTANCE.INIT_X,MAININSTANCE.WORK_X,MAININSTANCE.FILL_X,MAININSTANCE.HEAT_X,MAININSTANCE.DONE_X");
        let count = values["MAININSTANCE.COUNT"].as_i64().unwrap();
        assert!((8..=40).contains(&count), "the macro step went round {count} times: {values}");
        let active = ["INIT", "FILL", "HEAT", "DONE"].iter().filter(|s| values[format!("MAININSTANCE.{s}_X")] == true).count();
        assert_eq!(active, 1, "one step at a time: {values}");
        let inside = ["FILL", "HEAT", "DONE"].iter().any(|s| values[format!("MAININSTANCE.{s}_X")] == true);
        assert_eq!(values["MAININSTANCE.WORK_X"], inside, "Work.X follows the steps inside: {values}");
    }

    /// Two instances of an SFC function block, each with its own chart, built with STruC++
    /// and run on the runtime: `cargo test sfc::tests::two_function_block_instances -- --ignored`.
    #[test]
    #[ignore]
    fn two_function_block_instances_run_their_own_charts() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let runtime = root.join("target/release/procerion-runtime.exe");
        let dir = std::env::temp_dir().join(format!("procerion-sfc-fb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let declarations = "VAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR";
        let block = plant().compile_as(procerion_codegen::PouKind::FunctionBlock, "PlantFb", declarations).unwrap();
        let source = format!("{block}\nPROGRAM Main\nVAR\n    A : PlantFb;\n    B : PlantFb;\n    CountA : DINT;\n    CountB : DINT;\nEND_VAR\nA(Start := TRUE);\nB(Start := FALSE);\nCountA := A.Count;\nCountB := B.Count;\nEND_PROGRAM\n");
        std::fs::write(dir.join("Main.st"), &source).unwrap();
        let built = std::process::Command::new(&runtime)
            .arg("build")
            .arg(dir.join("Main.st"))
            .arg(dir.join("out"))
            .args(["--interval-ms", "10"])
            .current_dir(&dir)
            .env("PROCERION_SCRIPTS", root.join("scripts"))
            .output()
            .unwrap();
        assert!(built.status.success(), "{}\n{source}", String::from_utf8_lossy(&built.stderr));
        let paths: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
        let config = serde_json::json!({
            "program": {"library": paths["library"], "debug_map": paths["debug_map"]},
            "io": {"kind": "simulated"}, "run_switch": "none", "status_log_s": 0,
            "retain": {"enabled": false},
        });
        std::fs::write(dir.join("runtime.json"), config.to_string()).unwrap();
        let ran = std::process::Command::new(&runtime)
            .arg("--config")
            .arg(dir.join("runtime.json"))
            .args(["--scans", "100", "--read", "MAININSTANCE.COUNTA,MAININSTANCE.COUNTB"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let result: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
        let a = result["values"]["MAININSTANCE.COUNTA"].as_i64().unwrap();
        assert!((10..=50).contains(&a), "A's Fill became active {a} times: {result}");
        assert_eq!(result["values"]["MAININSTANCE.COUNTB"], 0, "B never leaves Init");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
