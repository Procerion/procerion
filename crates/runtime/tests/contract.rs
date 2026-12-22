//! Plugin API v1 contract: every case in docs/plugin-api/v1/examples.json is checked
//! against the JSON Schema and against the Rust types hosts and plugins use.
use plc_runtime_client::*;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

const SCHEMA: &str = include_str!("../../../docs/plugin-api/v1/plugin-api.schema.json");
const EXAMPLES: &str = include_str!("../../../docs/plugin-api/v1/examples.json");

/// The subset of JSON Schema 2020-12 the contract uses. Unknown keywords fail the test so
/// the schema cannot silently rely on something that is not checked here.
struct Validator<'a> {
    defs: &'a Map<String, Value>,
}

impl Validator<'_> {
    fn valid(&self, schema: &Value, value: &Value) -> bool {
        let Some(schema) = schema.as_object() else {
            return schema
                .as_bool()
                .unwrap_or_else(|| panic!("schema {schema}"));
        };
        schema.iter().all(|(keyword, rule)| match keyword.as_str() {
            "$schema" | "$id" | "title" | "description" | "$defs" => true,
            "$ref" => {
                let name = rule.as_str().unwrap().strip_prefix("#/$defs/").unwrap();
                self.valid(&self.defs[name], value)
            }
            "type" => match rule.as_str().unwrap() {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "boolean" => value.is_boolean(),
                "number" => value.is_number(),
                "integer" => value.is_i64() || value.is_u64(),
                "null" => value.is_null(),
                other => panic!("type {other}"),
            },
            "const" => value == rule,
            "enum" => rule.as_array().unwrap().contains(value),
            "required" => rule
                .as_array()
                .unwrap()
                .iter()
                .all(|key| value.get(key.as_str().unwrap()).is_some() || !value.is_object()),
            "properties" => value.as_object().is_none_or(|object| {
                rule.as_object().unwrap().iter().all(|(key, schema)| {
                    object.get(key).is_none_or(|item| self.valid(schema, item))
                })
            }),
            "additionalProperties" => {
                assert_eq!(rule, &Value::Bool(false));
                let known = schema["properties"].as_object().unwrap();
                value
                    .as_object()
                    .is_none_or(|object| object.keys().all(|key| known.contains_key(key)))
            }
            "items" => value
                .as_array()
                .is_none_or(|items| items.iter().all(|item| self.valid(rule, item))),
            "minItems" => value
                .as_array()
                .is_none_or(|a| a.len() as u64 >= rule.as_u64().unwrap()),
            "maxItems" => value
                .as_array()
                .is_none_or(|a| a.len() as u64 <= rule.as_u64().unwrap()),
            "minLength" => value
                .as_str()
                .is_none_or(|s| s.chars().count() as u64 >= rule.as_u64().unwrap()),
            "maxLength" => value
                .as_str()
                .is_none_or(|s| s.chars().count() as u64 <= rule.as_u64().unwrap()),
            "minimum" => value.as_f64().is_none_or(|n| {
                value
                    .as_i64()
                    .map_or(n >= rule.as_f64().unwrap(), |i| i >= rule.as_i64().unwrap())
            }),
            "maximum" => value.as_u64().map_or_else(
                || value.as_f64().is_none_or(|n| n <= rule.as_f64().unwrap()),
                |u| u <= rule.as_u64().unwrap(),
            ),
            "pattern" => value.as_str().is_none_or(|text| {
                let decimal = |digits: &str| {
                    !digits.is_empty()
                        && digits.bytes().all(|b| b.is_ascii_digit())
                        && (digits == "0" || !digits.starts_with('0'))
                };
                match rule.as_str().unwrap() {
                    "^-?(0|[1-9][0-9]*)$" => decimal(text.strip_prefix('-').unwrap_or(text)),
                    "^(0|[1-9][0-9]*)$" => decimal(text),
                    "^([0-9]{4,8})?$" => text.is_empty() || ((4..=8).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())),
                    "^[0-9a-f]{64}$" => {
                        text.len() == 64
                            && text
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    }
                    "^[A-Za-z_][A-Za-z0-9_]{0,63}$" => {
                        let mut bytes = text.bytes();
                        text.len() <= 64
                            && bytes
                                .next()
                                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                            && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    }
                    "^[A-Za-z0-9._-]{1,64}$" => {
                        (1..=64).contains(&text.len())
                            && text.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
                            })
                    }
                    "^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}$" => {
                        (1..=64).contains(&text.len())
                            && !text.starts_with('.')
                            && text.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
                            })
                    }
                    "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$" => {
                        plc_runtime_client::users::check_name(text).is_ok()
                    }
                    "^[a-z0-9_]+(-[a-z0-9_]+)+$" => {
                        let parts: Vec<_> = text.split('-').collect();
                        parts.len() >= 2
                            && parts.iter().all(|part| {
                                !part.is_empty()
                                    && part.bytes().all(|b| {
                                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
                                    })
                            })
                    }
                    other => panic!("pattern {other}"),
                }
            }),
            "allOf" => rule
                .as_array()
                .unwrap()
                .iter()
                .all(|s| self.valid(s, value)),
            "oneOf" => {
                rule.as_array()
                    .unwrap()
                    .iter()
                    .filter(|s| self.valid(s, value))
                    .count()
                    == 1
            }
            other => panic!("Unsupported schema keyword {other}"),
        })
    }
}

