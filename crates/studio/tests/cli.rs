//! `procerion-cli` as a script or an agent runs it: the launcher, Studio without its window, and a
//! project file. Checking, building and running tests need the toolchain (Node.js, STruC++, Zig) and
//! are the ignored test.
#![cfg(feature = "gui")]
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("procerion-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str], input: &str) -> (i32, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_procerion-cli"))
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        (
            output.status.code().unwrap(),
            String::from_utf8(output.stdout).unwrap(),
        )
    }
    fn json(&self, args: &[&str], input: &str) -> Value {
        let (code, text) = self.run(args, input);
        let value: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        assert_eq!(value["ok"], json!(code == 0), "{text}");
        value
    }
    /// The answer of a command that must succeed.
    fn ok(&self, args: &[&str], input: &str) -> Value {
        let value = self.json(args, input);
        assert_eq!(value["ok"], true, "{args:?}: {value:#}");
        value
    }
    fn error(&self, args: &[&str], input: &str) -> String {
        let value = self.json(args, input);
        assert_eq!(value["ok"], false, "{args:?}");
        value["error"].as_str().unwrap().to_owned()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const RAMP: &str = "FUNCTION_BLOCK FB_Ramp\nVAR_INPUT\n    Target : REAL;\nEND_VAR\nVAR_OUTPUT\n    Value : REAL;\nEND_VAR\nValue := MIN(Value + 1.0, Target);\nEND_FUNCTION_BLOCK\n";
const MAIN: &str =
    "PROGRAM Main\nVAR\n    Ramp : FB_Ramp;\nEND_VAR\nRamp(Target := 5.0);\nEND_PROGRAM\n";

#[test]
fn a_project_is_made_and_changed_from_the_command_line() {
    let folder = Folder::new("edit");
    let made = folder.ok(&["new", "Plant.procerion", "--name", "Plant"], "");
    assert_eq!(made["name"], "Plant");
    assert_eq!(made["devices"][0]["model"], "procerion-runtime");
    // Never over a project that is there.
    assert!(folder
        .error(&["new", "Plant.procerion"], "")
        .contains("exists already"));

    folder.ok(
        &[
            "add",
            "Plant.procerion",
            "--kind",
            "function_block",
            "--name",
            "FB_Ramp",
            "--from",
            "-",
        ],
        RAMP,
    );
    let read = folder.ok(&["read", "Plant.procerion", "Main"], "");
    let hash = read["item"]["hash"].as_str().unwrap().to_owned();
    folder.ok(
        &[
            "write",
            "Plant.procerion",
            "Main",
            "--from",
            "-",
            "--hash",
            &hash,
        ],
        MAIN,
    );
    // The text read before that is old now.
    let old = folder.error(
        &[
            "write",
            "Plant.procerion",
            "Main",
            "--from",
            "-",
            "--hash",
            &hash,
        ],
        MAIN,
    );
    assert!(old.contains("changed"), "{old}");
    // A program cannot become another by its text.
    folder.error(&["write", "Plant.procerion", "Main", "--from", "-"], RAMP);
    assert_eq!(
        folder
            .run(&["read", "Plant.procerion", "Main", "--out", "-"], "")
            .1,
        MAIN
    );

    // Used blocks are not removed by accident, and a new name is followed.
    let used = folder.error(&["remove", "Plant.procerion", "FB_Ramp"], "");
    assert!(used.contains("--force"), "{used}");
    let renamed = folder.ok(
        &["rename", "Plant.procerion", "FB_Ramp", "--name", "FB_Slope"],
        "",
    );
    assert_eq!(renamed["item"]["name"], "FB_Slope");
    let main = folder.ok(&["read", "Plant.procerion", "Main"], "");
    assert!(main["text"].as_str().unwrap().contains("Ramp : FB_Slope;"));

    // Two programs in two tasks.
    folder.ok(
        &[
            "add",
            "Plant.procerion",
            "--kind",
            "program",
            "--name",
            "Fast",
        ],
        "",
    );
    let tasks = json!([
        { "name": "Slow", "interval_ms": 100, "calls": [{ "program": "Main", "instance": "Main_1" }] },
        { "name": "Quick", "interval_ms": 10, "priority": 1, "calls": [{ "program": "Fast", "instance": "Fast_1" }] },
    ]);
    folder.ok(
        &["tasks", "Plant.procerion", "--from", "-"],
        &tasks.to_string(),
    );
    folder.ok(
        &["rename", "Plant.procerion", "Fast", "--name", "Faster"],
        "",
    );
    let info = folder.ok(&["info", "Plant.procerion"], "");
    assert_eq!(
        info["devices"][0]["tasks"][0]["calls"][0]["program"],
        "@main"
    );
    assert_eq!(
        info["devices"][0]["tasks"][1]["calls"][0]["program"],
        "Faster"
    );
    let missing = tasks.to_string().replace("Fast\"", "Gone\"");
    assert!(folder
        .error(&["tasks", "Plant.procerion", "--from", "-"], &missing)
        .contains("Gone"));

    // The whole program as ST, and a report.
    let st = folder
        .run(
            &["export", "Plant.procerion", "--format", "st", "--out", "-"],
            "",
        )
        .1;
    assert!(
        st.contains("TASK Quick(INTERVAL := T#10ms, PRIORITY := 1);"),
        "{st}"
    );
    folder.ok(
        &[
            "export",
            "Plant.procerion",
            "--format",
            "html",
            "--out",
            "report.html",
        ],
        "",
    );
    assert!(folder.0.join("report.html").is_file());
}

#[test]
fn a_wrong_command_and_a_wrong_project_are_told_apart() {
    let folder = Folder::new("wrong");
    assert_eq!(folder.run(&["fly"], "").0, 2);
    assert_eq!(folder.run(&["check"], "").0, 2);
    assert_eq!(folder.run(&["check", "none.procerion"], "").0, 1);
    std::fs::write(folder.0.join("broken.procerion"), "not a project").unwrap();
    assert_eq!(folder.run(&["info", "broken.procerion"], "").0, 1);
    let (code, help) = folder.run(&["help"], "");
    assert!(code == 0 && help.contains("procerion-cli <command>"));
}

#[test]
fn a_template_with_diagrams_gives_its_pages() {
    let folder = Folder::new("diagrams");
    folder.ok(
        &[
            "new",
            "Ahu.procerion",
            "--template",
            "org.procerion.ventilation",
        ],
        "",
    );
    let done = folder.ok(&["diagrams", "Ahu.procerion", "--paper", "A4"], "");
    assert_eq!(done["diagrams"], 7);
    assert!(Path::new(done["folder"].as_str().unwrap())
        .join("index.json")
        .is_file());
}

#[test]
#[ignore = "needs Node.js, STruC++, Zig and the runtime for this computer"]
fn a_project_is_checked_built_and_tested() {
    let folder = Folder::new("build");
    folder.ok(&["new", "Plant.procerion"], "");
    let kind = [
        "--kind",
        "function_block",
        "--name",
        "FB_Ramp",
        "--from",
        "-",
    ];
    folder.ok(&[&["add", "Plant.procerion"], &kind[..]].concat(), RAMP);
    folder.ok(&["write", "Plant.procerion", "Main", "--from", "-"], MAIN);
    assert_eq!(
        folder.ok(&["check", "Plant.procerion"], "")["complete"],
        true
    );
    let built = folder.ok(
        &[
            "build",
            "Plant.procerion",
            "--target",
            "linux-arm",
            "--out",
            "p.prcpkg",
        ],
        "",
    );
    assert_eq!(built["target"], "linux-arm");
    assert!(folder.0.join("p.prcpkg").is_file());

    let tests = |last: &str| {
        json!([{ "name": "up", "pou": "FB_Ramp", "cycle_ms": 10, "columns": ["Target", "Value"], "rows": [
            { "at_ms": 0, "values": { "Target": "2.0", "Value": "1.0" } },
            { "at_ms": 30, "values": { "Value": last } },
        ] }])
        .to_string()
    };
    folder.ok(&["tests", "Plant.procerion", "--from", "-"], &tests("2.0"));
    folder.ok(&["test", "Plant.procerion"], "");
    folder.ok(&["tests", "Plant.procerion", "--from", "-"], &tests("9.0"));
    let failed = folder.json(&["test", "Plant.procerion"], "");
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["tests"][0]["failed"][0]["expected"], "9.0");

    let wrong = RAMP.replace("Value + 1.0", "Valu + 1.0");
    folder.ok(
        &["write", "Plant.procerion", "FB_Ramp", "--from", "-"],
        &wrong,
    );
    for command in ["check", "build"] {
        let found = folder.json(&[command, "Plant.procerion"], "");
        assert_eq!(found["ok"], false);
        let at = &found["problems"][0];
        assert_eq!(
            (&at["item"], &at["line"]),
            (&json!("object:1:FB_Ramp"), &json!(8)),
            "{found:#}"
        );
    }
}

