//! The users the runtime keeps itself (runtime v0.70.0, plugin API v1.38): names, SHA-512
//! crypt hashes and roles in `users.json` beside the configuration, readable by the runtime's
//! user only. An administrator manages them from Studio; the environment's user and the device's
//! own users are administrators and are not kept here, so the runtime can always be reached.
//!
//! Passwords are never stored, logged or sent back. A user may also have a PIN for the touch
//! panels (runtime v0.76.0): the file keeps only an HMAC-SHA256 of it under a key the store
//! makes for itself, so a PIN is found at once among all users without a slow hash per user,
//! and no two users have the same PIN. Wrong PINs are few by design: after
//! [`PIN_TRIES`] in a minute the store takes no PIN for a minute.
use plc_runtime_client::users::{
    check_name, check_password, check_pin, Level, SetUser, UserInfo, MAX_USERS,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file beside the configuration.
pub const FILE: &str = "users.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UserFile {
    format: u32,
    /// The key of the PINs' HMAC (hex), made with the first PIN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin_key: Option<String>,
    users: Vec<Stored>,
}

/// Wrong PINs the store takes in a minute before it takes none for a minute.
pub const PIN_TRIES: usize = 10;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    name: String,
    hash: String,
    level: Level,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    disabled: bool,
    /// HMAC-SHA256 of the PIN under the file's key (hex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<String>,
}

/// A hash no password gives, checked for a name the store does not have, so a login takes as
/// long whether the name exists or not.
const NOBODY: &str = "$6$rounds=50000$procerionnobody$0000000000000000000000000000000000000000000000000000000000000000000000000000000000000";

pub struct UserStore {
    path: PathBuf,
    users: Mutex<Vec<Stored>>,
    pin_key: Mutex<Option<Vec<u8>>>,
    /// When the latest wrong PINs came.
    wrong_pins: Mutex<std::collections::VecDeque<std::time::Instant>>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    text.len()
        .is_multiple_of(2)
        .then(|| {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
                .collect()
        })
        .flatten()
}

fn pin_tag(key: &[u8], pin: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    hex(ring::hmac::sign(&key, pin.as_bytes()).as_ref())
}

