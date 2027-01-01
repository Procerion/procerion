//! The brewing template with its brew day in SFC (`templates/13-brewing-sfc`, Studio
//! 0.999.210): the project of the Home brewery template (`template_brewing`), with the
//! function block `FB_Brewday` drawn as a sequential function chart instead of a CASE
//! statement. Same interface, same HMI, recipes, alarms and traces. Run with
//! `PROCERION_WRITE_TEMPLATES=1` to write the project file again after a change.
use super::*;
use crate::sfc::{Action, Chart, Qualifier, Step, Target, Transition};

const FOLDER: &str = "../../templates/13-brewing-sfc";
const PROJECT: &str = "BrewingSfc.procerion";
const DECLARATIONS: &str =
    include_str!("../../../templates/13-brewing-sfc/src/FB_Brewday.declarations.st");

pub(crate) fn studio() -> Studio {
    let mut studio = crate::template_brewing::studio();
    let index = studio
        .objects
        .iter()
        .position(|o| o.name == "FB_Brewday")
        .unwrap();
    let owner = studio.objects[index].owner;
    let mut object = objects::Object::new(
        owner,
        "FB_Brewday".into(),
        objects::Kind::FunctionBlock,
        objects::Language::Sfc,
        "BOOL",
    );
    object.declarations = DECLARATIONS.replace("\r\n", "\n");
    object.sfc = chart();
    studio.objects[index] = object;
    let info = studio.project_info.as_mut().unwrap();
    info.name = "Home brewery (SFC)".into();
    // A fixed id here; a project made from the template gets its own.
    info.id = "prj-000000000000000000000000000005fc".into();
    info.description = "The home brewery with its brew day drawn as a sequential function chart (SFC): steps, \
                        transitions, macro steps, a parallel branch and a reset, with a model of the brewery so it \
                        runs with Simulate and no hardware."
        .into();
    studio
}

fn step(id: u32, name: &str, comment: &str, actions: Vec<Action>) -> Step {
    Step {
        id,
        name: name.into(),
        initial: id == 1,
        actions,
        comment: comment.into(),
        body: None,
        offset: None,
    }
}

fn code(qualifier: Qualifier, text: &str) -> Action {
    Action {
        qualifier,
        target: Target::Code(text.trim_start_matches('\n').into()),
        time_ms: 0,
    }
}

fn drive(name: &str) -> Action {
    Action {
        qualifier: Qualifier::N,
        target: Target::Variable(name.into()),
        time_ms: 0,
    }
}

fn transition(id: u32, from: &[u32], to: &[u32], condition: &str, comment: &str) -> Transition {
    Transition {
        id,
        from: from.to_vec(),
        to: to.to_vec(),
        condition: condition.into(),
        comment: comment.into(),
    }
}

/// A new step starts its time and remembers where the temperature began.
fn entry(temperature: &str) -> Action {
    code(
        Qualifier::P1,
        &format!("Counted := 0.0;\nElapsed := 0.0;\nStartTemp := {temperature};"),
    )
}