/// An assistant's side of `procerion-cli mcp`.
struct Client {
    child: std::process::Child,
    answers: std::io::BufReader<std::process::ChildStdout>,
    next: u64,
}
impl Client {
    fn start(folder: &Folder, project: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_procerion-cli"))
            .args(["mcp", project])
            .current_dir(&folder.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let answers = std::io::BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            answers,
            next: 0,
        }
    }
    fn ask(&mut self, method: &str, params: Value) -> Value {
        use std::io::BufRead;
        self.next += 1;
        let line = json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params });
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
        let mut text = String::new();
        self.answers.read_line(&mut text).unwrap();
        // Every line on stdout is an answer: nothing else may be written there.
        let answer: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        assert_eq!(answer["id"], self.next);
        answer["result"].clone()
    }
    fn call(&mut self, name: &str, arguments: Value) -> Result<String, String> {
        let result = self.ask(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }
    fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let text = self
            .call(name, arguments)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }
    fn end(mut self) {
        drop(self.child.stdin.take());
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
    }
}

#[test]
fn an_agent_makes_a_project_through_mcp() {
    let folder = Folder::new("mcp");
    let mut agent = Client::start(&folder, "Tank.procerion");
    let hello = agent.ask("initialize", json!({ "protocolVersion": "2025-06-18" }));
    assert!(hello["instructions"]
        .as_str()
        .unwrap()
        .contains("describe_format"));
    let tools = agent.ask("tools/list", json!({}));
    let names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in ["search_help", "write_diagram", "write_setup", "build"] {
        assert!(names.contains(&name), "{name}");
    }
    assert!(agent
        .call("list_items", json!({}))
        .unwrap_err()
        .contains("new_project"));
    agent.ok("new_project", json!({ "name": "Tank" }));
    assert!(agent.call("new_project", json!({})).is_err());

    let pump = json!({ "networks": [{ "name": "Pump", "blocks": [
        { "kind": "input", "variable": "Start" },
        { "kind": "output", "variable": "Pump", "inputs": { "IN": { "block": "Start" } } },
    ] }] });
    let made = agent.ok("add_item", json!({ "kind": "program", "name": "Control", "language": "fbd", "declarations": "VAR\n    Start, Pump : BOOL;\nEND_VAR\n", "diagram": pump }));
    assert_eq!(made["problems"], json!([]));
    agent.ok(
        "write_diagram",
        json!({ "item": "Control", "path": "/networks/0/blocks/1/inputs/IN/not", "diagram": true }),
    );
    let st = agent.ok("read_item", json!({ "item": "Control" }));
    assert!(st["text"].as_str().unwrap().contains("NOT"), "{st:#}");
    // A mistake is told, and leaves the project as it was.
    let before = std::fs::read(folder.0.join("Tank.procerion")).unwrap();
    let wrong = agent
        .call(
            "write_diagram",
            json!({ "item": "Control", "path": "/networks/0/blocks/0/kind", "diagram": "inn" }),
        )
        .unwrap_err();
    assert!(wrong.contains("There is no FBD block inn"), "{wrong}");
    assert_eq!(
        std::fs::read(folder.0.join("Tank.procerion")).unwrap(),
        before
    );
    // JSON sent as text is taken too.
    agent.ok("write_setup", json!({ "setup": "alarms", "value": "{\"alarms\": [{\"name\": \"Off\", \"condition\": \"off\", \"variable\": \"Pump\"}]}" }));
    assert_eq!(
        agent.ok(
            "read_setup",
            json!({ "setup": "alarms", "path": "/alarms/0/variable" })
        )["value"],
        "Pump"
    );

    // What something else saved is read, and never written over.
    folder.ok(
        &[
            "write-setup",
            "Tank.procerion",
            "project",
            "--from",
            "-",
            "--path",
            "/customer",
        ],
        "\"Example\"",
    );
    agent.ok(
        "write_setup",
        json!({ "setup": "project", "value": { "site": "North" } }),
    );
    let project = agent.ok("read_setup", json!({ "setup": "project" }));
    assert_eq!(
        (&project["value"]["customer"], &project["value"]["site"]),
        (&json!("Example"), &json!("North"))
    );
    agent.ok(
        "export",
        json!({ "format": "html", "save_as": "report.html" }),
    );
    assert!(folder.0.join("exports/report.html").is_file());
    agent.end();
    // The same is there for a script.
    let diagram = folder.ok(&["diagram", "Tank.procerion", "Control"], "");
    assert_eq!(diagram["language"], "fbd");
    assert!(folder
        .run(&["formats", "fbd"], "")
        .1
        .contains("- ton: IN, PT → Q, ET"));
}

