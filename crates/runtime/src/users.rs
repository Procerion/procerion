//! Users and roles on the runtime (plugin API v1.38).
//!
//! Every login has an access level. A person who logs in through the environment's user
//! (`PROCERION_RUNTIME_USER`) or as one of the device's own users is an administrator unless the
//! runtime is set up otherwise; users the runtime keeps itself have the level an administrator
//! gave them. What each method needs is in [`required`]; the runtime refuses the rest with
//! `forbidden` and the level that was missing, and the session goes on.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Lists the users the runtime keeps, and who is logged in (viewer and above).
pub const USERS_LIST_METHOD: &str = "runtime.users.list";
/// Adds a user or changes one (administrator).
pub const USERS_SET_METHOD: &str = "runtime.users.set";
/// Removes a user (administrator).
pub const USERS_DELETE_METHOD: &str = "runtime.users.delete";
/// Changes the logged-in user's own password (a user the runtime keeps).
pub const PASSWORD_METHOD: &str = "runtime.users.password";
/// Checks a person's user name and password for a service that has its own logins, such as the
/// OPC UA server on the PLC (plugin API v1.40). Only that service may call it; a wrong answer
/// takes a second.
pub const USERS_VERIFY_METHOD: &str = "runtime.users.verify";

/// The shortest password the runtime takes for a user it keeps.
pub const MIN_PASSWORD: usize = 8;
/// A PIN for logging in on a touch panel (plugin API v1.42): 4 to 8 digits.
pub const MIN_PIN: usize = 4;
pub const MAX_PIN: usize = 8;
/// The longest password and user name.
pub const MAX_PASSWORD: usize = 128;
pub const MAX_NAME: usize = 64;
/// At most this many users.
pub const MAX_USERS: usize = 256;

/// What a login may do, from least to most. Each level may do what the ones below it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Status, Watch, scope and the histories: reads only.
    Viewer,
    /// Writes values (never forces), loads recipes, acknowledges alarms, notes in the scope.
    Operator,
    /// Uploads programs, starts and stops, forces, scans and configures buses, resets RETAIN.
    Engineer,
    /// Users, updates of the runtime itself, and everything else.
    Admin,
}

impl Level {
    pub const ALL: [Level; 4] = [
        Level::Viewer,
        Level::Operator,
        Level::Engineer,
        Level::Admin,
    ];

    /// The name in files and messages: `viewer`, `operator`, `engineer`, `admin`.
    pub fn key(self) -> &'static str {
        match self {
            Level::Viewer => "viewer",
            Level::Operator => "operator",
            Level::Engineer => "engineer",
            Level::Admin => "admin",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.key() == key)
    }
}

/// The level a request needs. `params` decides for `runtime.write`: writing is for operators,
/// forcing and releasing for engineers. Unknown methods need an administrator, so a new method
/// is closed until it is placed here.
pub fn required(method: &str, params: &Value) -> Level {
    use crate::{alarms, blackbox, bus, datasources, recipes};
    match method {
        "runtime.status"
        | crate::READ_METHOD
        | crate::SUBSCRIBE_METHOD
        | crate::UNSUBSCRIBE_METHOD
        | crate::scope::SCOPE_START_METHOD
        | crate::scope::SCOPE_READ_METHOD
        | crate::scope::SCOPE_STOP_METHOD
        | blackbox::BLACKBOX_LIST_METHOD
        | blackbox::BLACKBOX_GET_METHOD
        | alarms::ALARM_HISTORY_METHOD
        | recipes::RECIPE_LIST_METHOD
        | datasources::STATUS_METHOD
        | crate::extensions::LIST_METHOD
        | USERS_LIST_METHOD
        | crate::certificate::CERTIFICATES_LIST_METHOD
        | PASSWORD_METHOD
        | "procerion.scanStatus" => Level::Viewer,
        crate::WRITE_METHOD => {
            let forces = params
                .get("mode")
                .and_then(Value::as_str)
                .is_some_and(|mode| mode != "write");
            if forces {
                Level::Engineer
            } else {
                Level::Operator
            }
        }
        crate::scope::SCOPE_NOTE_METHOD | blackbox::BLACKBOX_SAVE_METHOD => Level::Operator,
        "runtime.start"
        | "runtime.stop"
        | "procerion.deploy.begin"
        | "procerion.deploy.chunk"
        | "procerion.deploy.finish"
        | "procerion.hmi.token"
        | crate::RETAIN_RESET_METHOD
        | alarms::ALARM_ERASE_METHOD
        | blackbox::BLACKBOX_DELETE_METHOD
        | bus::SCAN_METHOD
        | bus::CONFIGURE_METHOD
        | datasources::SECRET_LIST_METHOD
        | datasources::SECRET_SET_METHOD
        // What helper processes write may name addresses and devices (v1.46).
        | crate::SERVICE_LOG_METHOD
        // The project copy holds the program's source (v1.48).
        | crate::project_copy::GET_METHOD
        // Stopping a task at a breakpoint stops the machine as much as a stop does (v1.49).
        | crate::debug::SET_METHOD
        | crate::debug::STATE_METHOD
        | crate::debug::RESUME_METHOD
        // Installing a service is no more than deploying a program (v1.44).
        | crate::extensions::BEGIN_METHOD
        | crate::extensions::CHUNK_METHOD
        | crate::extensions::FINISH_METHOD => Level::Engineer,
        _ => Level::Admin,
    }
}