/// Ready and Done: the heaters and the phases off.
const OFF: &str = "
MashSetpoint := 0.0;
KettleSetpoint := 0.0;
Duration := 0.0;
MashControl(Enable := FALSE);
KettleControl(Enable := FALSE);
MashHeater := FALSE;
MashPower := 0.0;
KettleHeater := FALSE;
KettlePower := 0.0;
PhaseMash := FALSE;
PhaseLauter := FALSE;
PhaseBoil := FALSE;
PhaseChill := FALSE;
StepElapsed := T#0s;
StepRemaining := T#0s;
StepClock := FC_Clock(T#0s);
RemainingClock := StepClock;";

fn ready() -> Step {
    let text = format!(
        "
Step := 0;
StepName := 'Ready';
Message := 'Press Start to begin the brew day';
NextTarget := CONCAT('Strike water ', FC_Temp(StrikeTemp));
Progress := 0.0;
Holding := FALSE;
(* Commands given before the start, and the Abort that brought the chart here. *)
Hold := FALSE;
Next := FALSE;
Confirm := FALSE;
Abort := FALSE;
Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;{OFF}"
    );
    step(
        1,
        "Ready",
        "Waits for Start; Abort brings the chart back here",
        vec![code(Qualifier::N, &text)],
    )
}

/// A mash rest: its time counts while the mash is within 1 degree of its temperature.
fn rest(id: u32, n: u32) -> Step {
    let text = format!(
        "
Step := {step};
StepName := 'Mash rest {n}';
Message := 'Mash rest';
MashSetpoint := Rest{n}Temp;
KettleSetpoint := 0.0;
Duration := TIME_TO_REAL(Rest{n}Time) / 1000.0;
IF ABS(MashTemperature - Rest{n}Temp) <= 1.0 AND NOT Holding THEN
    Counted := Counted + Seconds;
ELSIF MashTemperature < Rest{n}Temp - 1.0 THEN
    Message := 'Heating to the rest';
END_IF;
Progress := 0.0;
IF Duration > 0.0 THEN
    Progress := Counted / Duration * 100.0;
END_IF;
NextTarget := CONCAT('Mash out ', FC_Temp(MashOutTemp));",
        step = n + 2
    );
    step(
        id,
        &format!("Rest{n}"),
        &format!("Mash rest {n}; with time 0 it passes at once"),
        vec![
            entry("MashTemperature"),
            code(Qualifier::N, &text),
            drive("Pump"),
        ],
    )
}

fn mash() -> Chart {
    let strike = "
Step := 1;
StepName := 'Strike water';
Message := 'Heating the strike water';
MashSetpoint := StrikeTemp;
KettleSetpoint := 0.0;
Duration := 0.0;
Progress := 0.0;
IF StrikeTemp > StartTemp THEN
    Progress := (MashTemperature - StartTemp) / (StrikeTemp - StartTemp) * 100.0;
END_IF;
NextTarget := 'Mash in: add the grain';";
    let mash_in = "
Step := 2;
StepName := 'Mash in';
Message := 'Add the grain, then confirm';
MashSetpoint := StrikeTemp;
KettleSetpoint := 0.0;
Duration := 0.0;
Progress := 100.0;
NextTarget := CONCAT('Mash rest ', FC_Temp(Rest1Temp));";
    let mash_out = "
Step := 6;
StepName := 'Mash out';
Message := 'Mash out';
MashSetpoint := MashOutTemp;
KettleSetpoint := 0.0;
Duration := TIME_TO_REAL(MashOutTime) / 1000.0;
IF MashTemperature >= MashOutTemp - 1.0 AND NOT Holding THEN
    Counted := Counted + Seconds;
END_IF;
Progress := 0.0;
IF Duration > 0.0 THEN
    Progress := Counted / Duration * 100.0;
END_IF;
NextTarget := 'Lauter to the kettle';";
    let done = "Counted >= Duration OR Skip";
    Chart {
        uid: String::new(), schema_version: 1,
        reset: String::new(),
        steps: vec![
            step(
                1,
                "StrikeWater",
                "Heats the strike water in the mash tun",
                vec![
                    entry("MashTemperature"),
                    code(Qualifier::N, strike),
                    drive("Pump"),
                ],
            ),
            step(
                2,
                "MashIn",
                "The operator adds the grain",
                vec![code(Qualifier::N, mash_in), drive("Waiting")],
            ),
            rest(3, 1),
            rest(4, 2),
            rest(5, 3),
            step(
                6,
                "MashOut",
                "Raises the mash to stop the enzymes",
                vec![
                    entry("MashTemperature"),
                    code(Qualifier::N, mash_out),
                    drive("Pump"),
                ],
            ),
        ],
        transitions: vec![
            transition(
                1,
                &[1],
                &[2],
                "MashTemperature >= StrikeTemp - 0.3 OR Skip",
                "At strike temperature",
            ),
            transition(2, &[2], &[3], "Confirmed OR Skip", "The grain is in"),
            transition(3, &[3], &[4], done, "A rest with time 0 passes at once"),
            transition(4, &[4], &[5], done, ""),
            transition(5, &[5], &[6], done, ""),
        ],
    }
}

/// The boil's setpoint and time, for the boil and while a hop addition waits.
const BOILING: &str = "
Step := 9;
StepName := 'Boil';
MashSetpoint := 0.0;
KettleSetpoint := 100.0;
Duration := TIME_TO_REAL(BoilTime) / 1000.0;
IF NOT Holding THEN
    Counted := Counted + Seconds;
END_IF;
BoilLeft := Duration - Counted;
Progress := 0.0;
IF Duration > 0.0 THEN
    Progress := Counted / Duration * 100.0;
END_IF;
NextTarget := CONCAT('Chill to ', FC_Temp(ChillTemp));";

fn boil() -> Chart {
    let heat = "
Step := 8;
StepName := 'Heat to boil';
Message := 'Heating the wort to the boil';
MashSetpoint := 0.0;
KettleSetpoint := 100.0;
Duration := 0.0;
Progress := 0.0;
IF 99.0 > StartTemp THEN
    Progress := (KettleTemperature - StartTemp) / (99.0 - StartTemp) * 100.0;
END_IF;
NextTarget := CONCAT('Boil ', DINT_TO_STRING(TIME_TO_DINT(BoilTime) / 60000));
NextTarget := CONCAT(NextTarget, ' min');";
    let boiling = format!(
        "{BOILING}
Message := 'Boiling';
(* A hop addition is due when the boil has this much left. *)
HopDue := FALSE;
IF HopsDone = 0 AND Hop1At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop1At) / 1000.0 THEN
    HopDue := TRUE;
    HopNumber := 1;
ELSIF HopsDone <= 1 AND Hop2At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop2At) / 1000.0 THEN
    HopDue := TRUE;
    HopNumber := 2;
ELSIF HopsDone <= 2 AND Hop3At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop3At) / 1000.0 THEN
    HopDue := TRUE;
    HopNumber := 3;