#[test]
#[ignore = "needs Node.js, STruC++, Zig and the runtime for this computer"]
fn an_agent_builds_and_tests_what_it_made() {
    let folder = Folder::new("mcp-build");
    let mut agent = Client::start(&folder, "Tank.procerion");
    agent.ok("new_project", json!({}));
    agent.ok(
        "add_item",
        json!({ "kind": "function_block", "name": "FB_Ramp", "text": RAMP }),
    );
    let ramp = json!({ "networks": [{ "blocks": [
        { "kind": "user_fb", "name": "Slow", "fb": "FB_Ramp", "inputs": { "Target": "5.0" }, "outputs": { "Value": "Level" } },
        { "kind": "ge", "name": "Reached", "type": "REAL", "inputs": { "IN1": { "block": "Slow" }, "IN2": "5.0" }, "outputs": { "OUT": "Full" } },
    ] }] });
    let made = agent.ok("add_item", json!({ "kind": "program", "name": "Fill", "language": "fbd", "declarations": "VAR\n    Level : REAL;\n    Full : BOOL;\nEND_VAR\n", "diagram": ramp }));
    assert_eq!(made["problems"], json!([]), "{made:#}");
    agent.ok("set_tasks", json!({ "tasks": [{ "name": "T", "interval_ms": 100, "calls": [{ "program": "Fill", "instance": "Fill_1" }] }] }));
    agent.ok("write_setup", json!({ "setup": "alarms", "value": { "alarms": [{ "name": "Full", "condition": "on", "variable": "Full" }] } }));
    let hmi = |path: &str| json!([{ "name": "Tank", "design": { "widgets": [{ "x": 0, "y": 0, "width": 200, "height": 100, "preset": { "kind": "numeric", "binding": path } }] } }]);
    agent.ok(
        "write_setup",
        json!({ "setup": "visualizations", "value": hmi("Fill_1.Levle") }),
    );
    let checked = agent.ok("check", json!({}));
    assert_eq!(checked["ok"], true, "{checked:#}");
    let built = agent.ok("build", json!({ "target": "pc" }));
    assert_eq!(built["ok"], true, "{built:#}");
    assert!(
        built["problems"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Fill_1.Levle"),
        "{built:#}"
    );
    let found = agent.ok("variables", json!({ "filter": "level" }));
    assert_eq!(found["variables"][0]["path"], "FILL_1.LEVEL", "{found:#}");
    agent.ok(
        "write_setup",
        json!({ "setup": "visualizations", "value": hmi("Fill_1.Level") }),
    );
    let built = agent.ok(
        "build",
        json!({ "target": "linux-arm", "save_as": "Tank.prcpkg" }),
    );
    assert_eq!(built["problems"], json!([]));
    assert!(folder.0.join("exports/Tank.prcpkg").is_file());
    agent.ok("set_tests", json!({ "tests": [{ "name": "up", "pou": "FB_Ramp", "cycle_ms": 10, "columns": ["Target", "Value"], "rows": [
        { "at_ms": 0, "values": { "Target": "2.0", "Value": "1.0" } }, { "at_ms": 30, "values": { "Value": "2.0" } } ] }] }));
    assert_eq!(agent.ok("run_tests", json!({}))["passed"], 1);
    agent.end();
}

fn example(name: &str) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/st");
    std::fs::read_to_string(folder.join(name)).unwrap()
}

