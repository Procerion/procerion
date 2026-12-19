use procerion_mcp::Server;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};

fn request(server: &mut Server, method: &str, params: Value) -> Value {
    let reply = server
        .handle(&json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}))
        .expect("a reply");
    assert_eq!(reply["id"], 7);
    reply
}

fn tool(server: &mut Server, name: &str, arguments: Value) -> (String, bool) {
    let reply = request(server, "tools/call", json!({"name": name, "arguments": arguments}));
    let result = &reply["result"];
    (
        result["content"][0]["text"].as_str().unwrap().to_string(),
        result["isError"].as_bool().unwrap_or(false),
    )
}

#[test]
fn initialize_negotiates_the_version_and_offers_tools_and_resources() {
    let mut server = Server::default();
    let reply = request(
        &mut server,
        "initialize",
        json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
    );
    let result = &reply["result"];
    assert_eq!(result["protocolVersion"], "2025-03-26");
    assert!(result["capabilities"]["tools"].is_object());
    assert!(result["capabilities"]["resources"].is_object());
    assert_eq!(result["serverInfo"]["name"], "procerion-mcp");
    let unknown = request(&mut server, "initialize", json!({"protocolVersion": "1999-01-01"}));
    assert_eq!(unknown["result"]["protocolVersion"], "2025-06-18");
    // Notifications get no reply.
    assert!(server
        .handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .is_none());
    let tools = request(&mut server, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["search_help", "read_help_page", "get_example", "list_help_topics", "list_templates", "read_template"]
    );
    assert_eq!(request(&mut server, "ping", Value::Null)["result"], json!({}));
    let missing = request(&mut server, "tools/missing", json!({}));
    assert_eq!(missing["error"]["code"], -32601);
}