END_IF;"
    );
    let add_hop = format!(
        "{BOILING}
Message := CONCAT('Add hop addition ', INT_TO_STRING(HopNumber));
Message := CONCAT(Message, ', then confirm');"
    );
    let end = "
StepName := 'Boil';
Message := 'The boil is over';";
    Chart {
        uid: String::new(), schema_version: 1,
        reset: String::new(),
        steps: vec![
            step(
                1,
                "HeatToBoil",
                "Heats the wort in the kettle",
                vec![
                    entry("KettleTemperature"),
                    code(Qualifier::N, heat),
                    // The boil's time starts when the wort boils.
                    code(
                        Qualifier::P0,
                        "Counted := 0.0;\nElapsed := 0.0;\nHopsDone := 0;",
                    ),
                ],
            ),
            step(
                2,
                "Boiling",
                "Boils for the boil time; its time goes on while a hop addition waits",
                vec![code(Qualifier::N, &boiling)],
            ),
            step(
                3,
                "AddHop",
                "A hop addition is due: the operator adds it and confirms",
                vec![
                    code(Qualifier::N, &add_hop),
                    drive("Waiting"),
                    drive("HopAlert"),
                    code(Qualifier::P0, "HopsDone := HopNumber;"),
                ],
            ),
            step(
                4,
                "BoilEnd",
                "The boil is over",
                vec![code(Qualifier::N, end)],
            ),
        ],
        transitions: vec![
            transition(
                1,
                &[1],
                &[2],
                "KettleTemperature >= 99.0 OR Skip",
                "It boils",
            ),
            transition(2, &[2], &[3], "HopDue", "A hop addition first"),
            transition(
                3,
                &[2],
                &[4],
                "Counted >= Duration OR Skip",
                "The boil time is over",
            ),
            transition(4, &[3], &[2], "Confirmed OR Skip", "The hops are in"),
        ],
    }
}