/// A project with the example as its only program, in a task of `ms`.
fn plant(agent: &mut Client, program: &str, ms: u32) {
    agent.ok("write_item", json!({ "item": "Main", "text": program }));
    agent.ok("set_tasks", json!({ "tasks": [{ "name": "T", "interval_ms": ms, "calls": [{ "program": "Main", "instance": "M" }] }] }));
}

#[test]
#[ignore = "needs Node.js, STruC++, Zig and the runtime for this computer"]
fn an_agent_simulates_the_program_and_reads_what_it_did() {
    let folder = Folder::new("mcp-simulate");
    let mut agent = Client::start(&folder, "Tank.procerion");
    agent.ok("new_project", json!({}));
    let tank = "PROGRAM Main\nVAR\n    Start, Fast : BOOL;\n    Level : REAL;\n    State : STRING[10] := 'idle';\n    Wait : TIME := T#2s;\n    Delay : TON;\n    Table : ARRAY[1..3] OF INT;\n    Index : INT := 1;\n    Forever : BOOL;\nEND_VAR\nIF Start THEN Level := Level + 0.1; State := 'filling'; END_IF;\nDelay(IN := Level > 10.0, PT := Wait);\nIF Delay.Q THEN State := 'full'; END_IF;\nTable[Index] := 1;\nWHILE Forever DO Fast := NOT Fast; END_WHILE;\nEND_PROGRAM\n";
    plant(&mut agent, tank, 100);
    agent.ok("write_setup", json!({ "setup": "alarms", "value": { "alarms": [{ "name": "High", "condition": "above", "variable": "Level", "limit": "15.0" }] } }));
    let ran = agent.ok(
        "simulate",
        json!({
            "duration_s": 60, "record": ["Level", "Start"], "watch": ["State"], "points": 4, "save_as": "fill.pscope",
            "steps": [{ "at_s": 10, "set": { "Start": true } }, { "at_s": 5, "set": { "Wait": "T#5s" } }],
        }),
    );
    assert_eq!(ran["ok"], true, "{ran:#}");
    // Filling from 10 s with 1 a second: above 10 at 20 s, and full 5 s later.
    let state = ran["changes"]["M.STATE"]["at"].as_array().unwrap();
    assert_eq!(state[1], json!([10, "filling"]), "{ran:#}");
    assert_eq!(state[2][1], "full");
    assert!(
        (24.8..25.3).contains(&state[2][0].as_f64().unwrap()),
        "{ran:#}"
    );
    assert!(
        (24.8..25.3).contains(&ran["alarms"]["High"]["at"][1][0].as_f64().unwrap()),
        "{ran:#}"
    );
    assert_eq!(ran["table"]["columns"], json!(["s", "M.LEVEL", "M.START"]));
    assert_eq!(ran["table"]["rows"].as_array().unwrap().len(), 4);
    let read = agent.ok(
        "read_recording",
        json!({ "recording": "fill.pscope", "channels": "Level", "from_s": 9, "to_s": 11 }),
    );
    assert_eq!(read["events"][0], json!([10, "write", "M.START := TRUE"]));
    assert!(agent
        .call("read_recording", json!({ "recording": "fil.pscope" }))
        .unwrap_err()
        .contains("fill.pscope"));

    // An error in the program and a loop that never ends are told, and do not hold the server.
    let fault = agent.ok(
        "simulate",
        json!({ "duration_s": 5, "record": ["Level"], "steps": [{ "at_s": 1, "set": { "Index": 7 } }] }),
    );
    assert_eq!(fault["ok"], false);
    assert!(
        fault["fault"].is_string() && fault["simulated_s"] == 1.1,
        "{fault:#}"
    );
    let endless = json!({ "duration_s": 5, "limit_s": 1, "steps": [{ "at_s": 1, "set": { "Forever": true } }] });
    let told = agent.call("simulate", endless).unwrap_err();
    assert!(told.contains("loop"), "{told}");
    let wrong = json!({ "duration_s": 5, "record": ["Levle"] });
    assert!(agent.call("simulate", wrong).unwrap_err().contains("Levle"));
    agent.end();
}