impl UserStore {
    /// The users in `dir/users.json`; none when the file does not exist. A file that cannot be
    /// read is an error, so the runtime does not overwrite it.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        let mut pin_key = None;
        let users = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let file: UserFile =
                    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                if file.format != 1 {
                    return Err(format!(
                        "{}: format {} is not known",
                        path.display(),
                        file.format
                    ));
                }
                if let Some(key) = &file.pin_key {
                    pin_key = Some(unhex(key).filter(|k| k.len() == 32).ok_or_else(|| {
                        format!("{}: the PIN key is not 32 bytes of hex", path.display())
                    })?);
                }
                file.users
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Ok(Self {
            path,
            users: Mutex::new(users),
            pin_key: Mutex::new(pin_key),
            wrong_pins: Mutex::default(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Stored>> {
        self.users.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn has(&self, name: &str) -> bool {
        self.lock().iter().any(|u| u.name == name)
    }

    /// The level of `name` when the password is right and the user is not disabled.
    pub fn check(&self, name: &str, password: &str) -> Option<Level> {
        let found = self.lock().iter().find(|u| u.name == name).cloned();
        let Some(user) = found else {
            let _ = crate::shadow::verify(NOBODY, password);
            return None;
        };
        let right = crate::shadow::verify(&user.hash, password).is_ok();
        (right && !user.disabled).then_some(user.level)
    }

    /// The user whose PIN this is, with the level, when the user may log in. Gives an error
    /// while the store takes no PINs after too many wrong ones.
    pub fn check_pin(&self, pin: &str) -> Result<Option<(String, Level)>, String> {
        let now = std::time::Instant::now();
        let mut wrong = self.wrong_pins.lock().unwrap_or_else(|e| e.into_inner());
        while wrong
            .front()
            .is_some_and(|at| now.duration_since(*at) > std::time::Duration::from_secs(60))
        {
            wrong.pop_front();
        }
        if wrong.len() >= PIN_TRIES {
            return Err("Too many wrong PINs: the runtime takes no PIN for a minute".into());
        }
        let key = self
            .pin_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let found = match (key, check_pin(pin)) {
            (Some(key), Ok(())) => {
                let tag = pin_tag(&key, pin);
                self.lock()
                    .iter()
                    .find(|u| u.pin.as_deref() == Some(tag.as_str()))
                    .cloned()
            }
            _ => None,
        };
        match found {
            Some(user) if !user.disabled => Ok(Some((user.name, user.level))),
            _ => {
                wrong.push_back(now);
                Ok(None)
            }
        }
    }

    pub fn list(&self) -> Vec<UserInfo> {
        self.lock()
            .iter()
            .map(|u| UserInfo {
                name: u.name.clone(),
                level: u.level,
                disabled: u.disabled,
                has_pin: u.pin.is_some(),
            })
            .collect()
    }

    /// Adds or changes a user. `by` is the administrator, who cannot lower or disable themself.
    pub fn set(&self, set: &SetUser, by: &str) -> Result<(), String> {
        check_name(&set.name)?;
        if let Some(password) = &set.password {
            check_password(password)?;
        }
        let hash = set
            .password
            .as_deref()
            .map(crate::shadow::hash)
            .transpose()?;
        // A new PIN: its tag under the store's key, made now if there is none.
        let mut key_guard = self.pin_key.lock().unwrap_or_else(|e| e.into_inner());
        let mut key = key_guard.clone();
        let pin = match set.pin.as_deref() {
            None => None,
            Some("") => Some(None),
            Some(pin) => {
                check_pin(pin)?;
                let key = key.get_or_insert_with(|| {
                    let mut bytes = vec![0u8; 32];
                    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
                        .expect("random bytes");
                    bytes
                });
                Some(Some(pin_tag(key, pin)))
            }
        };
        let mut users = self.lock();
        if let Some(Some(tag)) = &pin {
            if users
                .iter()
                .any(|u| u.name != set.name && u.pin.as_deref() == Some(tag.as_str()))
            {
                return Err("Another user has this PIN; choose another".into());
            }
        }
        let mut changed = users.clone();
        match changed.iter_mut().find(|u| u.name == set.name) {
            Some(user) => {
                if set.name == by && (set.level < user.level || set.disabled) {
                    return Err("You cannot lower your own role or disable yourself".into());
                }
                user.level = set.level;
                user.disabled = set.disabled;
                if let Some(hash) = hash {
                    user.hash = hash;
                }
                if let Some(pin) = pin {
                    user.pin = pin;
                }
            }
            None => {
                let Some(hash) = hash else {
                    return Err(format!("{} is a new user and needs a password", set.name));
                };
                if changed.len() >= MAX_USERS {
                    return Err(format!("The runtime keeps at most {MAX_USERS} users"));
                }
                changed.push(Stored {
                    name: set.name.clone(),
                    hash,
                    level: set.level,
                    disabled: set.disabled,
                    pin: pin.flatten(),
                });
                changed.sort_by(|a, b| a.name.cmp(&b.name));
            }
        }
        self.save_with(&changed, key.as_deref())?;
        *users = changed;
        *key_guard = key;
        Ok(())
    }

    /// Removes `name`; `by` cannot remove themself.
    pub fn delete(&self, name: &str, by: &str) -> Result<(), String> {
        if name == by {
            return Err("You cannot remove yourself".into());
        }
        let mut users = self.lock();
        let changed: Vec<Stored> = users.iter().filter(|u| u.name != name).cloned().collect();
        if changed.len() == users.len() {
            return Err(format!("There is no user {name}"));
        }
        self.save(&changed)?;
        *users = changed;
        Ok(())
    }

    /// The user's own password: `old` must be right.
    pub fn change_password(&self, name: &str, old: &str, new: &str) -> Result<(), String> {
        check_password(new)?;
        let found = self.lock().iter().find(|u| u.name == name).cloned();
        let Some(user) = found else {
            return Err("Only a user the runtime keeps can change the password here".into());
        };
        if crate::shadow::verify(&user.hash, old).is_err() {
            return Err("The present password is wrong".into());
        }
        let hash = crate::shadow::hash(new)?;
        let mut users = self.lock();
        let mut changed = users.clone();
        if let Some(user) = changed.iter_mut().find(|u| u.name == name) {
            user.hash = hash;
        }
        self.save(&changed)?;
        *users = changed;
        Ok(())
    }

    fn save(&self, users: &[Stored]) -> Result<(), String> {
        let key = self
            .pin_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.save_with(users, key.as_deref())
    }

    fn save_with(&self, users: &[Stored], pin_key: Option<&[u8]>) -> Result<(), String> {
        let file = UserFile {
            format: 1,
            pin_key: pin_key.map(hex),
            users: users.to_vec(),
        };
        let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
        crate::hmi::write_private(&self.path, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(name: &str, password: Option<&str>, level: Level) -> SetUser {
        SetUser {
            name: name.into(),
            password: password.map(str::to_owned),
            level,
            disabled: false,
            pin: None,
        }
    }

    fn with_pin(name: &str, password: Option<&str>, level: Level, pin: &str) -> SetUser {
        SetUser {
            pin: Some(pin.into()),
            ..set(name, password, level)
        }
    }

    #[test]
    fn a_pin_finds_its_user_and_is_kept_only_as_an_hmac() {
        let dir = tempfile::tempdir().unwrap();
        let store = UserStore::open(dir.path()).unwrap();
        assert_eq!(store.check_pin("4711").unwrap(), None, "no PINs yet");
        store
            .set(
                &with_pin("ola", Some("passord-1"), Level::Operator, "4711"),
                "admin",
            )
            .unwrap();
        store
            .set(&set("kari", Some("passord-2"), Level::Engineer), "admin")
            .unwrap();
        assert!(
            store
                .set(&with_pin("kari", None, Level::Engineer, "4711"), "admin")
                .is_err(),
            "two users cannot share a PIN"
        );
        assert!(store
            .set(&with_pin("kari", None, Level::Engineer, "12"), "admin")
            .is_err());
        store
            .set(&with_pin("kari", None, Level::Engineer, "860512"), "admin")
            .unwrap();
        assert_eq!(
            store.check_pin("4711").unwrap(),
            Some(("ola".into(), Level::Operator))
        );
        assert_eq!(
            store.check_pin("860512").unwrap(),
            Some(("kari".into(), Level::Engineer))
        );
        assert_eq!(
            store.check("kari", "passord-2"),
            Some(Level::Engineer),
            "the password stays"
        );
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("4711") && !text.contains("860512"), "{text}");
        let info = store.list();
        assert!(info.iter().all(|u| u.has_pin));

        // The PINs survive a restart; a disabled user's PIN does not log in; "" removes it.
        let again = UserStore::open(dir.path()).unwrap();
        assert_eq!(
            again.check_pin("4711").unwrap(),
            Some(("ola".into(), Level::Operator))
        );
        let mut off = set("ola", None, Level::Operator);
        off.disabled = true;
        again.set(&off, "admin").unwrap();
        assert_eq!(again.check_pin("4711").unwrap(), None);
        again
            .set(&with_pin("kari", None, Level::Engineer, ""), "admin")
            .unwrap();
        assert_eq!(again.check_pin("860512").unwrap(), None);
        assert!(!again.list().iter().any(|u| u.name == "kari" && u.has_pin));
    }

    #[test]
    fn too_many_wrong_pins_close_pin_logins_for_a_minute() {
        let dir = tempfile::tempdir().unwrap();
        let store = UserStore::open(dir.path()).unwrap();
        store
            .set(
                &with_pin("ola", Some("passord-1"), Level::Operator, "4711"),
                "admin",
            )
            .unwrap();
        for wrong in 0..PIN_TRIES {
            assert_eq!(
                store.check_pin(&format!("{:04}", 1000 + wrong)).unwrap(),
                None
            );
        }
        assert!(store.check_pin("4711").is_err(), "even the right PIN waits");
    }

    #[test]
    fn users_are_kept_with_their_roles_and_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = UserStore::open(dir.path()).unwrap();
        assert!(store.list().is_empty());
        store
            .set(&set("ola", Some("passord-1"), Level::Operator), "admin")
            .unwrap();
        store
            .set(&set("kari", Some("passord-2"), Level::Engineer), "admin")
            .unwrap();
        assert_eq!(store.check("ola", "passord-1"), Some(Level::Operator));
        assert_eq!(store.check("ola", "passord-2"), None);
        assert_eq!(store.check("per", "passord-1"), None);

        let again = UserStore::open(dir.path()).unwrap();
        assert_eq!(
            again
                .list()
                .iter()
                .map(|u| u.name.as_str())
                .collect::<Vec<_>>(),
            ["kari", "ola"]
        );
        assert_eq!(again.check("kari", "passord-2"), Some(Level::Engineer));
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("passord"), "{text}");

        // A change without a password keeps the old one; disabled users cannot log in.
        let mut off = set("ola", None, Level::Viewer);
        off.disabled = true;
        again.set(&off, "admin").unwrap();
        assert_eq!(again.check("ola", "passord-1"), None);
        off.disabled = false;
        again.set(&off, "admin").unwrap();
        assert_eq!(again.check("ola", "passord-1"), Some(Level::Viewer));
    }

    #[test]
    fn the_rules_hold() {
        let dir = tempfile::tempdir().unwrap();
        let store = UserStore::open(dir.path()).unwrap();
        assert!(store.set(&set("ny", None, Level::Viewer), "admin").is_err());
        assert!(store
            .set(&set("ny", Some("kort"), Level::Viewer), "admin")
            .is_err());
        assert!(store
            .set(
                &set("med mellomrom", Some("passord-1"), Level::Viewer),
                "admin"
            )
            .is_err());
        store
            .set(&set("sjef", Some("passord-1"), Level::Admin), "admin")
            .unwrap();
        assert!(store
            .set(&set("sjef", None, Level::Operator), "sjef")
            .is_err());
        assert!(store.delete("sjef", "sjef").is_err());
        assert!(store.delete("ingen", "sjef").is_err());

        assert!(store
            .change_password("sjef", "feil-passord", "nytt-passord")
            .is_err());
        store
            .change_password("sjef", "passord-1", "nytt-passord")
            .unwrap();
        assert_eq!(store.check("sjef", "nytt-passord"), Some(Level::Admin));
        store.delete("sjef", "admin").unwrap();
        assert!(store.list().is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ ikke json").unwrap();
        assert!(UserStore::open(dir.path()).is_err());
    }
}