/// The answer when a login's level is too low for `method`.
pub fn refusal(method: &str, needed: Level, have: Level) -> String {
    format!(
        "{method} needs the role {}; this login is {}",
        needed.key(),
        have.key()
    )
}

/// Where a login comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// A user the runtime keeps in its own file.
    Runtime,
    /// One of the device's users (`/etc/shadow`, for example the PFC's `admin`).
    Device,
    /// The user named in the runtime's environment.
    Environment,
}

/// A user the runtime keeps, without the password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserInfo {
    pub name: String,
    pub level: Level,
    /// A disabled user cannot log in but is kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// The user has a PIN for the touch panels (v1.42).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_pin: bool,
}

/// Who is logged in on this connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub name: String,
    pub level: Level,
    pub source: Source,
}

/// The result of `runtime.users.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserList {
    pub you: Login,
    /// The device users that may log in, with the level they get (names only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device: Vec<UserInfo>,
    pub users: Vec<UserInfo>,
}

/// `runtime.users.set`: adds `name` or changes it. A new user needs a password; for an existing
/// one, no password keeps the old. `Debug` leaves the password out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetUser {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub level: Level,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// A new PIN (4–8 digits); an empty one removes it, none keeps it (v1.42).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
}

/// `runtime.users.delete`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteUser {
    pub name: String,
}

/// `runtime.users.password`: the logged-in user's own password. `Debug` leaves both out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangePassword {
    pub old: String,
    pub new: String,
}

/// `runtime.users.verify`: a person's login as an OPC UA client or on an HMI panel gave it,
/// either a name and password or a PIN alone (v1.42, only for the HMI gateway). `Debug` leaves
/// the password and the PIN out.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyUser {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
}

/// The answer to `runtime.users.verify`: the login with its level, or none when the name and
/// password do not belong to a user who may log in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verified {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Login>,
}

/// A user name the runtime takes: 1–64 letters, digits, `.`, `_` or `-`, starting with a letter
/// or digit.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME {
        return Err(format!("A user name has 1 to {MAX_NAME} characters"));
    }
    if !name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!(
            "{name:?}: a user name has letters a–z, digits, '.', '_' and '-' and starts with a letter or digit"
        ));
    }
    Ok(())
}

/// A PIN the runtime takes: 4 to 8 digits.
pub fn check_pin(pin: &str) -> Result<(), String> {
    if !(MIN_PIN..=MAX_PIN).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("A PIN has {MIN_PIN} to {MAX_PIN} digits"));
    }
    Ok(())
}