fn parse<T: DeserializeOwned + serde::Serialize>(
    value: &Value,
    check: impl Fn(&T) -> Result<(), String>,
) -> Result<Value, String> {
    let parsed: T = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    check(&parsed)?;
    Ok(serde_json::to_value(&parsed).unwrap())
}

fn none<T>(_: &T) -> Result<(), String> {
    Ok(())
}

/// Host-side decoding of a message, re-encoded for the round-trip check.
fn host(def: &str, value: &Value) -> Result<Value, String> {
    match def {
        "initializeParams" => {
            parse::<ApiVersion>(&value["api"], none).map(|api| serde_json::json!({ "api": api }))
        }
        "initializeResult" => parse::<PluginInfo>(value, none),
        "capabilities" => parse::<Capabilities>(value, none),
        "snapshot" => parse::<Snapshot>(value, none),
        "prepareParams" => parse::<PrepareRequest>(value, |request| request.artifact.validate()),
        "plan" => parse::<Plan>(value, |plan| {
            valid_id(&plan.id)?;
            plan.artifact.validate()
        }),
        "commitParams" => parse::<CommitRequest>(value, |request| {
            valid_id(&request.plan)?;
            valid_id(&request.operation)
        }),
        "operationParams" => {
            parse::<OperationRequest>(value, |request| valid_id(&request.operation))
        }
        "operation" => parse::<Operation>(value, |operation| operation.validate(&operation.id)),
        "buildParams" => parse::<BuildRequest>(value, BuildRequest::validate),
        "compile" => parse::<plc_runtime_client::Compile>(value, none),
        "buildOperation" => {
            parse::<BuildOperation>(value, |operation| operation.validate(&operation.id))
        }
        "readParams" => parse::<ReadRequest>(value, |request| {
            validate_symbols(
                &request.program,
                &request.symbols,
                MAX_SYMBOLS_PER_CALL as usize,
            )
        }),
        "readResult" => parse::<ReadResult>(value, none),
        "scopeStart" => parse::<plc_runtime_client::scope::ScopeStart>(value, plc_runtime_client::scope::validate_start),
        "scopeStarted" => parse::<plc_runtime_client::scope::ScopeStarted>(value, none),
        "scopeRead" => parse::<plc_runtime_client::scope::ScopeRead>(value, none),
        "scopeTrigger" => parse::<plc_runtime_client::scope::ScopeTrigger>(value, none),
        "scopeData" => parse::<plc_runtime_client::scope::ScopeData>(value, none),
        "scopeStop" => parse::<plc_runtime_client::scope::ScopeStop>(value, none),
        "scopeEvent" => parse::<plc_runtime_client::scope::ScopeEvent>(value, none),
        "scopeNote" => parse::<plc_runtime_client::scope::ScopeNote>(value, plc_runtime_client::scope::validate_note),
        "alarmHistoryRequest" => parse::<plc_runtime_client::alarms::AlarmHistoryRequest>(value, none),
        "alarmHistory" => parse::<plc_runtime_client::alarms::AlarmHistory>(value, none),
        "alarmErase" => parse::<plc_runtime_client::alarms::AlarmErase>(value, none),
        "retainReset" => parse::<plc_runtime_client::RetainReset>(value, none),
        "login" => parse::<plc_runtime_client::users::Login>(value, none),
        "userList" => parse::<plc_runtime_client::users::UserList>(value, none),
        "setUser" => parse::<plc_runtime_client::users::SetUser>(value, |s| {
            plc_runtime_client::users::check_name(&s.name)?;
            s.password.as_deref().map(plc_runtime_client::users::check_password).transpose()?;
            s.pin.as_deref().filter(|pin| !pin.is_empty()).map(plc_runtime_client::users::check_pin).transpose().map(|_| ())
        }),
        "deleteUser" => parse::<plc_runtime_client::users::DeleteUser>(value, |d| plc_runtime_client::users::check_name(&d.name)),
        "changePassword" => parse::<plc_runtime_client::users::ChangePassword>(value, |c| plc_runtime_client::users::check_password(&c.new)),
        "verifyUser" => parse::<plc_runtime_client::users::VerifyUser>(value, none),
        "verified" => parse::<plc_runtime_client::users::Verified>(value, none),
        "recipeList" => parse::<plc_runtime_client::recipes::RecipeList>(value, none),
        "dataStatus" => parse::<plc_runtime_client::datasources::DataStatus>(value, none),
        "secretSet" => parse::<plc_runtime_client::datasources::SecretSet>(value, |s| s.check()),
        "secretList" => parse::<plc_runtime_client::datasources::SecretList>(value, none),
        "serviceLogRequest" => parse::<plc_runtime_client::ServiceLogRequest>(value, none),
        "projectRequest" => parse::<plc_runtime_client::project_copy::ProjectRequest>(value, none),
        "debugBreakpoints" => parse::<plc_runtime_client::debug::Breakpoints>(value, plc_runtime_client::debug::validate_breakpoints),
        "debugResume" => parse::<plc_runtime_client::debug::ResumeRequest>(value, none),
        "debugState" => parse::<plc_runtime_client::debug::DebugState>(value, none),
        "projectChunk" => parse::<plc_runtime_client::project_copy::ProjectChunk>(value, none),
        "serviceLog" => parse::<plc_runtime_client::ServiceLog>(value, none),
        "alarmEvent" => parse::<plc_runtime_client::alarms::AlarmEvent>(value, |e| {
            if [plc_runtime_client::alarms::EVENT_RAISED, plc_runtime_client::alarms::EVENT_CLEARED, plc_runtime_client::alarms::EVENT_ACKNOWLEDGED, plc_runtime_client::alarms::EVENT_SUPPRESSED, plc_runtime_client::alarms::EVENT_ERASED].contains(&e.event.as_str()) {
                Ok(())
            } else {
                Err(format!("unknown event {}", e.event))
            }
        }),
        "blackboxList" => parse::<plc_runtime_client::blackbox::BlackBoxList>(value, none),
        "blackboxId" => parse::<plc_runtime_client::blackbox::BlackBoxId>(value, none),
        "blackboxRecording" => parse::<plc_runtime_client::blackbox::BlackBoxRecording>(value, none),
        "writeParams" => parse::<WriteRequest>(value, WriteRequest::validate),
        "writeResult" => parse::<WriteResult>(value, none),
        "subscribeParams" => parse::<SubscribeRequest>(value, |request| {
            request.validate(MAX_SYMBOLS_PER_CALL as usize)
        }),
        "subscribeResult" => parse::<SubscribeResult>(value, |result| {
            valid_id(&result.subscription)?;
            validate_program(&result.program)
        }),
        "unsubscribe" => parse::<Unsubscribe>(value, |request| valid_id(&request.subscription)),
        "update" => parse::<Update>(value, Update::validate),
        "change" => parse::<Change>(value, none),
        "iecValue" => parse::<IecValue>(value, none),
        "symbolTable" => parse::<SymbolTable>(value, SymbolTable::validate),
        "points" => parse::<Points>(value, Points::validate),
        "scanRequest" => parse::<bus::ScanRequest>(value, |r| r.validate()),
        "scanResult" => parse::<bus::ScanResult>(value, none),
        "configureRequest" => parse::<bus::ConfigureRequest>(value, |r| r.validate()),
        "configureResult" => parse::<bus::ConfigureResult>(value, none),
        "certificateRequest" => parse::<certificate::CertificateRequest>(value, none),
        "certificateChain" => parse::<certificate::CertificateChain>(value, |c| c.check()),
        "presentedCertificate" => parse::<certificate::PresentedCertificate>(value, none),
        "storedCertificate" => parse::<certificate::StoredCertificate>(value, none),
        "controlCertificate" => parse::<certificate::ControlCertificate>(value, none),
        "pendingRequest" => parse::<certificate::PendingRequest>(value, |p| certificate::check_hosts(&p.hosts)),
        "certificateList" => parse::<certificate::CertificateList>(value, none),
        "renewRequest" => parse::<certificate::RenewRequest>(value, |r| r.check()),
        "renewed" => parse::<certificate::Renewed>(value, none),
        "signingRequest" => parse::<certificate::SigningRequest>(value, |r| certificate::check_hosts(&r.hosts)),
        "installRequest" => parse::<certificate::InstallRequest>(value, none),
        "certificateTarget" => parse::<certificate::CertificateTarget>(value, none),
        "rpcError" => {
            if !value["code"].is_i64() || !value["message"].is_string() {
                return Err("code and message are required".into());
            }
            Ok(RpcError::from_json(value).to_json())
        }
        other => panic!("No Rust type for {other}"),
    }
}