#[test]
fn the_tools_answer_with_the_help_content() {
    let mut server = Server::default();
    let (hits, error) = tool(&mut server, "search_help", json!({"query": "TON"}));
    assert!(!error);
    assert!(hits.starts_with("- TIMERS · "), "{hits}");

    // A keyword opens its page; links and examples are expanded.
    let (page, error) = tool(&mut server, "read_help_page", json!({"id": "ton", "language": "nb"}));
    assert!(!error);
    assert!(page.starts_with("# TON, TOF og TP"), "{page}");
    assert!(page.contains("```iecst\nPROGRAM Main"), "{page}");
    assert!(!page.contains("@insert") && !page.contains("{{example"), "{page}");
    let (studio, _) = tool(&mut server, "read_help_page", json!({"id": "GETTING_STARTED"}));
    assert!(studio.contains("(page WATCH)"), "{studio}");
    assert!(!studio.contains("[["), "{studio}");

    let (example, error) = tool(&mut server, "get_example", json!({"name": "TON"}));
    assert!(!error);
    assert!(example.contains("OnDelay(IN := Start, PT := T#5S);"), "{example}");
    assert!(example.contains("Values meant to be filled in: T#5S"), "{example}");
    assert!(!example.contains("@fields"), "{example}");

    let (topics, _) = tool(&mut server, "list_help_topics", json!({"language": "de"}));
    assert!(topics.contains("- DEVICE_VIEW · Gerätesicht und E/A-Zuordnung"), "{topics}");
    assert!(topics.contains("## Examples"), "{topics}");

    let (text, error) = tool(&mut server, "read_help_page", json!({"id": "NOPE"}));
    assert!(error && text.contains("search_help"), "{text}");
    let (text, error) = tool(&mut server, "search_help", json!({"query": "x", "language": "sv"}));
    assert!(error && text.contains("Unknown language"), "{text}");
    let unknown = request(&mut server, "tools/call", json!({"name": "write_project"}));
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn resources_list_pages_and_examples_and_read_them() {
    let mut server = Server::default();
    let list = request(&mut server, "resources/list", json!({}));
    let uris: Vec<&str> = list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"procerion-help://en/TIMERS"));
    assert!(uris.contains(&"procerion-help://examples/CASE"));
    let page = request(&mut server, "resources/read", json!({"uri": "procerion-help://fr/KNX_SETUP"}));
    let content = &page["result"]["contents"][0];
    assert_eq!(content["mimeType"], "text/markdown");
    assert!(content["text"].as_str().unwrap().starts_with("# KNX"));
    let example = request(&mut server, "resources/read", json!({"uri": "procerion-help://examples/CASE"}));
    assert!(example["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("CASE Step OF"));
    for uri in ["procerion-help://en/../secret", "file:///etc/passwd", "procerion-help://xx/TIMERS"] {
        let missing = request(&mut server, "resources/read", json!({"uri": uri}));
        assert_eq!(missing["error"]["code"], -32002, "{uri}");
    }
}

#[test]
fn bad_input_gets_json_rpc_errors() {
    let mut server = Server::default();
    assert_eq!(server.handle_text("{not json").unwrap()["error"]["code"], -32700);
    let batch = server
        .handle_text(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/initialized"}]"#)
        .unwrap();
    assert_eq!(batch.as_array().unwrap().len(), 1);
    assert_eq!(
        server.handle_text(r#"{"jsonrpc":"2.0","id":2}"#).unwrap()["error"]["code"],
        -32600
    );
}

#[test]
fn the_program_speaks_mcp_over_stdio() {
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-mcp"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    for (message, expect) in [
        (r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#, Some("2025-06-18")),
        (r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, None),
        (r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"read_help_page","arguments":{"id":"CASE"}}}"#, Some("CASE Step OF")),
    ] {
        writeln!(stdin, "{message}").unwrap();
        if let Some(expect) = expect {
            line.clear();
            stdout.read_line(&mut line).unwrap();
            assert!(line.contains(expect), "{line}");
            assert!(serde_json::from_str::<Value>(&line).is_ok());
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

/// A small project file with two devices, a GVL with located variables, an FBD program and a
/// connection full of things that must never be shown.
const PROJECT: &str = r#"schema_version = 16
main = "PROGRAM Main\r\nVAR\r\n    Old : BOOL;\r\nEND_VAR\r\nEND_PROGRAM\r\n"
dialect = "portable"

[information]
name = "Pump station"
customer = "Test customer"

[connection]
name = "Lab"
endpoint = "tls://10.9.8.7:7400"
username = "operator-secret-user"
ca_pem = "-----BEGIN CERTIFICATE-----SECRETPEM"

[[devices]]
main = "PROGRAM Main\nVAR\n    Speed : REAL;\nEND_VAR\nSpeed := Setpoint * 2.0;\nIO.Pump := Speed > 0.0;\nEND_PROGRAM\n"
id = 1
name = "Station A"
package = "org.procerion.runtime"
model = "procerion-runtime"

[devices.task]
interval_ms = 20

[devices.connection]
endpoint = "tls://10.9.8.7:7400"
username = "operator-secret-user"
password = "hunter2-secret"

[[devices.remote_io]]
id = 1
name = "Coupler 1"
definition = "org.procerion.wago-750-362"
protocol = "modbus-tcp"
unit = 1

[[devices.remote_io.modules]]
slot = 1
model = "DI 2 (0x8201)"

[devices.knx]
mode = "tunnel"
host = "192.168.1.50"
api_token = "knx-secret-token"

[[devices]]
main = "PROGRAM Main\nEND_PROGRAM\n"
id = 2
name = "Station B"
package = "org.procerion.runtime"
model = "procerion-runtime"

[devices.connection]
endpoint = "tls://10.9.8.6:7400"

[[objects]]
owner = 1
name = "IO"
kind = "Gvl"
language = "St"
source = "VAR_GLOBAL\n    Pump AT %QX0.0 : BOOL;\n    Setpoint : REAL := 1.5;\n    Start AT %IX0.0 : BOOL; (* start button *)\nEND_VAR\n"
declarations = ""

[objects.fbd]
schema_version = 2

[[objects]]
owner = 1
name = "Alarms"
kind = "Program"
language = "Fbd"
source = ""
declarations = "VAR\n    Alarm : BOOL;\nEND_VAR\n"

[objects.fbd]
schema_version = 2

[[objects.fbd.networks]]
id = 1
name = "Pump alarm"
comment = "Speed too high"

[objects.fbd.networks.graph]
expression = "Alarm := Speed > 90.0"
"#;

fn project_server(name: &str, text: &str) -> (Server, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("procerion-mcp-{}-{name}.procerion", std::process::id()));
    std::fs::write(&path, text).unwrap();
    (Server::with_project(&path), path)
}

#[test]
fn a_project_is_read_without_its_connections() {
    let (mut server, path) = project_server("read", PROJECT);
    let tools = request(&mut server, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.ends_with(&["project_overview", "read_object", "list_io", "find_symbol"]), "{names:?}");
    let init = request(&mut server, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert!(init["result"]["instructions"].as_str().unwrap().contains("project_overview"));

    let mut everything = String::new();
    let (overview, error) = tool(&mut server, "project_overview", json!({}));
    assert!(!error, "{overview}");
    for expected in ["Pump station", "Test customer", "Station A", "task every 20 ms", "1 remote coupler(s) with 1 module(s)", "KNX", "IO · GVL · ST · Station A", "Alarms · Program · FBD · Station A", "saved file"] {
        assert!(overview.contains(expected), "{expected}: {overview}");
    }
    assert!(!overview.contains("Old : BOOL"), "the project Main is replaced by the devices' Main");
    everything += &overview;

    let (ambiguous, error) = tool(&mut server, "read_object", json!({"name": "main"}));
    assert!(error && ambiguous.contains("Station A") && ambiguous.contains("Station B"), "{ambiguous}");
    let (main, error) = tool(&mut server, "read_object", json!({"name": "main", "device": "station a"}));
    assert!(!error && main.contains("Speed := Setpoint * 2.0;"), "{main}");
    let (alarms, error) = tool(&mut server, "read_object", json!({"name": "Alarms"}));
    assert!(!error && alarms.contains("Alarm : BOOL") && alarms.contains("Pump alarm") && alarms.contains("FBD networks (JSON)"), "{alarms}");
    let (missing, error) = tool(&mut server, "read_object", json!({"name": "Nope"}));
    assert!(error && missing.contains("Objects: Main, Main, IO, Alarms"), "{missing}");
    everything += &main;
    everything += &alarms;

    let (io, error) = tool(&mut server, "list_io", json!({}));
    assert!(!error, "{io}");
    for expected in ["Coupler 1", "slot 1: DI 2 (0x8201)", "192.168.1.50", "Pump AT %QX0.0 : BOOL;  (IO on Station A)", "Start AT %IX0.0"] {
        assert!(io.contains(expected), "{expected}: {io}");
    }
    assert!(io.contains("Device Station B") && io.contains("no I/O configured"));
    everything += &io;

    let (uses, error) = tool(&mut server, "find_symbol", json!({"name": "speed"}));
    assert!(!error, "{uses}");
    assert!(uses.contains("Main on Station A:3:") && uses.contains("Main on Station A:5: Speed := Setpoint * 2.0;"), "{uses}");
    assert!(uses.contains("Mentioned in: Alarms on Station A (FBD networks)"), "{uses}");
    let (setpoint, _) = tool(&mut server, "find_symbol", json!({"name": "Setpoint"}));
    assert!(setpoint.contains("IO on Station A:3:"), "{setpoint}");
    let (none, error) = tool(&mut server, "find_symbol", json!({"name": "Spee"}));
    assert!(!error && none.contains("does not occur"), "{none}");
    let (bad, error) = tool(&mut server, "find_symbol", json!({"name": "a b"}));
    assert!(error, "{bad}");
    everything += &uses;

    for secret in ["10.9.8.7", "operator-secret-user", "hunter2", "SECRETPEM", "knx-secret-token", "api_token"] {
        assert!(!everything.contains(secret), "{secret} leaked");
    }

    // The file is read again on every call.
    std::fs::write(&path, PROJECT.replace("Pump station", "Renamed station")).unwrap();
    assert!(tool(&mut server, "project_overview", json!({})).0.contains("Renamed station"));
    // A broken file says where, without quoting it.
    std::fs::write(&path, "schema_version = 16\nmain = \"hunter2-secret\nbroken").unwrap();
    let (broken, error) = tool(&mut server, "project_overview", json!({}));
    assert!(error && broken.contains("not a valid project file (line") && !broken.contains("hunter2"), "{broken}");
    std::fs::write(&path, "title = \"not a project\"\n").unwrap();
    assert!(tool(&mut server, "project_overview", json!({})).0.contains("no schema_version"));
    std::fs::remove_file(&path).unwrap();
    let (gone, error) = tool(&mut server, "list_io", json!({}));
    assert!(error && gone.contains("Cannot read the project file"), "{gone}");
}

#[test]
fn without_a_project_the_project_tools_are_unknown() {
    let mut server = Server::default();
    let reply = request(&mut server, "tools/call", json!({"name": "project_overview", "arguments": {}}));
    assert_eq!(reply["error"]["code"], -32602);
}

#[test]
fn the_program_takes_a_project_file() {
    let path = std::env::temp_dir().join(format!("procerion-mcp-{}-stdio.procerion", std::process::id()));
    std::fs::write(&path, PROJECT).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-mcp"))
        .args(["--project", path.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"project_overview"}}}}"#).unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert!(line.contains("Pump station"), "{line}");
    drop(stdin);
    assert!(child.wait().unwrap().success());
    std::fs::remove_file(&path).unwrap();
    let missing = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-mcp"))
        .args(["--project", "Z:/no/such/file.procerion"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
    let unknown = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-mcp")).arg("--bogus").output().unwrap();
    assert_eq!(unknown.status.code(), Some(2));
}

#[test]
fn templates_and_example_programs_are_offered_for_learning() {
    let mut server = Server::default();
    let (list, error) = tool(&mut server, "list_templates", json!({}));
    assert!(!error && list.contains("Procerion Runtime") && list.contains("HVAC") && list.contains("Example programs"), "{list}");
    let (hvac, error) = tool(&mut server, "read_template", json!({"name": "HVAC"}));
    assert!(!error && hvac.contains("```iecst") && hvac.contains("FB_HeatingDemand"), "{hvac}");
    let (missing, error) = tool(&mut server, "read_template", json!({"name": "Nope"}));
    assert!(error && missing.contains("Available"), "{missing}");
    // The chat in Studio gets the same tools.
    assert!(procerion_mcp::help_tools().iter().any(|(name, _, _)| name == "read_template"));
    assert!(procerion_mcp::call_help_tool("list_templates", &json!({})).unwrap().is_ok());
}