/// A password the runtime takes for a user it keeps.
pub fn check_password(password: &str) -> Result<(), String> {
    let length = password.chars().count();
    if length < MIN_PASSWORD {
        return Err(format!("A password has at least {MIN_PASSWORD} characters"));
    }
    if password.len() > MAX_PASSWORD {
        return Err(format!("A password has at most {MAX_PASSWORD} bytes"));
    }
    if password.chars().any(char::is_control) {
        return Err("A password has no control characters".into());
    }
    Ok(())
}

impl std::fmt::Debug for SetUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetUser")
            .field("name", &self.name)
            .field("password", &self.password.as_ref().map(|_| "****"))
            .field("level", &self.level)
            .field("disabled", &self.disabled)
            .field("pin", &self.pin.as_ref().map(|_| "****"))
            .finish()
    }
}

impl std::fmt::Debug for VerifyUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifyUser")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ChangePassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChangePassword(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_method_needs_its_level_and_new_methods_need_an_administrator() {
        assert_eq!(required("runtime.status", &json!({})), Level::Viewer);
        assert_eq!(required(crate::READ_METHOD, &json!({})), Level::Viewer);
        assert_eq!(
            required(crate::WRITE_METHOD, &json!({"mode": "write"})),
            Level::Operator
        );
        assert_eq!(required(crate::WRITE_METHOD, &json!({})), Level::Operator);
        assert_eq!(
            required(crate::WRITE_METHOD, &json!({"mode": "force"})),
            Level::Engineer
        );
        assert_eq!(
            required(crate::WRITE_METHOD, &json!({"mode": "release"})),
            Level::Engineer
        );
        assert_eq!(
            required("procerion.deploy.begin", &json!({})),
            Level::Engineer
        );
        assert_eq!(required("runtime.start", &json!({})), Level::Engineer);
        assert_eq!(required("procerion.update.begin", &json!({})), Level::Admin);
        assert_eq!(required(USERS_SET_METHOD, &json!({})), Level::Admin);
        // Only the OPC UA service calls it; the runtime refuses it to every other login.
        assert_eq!(required(USERS_VERIFY_METHOD, &json!({})), Level::Admin);
        assert_eq!(required("runtime.something.new", &json!({})), Level::Admin);
        assert!(Level::Viewer < Level::Operator && Level::Engineer < Level::Admin);
    }

    #[test]
    fn names_and_passwords_are_checked() {
        assert!(check_pin("1234").is_ok() && check_pin("12345678").is_ok());
        assert!(
            check_pin("123").is_err()
                && check_pin("123456789").is_err()
                && check_pin("12a4").is_err()
        );
        let verify = VerifyUser {
            pin: Some("4711".into()),
            ..VerifyUser::default()
        };
        assert!(!format!("{verify:?}").contains("4711"));
        assert_eq!(
            serde_json::from_value::<VerifyUser>(json!({"name": "ola", "password": "x"}))
                .unwrap()
                .pin,
            None
        );
        assert!(check_name("operator-1").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name("-x").is_err());
        assert!(check_name("ole olsen").is_err());
        assert!(check_name("åse").is_err());
        assert!(check_password("1234567").is_err());
        assert!(check_password("12345678").is_ok());
        assert!(check_password("abcdefgh\n").is_err());
    }

    #[test]
    fn a_set_user_is_logged_without_its_password() {
        let set = SetUser {
            name: "ola".into(),
            password: Some("hemmelig123".into()),
            level: Level::Operator,
            disabled: false,
            pin: Some("9876".into()),
        };
        assert!(!format!("{set:?}").contains("hemmelig") && !format!("{set:?}").contains("9876"));
        let change = ChangePassword {
            old: "gammelt123".into(),
            new: "nyttpass1".into(),
        };
        assert!(
            !format!("{change:?}").contains("gammelt") && !format!("{change:?}").contains("nytt")
        );
        let verify = VerifyUser {
            name: "ola".into(),
            password: "hemmelig123".into(),
            pin: None,
        };
        assert!(!format!("{verify:?}").contains("hemmelig"));
        let text = serde_json::to_value(&set).unwrap();
        assert_eq!(text["level"], "operator");
    }
}