#[test]
fn examples_match_the_schema_and_the_rust_types() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let examples: Value = serde_json::from_str(EXAMPLES).unwrap();
    let validator = Validator {
        defs: schema["$defs"].as_object().unwrap(),
    };
    let cases = examples["cases"].as_array().unwrap();
    assert!(cases.len() >= 15);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let def = case["def"].as_str().unwrap();
        let value = &case["value"];
        let valid = case["valid"].as_bool().unwrap();
        let accepts = case
            .get("host_accepts")
            .map_or(valid, |v| v.as_bool().unwrap());
        assert_eq!(
            validator.valid(&validator.defs[def], value),
            valid,
            "schema verdict for '{name}'"
        );
        let decoded = host(def, value);
        assert_eq!(
            decoded.is_ok(),
            accepts,
            "Rust verdict for '{name}': {decoded:?}"
        );
        if valid && accepts && case.get("canonical") != Some(&Value::Bool(false)) {
            assert_eq!(&decoded.unwrap(), value, "round trip of '{name}'");
        }
    }
}

#[test]
fn schema_lists_exactly_the_rust_elementary_types() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let listed: Vec<_> = schema["$defs"]["elementaryType"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(listed, ELEMENTARY_TYPES);
    let branches: Vec<_> = schema["$defs"]["iecValue"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|branch| branch["properties"]["type"]["const"].as_str().unwrap())
        .collect();
    let mut sorted = branches.clone();
    sorted.sort_unstable();
    let mut expected = ELEMENTARY_TYPES.to_vec();
    expected.sort_unstable();
    assert_eq!(sorted, expected);
    assert_eq!(
        schema["$defs"]["variableAccess"]["properties"]["max_symbols"]["maximum"],
        MAX_SYMBOLS_PER_CALL
    );
    let kinds: Vec<_> = schema["$defs"]["errorKind"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| serde_json::from_value::<ErrorKind>(kind.clone()).unwrap())
        .collect();
    assert_eq!(kinds, ErrorKind::WIRE);
    let modes: Vec<_> = schema["$defs"]["writeMode"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mode| serde_json::from_value::<WriteMode>(mode.clone()).unwrap())
        .collect();
    assert_eq!(modes, WriteMode::ALL);
    let levels: Vec<_> = schema["$defs"]["level"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|level| serde_json::from_value::<plc_runtime_client::users::Level>(level.clone()).unwrap())
        .collect();
    assert_eq!(levels, plc_runtime_client::users::Level::ALL);
    assert_eq!(
        schema["$id"].as_str().unwrap(),
        format!("https://procerion.org/schemas/plugin-api/v{API_MAJOR}.{API_MINOR}.json")
    );
}