/// After the steps' code (Supervise is last in the step list): the commands, the step's time
/// and clock, the phases and the heaters.
const SUPERVISE: &str = "
Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;
(* The commands, for this cycle's transitions. *)
Confirmed := Confirm;
Confirm := FALSE;
Skip := Next;
Next := FALSE;
IF Hold THEN
    Hold := FALSE;
    Holding := NOT Holding;
END_IF;
IF Start THEN
    Start := FALSE;
    Holding := FALSE;
END_IF;
IF NOT Holding THEN
    Elapsed := Elapsed + Seconds;
END_IF;
Progress := LIMIT(0.0, Progress, 100.0);
StepElapsed := REAL_TO_TIME(Elapsed * 1000.0);
StepRemaining := T#0s;
IF Duration > 0.0 THEN
    StepRemaining := REAL_TO_TIME(MAX(Duration - Counted, 0.0) * 1000.0);
END_IF;
StepClock := FC_Clock(StepElapsed);
RemainingClock := FC_Clock(StepRemaining);
IF Holding THEN
    Message := 'On hold: press Hold again or Start to go on';
END_IF;
(* The phase for the HMI's step list. *)
PhaseMash := Mash.X;
PhaseLauter := Lauter.X;
PhaseBoil := Boil.X;
PhaseChill := Chill.X OR Transfer.X;
(* The heaters: the mash tun's while there is a mash setpoint, the kettle's at a rolling boil
   with the boil power once it boils. *)
MashControl(Enable := MashSetpoint > 0.0, Temperature := MashTemperature, Setpoint := MashSetpoint,
            CycleTime := CycleTime, Speed := Speed);
MashHeater := MashControl.Heater;
MashPower := MashControl.Power;
KettleControl(Enable := KettleSetpoint > 0.0, Temperature := KettleTemperature, Setpoint := KettleSetpoint + 2.0,
              MaxPower := SEL(Boiling.X OR AddHop.X, 100.0, BoilPower), CycleTime := CycleTime, Speed := Speed);
KettleHeater := KettleControl.Heater;
KettlePower := KettleControl.Power;";

pub(crate) fn chart() -> Chart {
    let lauter = "
Step := 7;
StepName := 'Lauter';
Message := 'Sparge and run off to the kettle, then confirm';
MashSetpoint := 0.0;
KettleSetpoint := 0.0;
Duration := 0.0;
Progress := 100.0;
NextTarget := 'Heat to boil';";
    let chill = "
Step := 10;
StepName := 'Chill';
Message := 'Chilling the wort';
MashSetpoint := 0.0;
KettleSetpoint := 0.0;
Duration := 0.0;
(* On hold the chiller stops too. *)
IF Holding THEN
    ChillValve := FALSE;
    Pump := FALSE;
END_IF;
Progress := 0.0;
IF StartTemp > ChillTemp THEN
    Progress := (StartTemp - KettleTemperature) / (StartTemp - ChillTemp) * 100.0;
END_IF;
NextTarget := 'Transfer to the fermenter';";
    let transfer = "
Step := 11;
StepName := 'Transfer';
Message := 'Transfer to the fermenter and pitch the yeast, then confirm';
MashSetpoint := 0.0;
KettleSetpoint := 0.0;
Duration := 0.0;
Progress := 100.0;
NextTarget := 'Fermentation';";
    let done = format!(
        "
Step := 12;
StepName := 'Done';
Message := 'Brew day complete; fermentation has started';
NextTarget := 'Clean up';
Progress := 100.0;{OFF}"
    );
    let mut mash = step(
        2,
        "Mash",
        "Strike water, mash in, the rests and mash out",
        Vec::new(),
    );
    mash.body = Some(self::mash());
    let mut boil = step(
        4,
        "Boil",
        "Heat to boil, the boil and the hop additions",
        Vec::new(),
    );
    boil.body = Some(self::boil());
    Chart {
        uid: String::new(), schema_version: 1,
        reset: "Abort".into(),
        steps: vec![
            ready(),
            mash,
            step(
                3,
                "Lauter",
                "Sparge and run off to the kettle",
                vec![code(Qualifier::N, lauter), drive("Pump"), drive("Waiting")],
            ),
            boil,
            step(
                5,
                "Chill",
                "Chills the wort through the chiller",
                vec![
                    entry("KettleTemperature"),
                    drive("Pump"),
                    drive("ChillValve"),
                    code(Qualifier::N, chill),
                ],
            ),
            step(
                6,
                "Transfer",
                "The operator transfers the wort and pitches the yeast",
                vec![code(Qualifier::N, transfer), drive("Waiting")],
            ),
            step(
                7,
                "Supervise",
                "Runs beside the brew: commands, time, heaters",
                vec![drive("Running"), code(Qualifier::N, SUPERVISE)],
            ),
            step(
                8,
                "Done",
                "The brew day is over",
                vec![
                    code(Qualifier::N, &done),
                    Action {
                        qualifier: Qualifier::P1,
                        target: Target::Variable("Transferred".into()),
                        time_ms: 0,
                    },
                ],
            ),
        ],
        transitions: vec![
            transition(
                1,
                &[1],
                &[2, 7],
                "Start",
                "Start the brew day, and Supervise beside it",
            ),
            transition(
                2,
                &[2],
                &[3],
                "Counted >= Duration OR Skip",
                "Mash out is over",
            ),
            transition(
                3,
                &[3],
                &[4],
                "Confirmed OR Skip",
                "The wort is in the kettle",
            ),
            transition(4, &[4], &[5], "TRUE", ""),
            transition(
                5,
                &[5],
                &[6],
                "KettleTemperature <= ChillTemp OR Skip",
                "Chilled",
            ),
            transition(6, &[6, 7], &[8], "Confirmed OR Skip", "In the fermenter"),
            transition(7, &[8], &[1], "Start", "Start again"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER)
    }

    /// The template's project file is what its sources make; with
    /// `PROCERION_WRITE_TEMPLATES=1` it is written again.
    #[test]
    fn the_template_project_is_in_step_with_its_sources() {
        let studio = studio();
        let text = studio.project_text().unwrap();
        let file = folder().join(PROJECT);
        if std::env::var_os("PROCERION_WRITE_TEMPLATES").is_some() {
            std::fs::write(&file, &text).unwrap();
        }
        let saved = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(saved == text, "templates/13-brewing-sfc/{PROJECT} is not in step with its sources: run the test with PROCERION_WRITE_TEMPLATES=1");
    }

    #[test]
    fn the_chart_builds_with_the_same_interface_as_the_st_block() {
        let studio = studio();
        let object = studio
            .objects
            .iter()
            .find(|o| o.name == "FB_Brewday")
            .unwrap();
        assert!(
            object.sfc.problems(&object.declarations).is_empty(),
            "{:?}",
            object.sfc.problems(&object.declarations)
        );
        let source = object.sfc_source().unwrap();
        assert!(source.starts_with("FUNCTION_BLOCK FB_Brewday\n"));
        assert!(source.contains("ProcerionSfcReset := Abort;"));
        // Supervise's code runs after the steps' code.
        assert!(
            source.find("Confirmed := Confirm;").unwrap()
                > source.find("StepName := 'Transfer';").unwrap()
        );
        // The inputs and outputs are the ST block's, word for word.
        let interface = |text: &str| -> String {
            let text = text.replace("\r\n", "\n");
            text[text.find("VAR_INPUT").unwrap()..text.find("\nVAR\n").unwrap()].to_string()
        };
        assert_eq!(
            interface(include_str!(
                "../../../templates/11-brewing/src/FB_Brewday.st"
            )),
            interface(&object.declarations)
        );
        let built = studio.configured_build_source().unwrap();
        assert!(
            built.contains("FUNCTION_BLOCK FB_Brewday"),
            "the chart is in the build"
        );
    }

    #[test]
    fn the_design_and_the_alarms_are_valid() {
        let studio = studio();
        let info = studio.project_info.as_ref().unwrap();
        info.validate().unwrap();
        info.visualizations[0].design.validate().unwrap();
        let alarms = studio.instances[0].runtime.alarms.as_ref().unwrap();
        assert!(alarms.problems().is_empty(), "{:?}", alarms.problems());
    }

    /// Opened from the template: a new project with no path and an id of its own.
    #[test]
    fn a_project_made_from_the_template_is_new_and_unsaved() {
        let template = project_templates::Template::load(&folder().join("template.toml")).unwrap();
        let mut studio = studio();
        let prepared = template
            .prepare(
                &project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.pending_new = true;
        studio.pending_template = Some(prepared);
        studio.finish_project_change();
        assert!(studio.project_path.is_none(), "{}", studio.project_message);
        let info = studio.project_info.as_ref().unwrap();
        assert_ne!(info.id, "prj-000000000000000000000000000005fc");
        let object = studio
            .objects
            .iter()
            .find(|o| o.name == "FB_Brewday")
            .unwrap();
        assert_eq!(object.language, objects::Language::Sfc);
        assert_eq!(object.sfc, chart());
    }

    /// The brew day run on the Procerion runtime with the brewery's model, a test operator
    /// confirming each wait: it goes through every step to the fermentation, and Abort brings
    /// it back to Ready. `cargo test template_brewing_sfc -- --ignored` with
    /// PROCERION_COMPILER and PROCERION_VCVARS.
    #[test]
    #[ignore]
    fn the_brew_day_runs_on_the_procerion_runtime() {
        let run = |extra: &str, scans: u32| {
            let mut studio = studio();
            studio.source = studio
                .source
                .replace("SimulationSpeed : REAL := 30.0;", "SimulationSpeed : REAL := 600.0;\n    TestStarted : BOOL;\n    Scans : DINT;\n    HopsSeen : INT;\n    MashRests : INT;\n    LastStep : INT;")
                .replace(
                    "END_PROGRAM",
                    &format!(
                        "IF NOT TestStarted THEN Brewday.Start := TRUE; TestStarted := TRUE; END_IF;\nIF Brewday.Waiting THEN Brewday.Confirm := TRUE; END_IF;\nIF Brewday.HopAlert AND Brewday.HopNumber > HopsSeen THEN HopsSeen := Brewday.HopNumber; END_IF;\nIF Brewday.Step <> LastStep AND Brewday.Step >= 3 AND Brewday.Step <= 5 THEN MashRests := MashRests + 1; END_IF;\nLastStep := Brewday.Step;\nScans := Scans + 1;\n{extra}\nEND_PROGRAM"
                    ),
                );
            let source = studio.configured_build_source().unwrap();
            let read = [
                "Brewday.Step",
                "Fermentation.Phase",
                "Brewday.Running",
                "Brewday.Holding",
                "HopsSeen",
                "MashRests",
                "Brewday.MashHeater",
                "Brewday.KettlePower",
            ]
            .iter()
            .map(|p| format!("MAININSTANCE.{}", p.to_uppercase()))
            .collect::<Vec<_>>()
            .join(",");
            crate::sfc::tests::run_native(&source, scans, &read)
        };
        let value = |values: &serde_json::Value, p: &str| {
            values[format!("MAININSTANCE.{}", p.to_uppercase())].clone()
        };
        let values = run("", 1500);
        assert_eq!(value(&values, "Brewday.Step"), 12, "{values}");
        assert_eq!(value(&values, "Fermentation.Phase"), 2, "{values}");
        assert_eq!(
            value(&values, "HopsSeen"),
            2,
            "hop additions 1 and 2 of the recipe: {values}"
        );
        assert_eq!(
            value(&values, "MashRests"),
            3,
            "rests 2 and 3 have no time and pass in a cycle each: {values}"
        );
        assert_eq!(value(&values, "Brewday.Running"), false, "{values}");
        // Abort in the middle of the mash: back to Ready, heaters off.
        let values = run("IF Scans = 60 THEN Brewday.Abort := TRUE; END_IF;", 200);
        assert_eq!(value(&values, "Brewday.Step"), 0, "{values}");
        assert_eq!(value(&values, "Brewday.Running"), false, "{values}");
        assert_eq!(value(&values, "Brewday.MashHeater"), false, "{values}");
        // Hold: the step stays, Start goes on.
        let values = run("IF Scans = 40 THEN Brewday.Hold := TRUE; END_IF;", 200);
        assert_eq!(value(&values, "Brewday.Holding"), true, "{values}");
        assert_eq!(value(&values, "Brewday.Running"), true, "{values}");
    }

    /// The chart as SVG pictures in PROCERION_UI_PREVIEW: the top chart and both macro steps.
    #[test]
    #[ignore]
    fn write_previews_of_the_chart() {
        let folder = crate::ui_preview::folder().expect("PROCERION_UI_PREVIEW");
        let object = studio()
            .objects
            .into_iter()
            .find(|o| o.name == "FB_Brewday")
            .unwrap();
        for (file, path) in [
            ("brewday-sfc.svg", vec![]),
            ("brewday-sfc-mash.svg", vec![2_u32]),
            ("brewday-sfc-boil.svg", vec![4_u32]),
        ] {
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, crate::theme::Theme::Dark);
            let id = egui::Id::unique("brewday-preview");
            ctx.data_mut(|d| d.insert_temp(id.with("sfc-path"), path.clone()));
            let mut chart = object.sfc.clone();
            let svg = crate::ui_preview::render(&ctx, egui::vec2(1500., 1100.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::sfc_ui::show(ui, &mut chart, &object.declarations, true, id)
                });
            });
            std::fs::write(folder.join(file), svg).unwrap();
        }
    }
}