#[test]
#[ignore = "needs the above, and the scope's packages built in packages/"]
fn an_agent_reads_the_scopes_analyses_of_a_simulation() {
    let folder = Folder::new("mcp-analyse");
    let mut agent = Client::start(&folder, "Plant.procerion");
    agent.ok("new_project", json!({}));
    let tools = agent.ok("list_scope_views", json!({}));
    let tool = |package: &str| -> String {
        let list = tools["analyses"].as_array().unwrap();
        let found = list
            .iter()
            .map(|t| t["tool"].as_str().unwrap())
            .find(|t| t.starts_with(package));
        found.unwrap().to_owned()
    };
    for (program, ms, seconds, package, record, expected) in [
        (
            "PidLoop.st",
            100,
            600.,
            "org.procerion.control",
            "Setpoint Measured Output PPart IPart Kp Ti",
            &["84.4 s", "22.00 → 18.00"][..],
        ),
        (
            "PowerSignals.st",
            1,
            10.,
            "org.procerion.power",
            "UL1 UL2 UL3 IL1 IL2 IL3",
            &["226.00 V", "-121.00°", "50.000 Hz", "3.00 %"][..],
        ),
        (
            "AirHandlingUnit.st",
            1000,
            3600.,
            "org.procerion.hvac",
            "T_Out T_Rec T_Sup T_Ext T_Exh RH_Out RH_Ext V_Sup V_Ext P_Sup P_Ext dP_Out dP_Ext",
            &["SFP"][..],
        ),
    ] {
        plant(&mut agent, &example(program), ms);
        let record: Vec<_> = record.split(' ').collect();
        let ran = agent.ok(
            "simulate",
            json!({ "duration_s": seconds, "record": record, "save_as": "run.pscope" }),
        );
        assert_eq!(ran["ok"], true, "{ran:#}");
        let shown = agent.ok(
            "analyse_recording",
            json!({ "recording": "run.pscope", "tool": tool(package) }),
        );
        assert_eq!(shown["ok"], true, "{shown:#}");
        let one = &shown["analyses"][0];
        // What the examples say of themselves.
        let text = one["panels"].to_string();
        for told in expected {
            assert!(text.contains(told), "{told}: {one:#}");
        }
        assert!(one["more_panels"].is_array());
    }
    let curve = json!({ "recording": "run.pscope", "tool": tool("org.procerion.hvac"), "panels": "nothing" });
    assert_eq!(agent.ok("analyse_recording", curve)["ok"], false);
    agent.end();
}
