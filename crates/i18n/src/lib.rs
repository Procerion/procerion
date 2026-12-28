//! Shared UI translation for Procerion Logic Studio and the programs around it
//! (external tools such as device tools, Visu and the HMI gateway).
//!
//! Each program installs its own catalog once at start-up with [`install`]. A catalog is
//! tab-separated text with four columns per row: Norwegian, English, German, French.
//! Code may look a text up by its Norwegian or its English wording; a Norwegian key wins
//! over an English one that happens to read the same. `\n` in a field stands for a line
//! break. Texts that are not in the catalog are shown as written.
//!
//! The chosen language is shared between programs through the `.studio/language` file
//! (Studio) and can be passed to a tool explicitly with [`set_code`], for example from a
//! `--language nb` argument Studio adds when it starts the tool.
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Language codes in index order. Index 0 (English) is the default.
pub const CODES: [&str; 4] = ["en", "nb", "de", "fr"];
/// Language names as shown in the language menu, in index order.
pub const NAMES: [&str; 4] = ["English", "Norsk", "Deutsch", "Français"];
/// The file Studio stores the chosen language in, relative to the working folder.
pub const LANGUAGE_FILE: &str = ".studio/language";

static LANGUAGE_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Keeps the language in `path` instead of [`LANGUAGE_FILE`], for a program whose own folder
/// cannot be written, such as an installed Studio. Call before the language is loaded.
pub fn set_language_file(path: std::path::PathBuf) {
    let _ = LANGUAGE_PATH.set(path);
}

fn language_file() -> &'static std::path::Path {
    LANGUAGE_PATH
        .get()
        .map_or(std::path::Path::new(LANGUAGE_FILE), |p| p.as_path())
}

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);
static CATALOGS: OnceLock<Vec<&'static str>> = OnceLock::new();

/// Installs the program's catalogs. Call once, before the first lookup; later calls are
/// ignored so lookups never change underneath a running UI.
pub fn install(catalogs: &[&'static str]) {
    if CATALOGS.get().is_none() {
        let _ = CATALOGS.set(catalogs.to_vec());
        system_language(index());
    }
}

/// Reads the language Studio stored in [`LANGUAGE_FILE`]. A missing or invalid file
/// keeps the current language.
pub fn load_language_file() {
    if let Some(index) = std::fs::read_to_string(language_file())
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
    {
        set_index(index);
    }
}

/// Stores the language in [`LANGUAGE_FILE`] so the next start, and tools started from
/// the same folder, use it too.
pub fn save_language_file() -> std::io::Result<()> {
    if let Some(parent) = language_file().parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(language_file(), index().to_string())
}

/// The current language as an index into [`CODES`].
pub fn index() -> usize {
    LANGUAGE.load(Ordering::Relaxed).min(3)
}

/// Selects a language by index into [`CODES`]; values past the end mean French.
pub fn set_index(index: usize) {
    LANGUAGE.store(index.min(3), Ordering::Relaxed);
    system_language(index.min(3));
}

/// Asks Windows for its own texts (`std::io::Error`, file dialogs) in the chosen language
/// too, and in English where Windows lacks it. Other systems answer in their locale.
#[cfg(windows)]
fn system_language(index: usize) {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessPreferredUILanguages(flags: u32, names: *const u16, count: *mut u32) -> i32;
    }
    const MUI_LANGUAGE_NAME: u32 = 8;
    let names = [
        "en-US\0\0",
        "nb-NO\0en-US\0\0",
        "de-DE\0en-US\0\0",
        "fr-FR\0en-US\0\0",
    ][index.min(3)];
    let names: Vec<u16> = names.encode_utf16().collect();
    let mut count = 0;
    // SAFETY: `names` ends with the double null the function reads to, and both pointers
    // outlive the call. A refusal keeps the system's language.
    unsafe { SetProcessPreferredUILanguages(MUI_LANGUAGE_NAME, names.as_ptr(), &mut count) };
}

#[cfg(not(windows))]
fn system_language(_index: usize) {}

/// The current language as a code: `en`, `nb`, `de` or `fr`.
pub fn code() -> &'static str {
    CODES[index()]
}

/// Selects a language by code (`en`, `nb`, `no`, `de`, `fr`). Returns false and keeps
/// the current language for an unknown code.
pub fn set_code(code: &str) -> bool {
    let code = match code.trim().to_ascii_lowercase().as_str() {
        "no" | "nn" => "nb".to_owned(),
        other => other.to_owned(),
    };
    match CODES.iter().position(|c| *c == code) {
        Some(index) => {
            set_index(index);
            true
        }
        None => false,
    }
}

/// Picks up `--language <code>` (or `--language=<code>`) from a program's arguments.
/// Returns true when a valid language was given.
pub fn apply_language_argument(args: &[String]) -> bool {
    for (i, arg) in args.iter().enumerate() {
        if let Some(value) = arg.strip_prefix("--language=") {
            return set_code(value);
        }
        if arg == "--language" {
            return args.get(i + 1).is_some_and(|value| set_code(value));
        }
    }
    false
}

fn rows() -> &'static HashMap<&'static str, [&'static str; 4]> {
    static ROWS: OnceLock<HashMap<&'static str, [&'static str; 4]>> = OnceLock::new();
    ROWS.get_or_init(|| build(CATALOGS.get().map(Vec::as_slice).unwrap_or(&[])))
}

fn build(catalogs: &[&'static str]) -> HashMap<&'static str, [&'static str; 4]> {
    let text = |field: &'static str| -> &'static str {
        if field.contains("\\n") {
            Box::leak(field.replace("\\n", "\n").into_boxed_str())
        } else {
            field
        }
    };
    let all: Vec<[&str; 4]> = catalogs
        .iter()
        .flat_map(|catalog| catalog.lines())
        .filter_map(|row| {
            let mut fields = row.split('\t');
            Some([
                text(fields.next()?),
                text(fields.next()?),
                text(fields.next()?),
                text(fields.next()?),
            ])
        })
        .collect();
    let mut rows = HashMap::with_capacity(all.len() * 2);
    for row in &all {
        rows.entry(row[1]).or_insert(*row);
    }
    for row in &all {
        rows.insert(row[0], *row);
    }
    rows
}

fn lookup<'a>(rows: &'static HashMap<&'static str, [&'static str; 4]>, text: &'a str) -> &'a str {
    match rows.get(text) {
        // Languages are English, Norwegian, German, French; the columns Norwegian first.
        Some(row) => Some(row[[1, 0, 2, 3][index()]])
            .filter(|s| !s.is_empty())
            .unwrap_or(text),
        None => text,
    }
}

/// The text in the current language, or the text itself when the catalog lacks it.
pub fn tr(text: &str) -> &str {
    lookup(rows(), text)
}

/// Translates a template and inserts the values in place of each `{}` in order.
/// Values are inserted after translation, so user identifiers are never read as templates.
pub fn format(text: &str, values: &[&str]) -> String {
    format_text(tr(text), values)
}

fn format_text(template: &str, values: &[&str]) -> String {
    let parts: Vec<_> = template.split("{}").collect();
    if parts.len() != values.len() + 1 {
        return template.into();
    }
    let mut result = parts[0].to_owned();
    for (value, suffix) in values.iter().zip(&parts[1..]) {
        result.push_str(value);
        result.push_str(suffix);
    }
    result
}

/// Checks a catalog: four non-empty columns per row, unique Norwegian keys, and the same
/// number of `{}` placeholders in every language. Programs call this from a test.
pub fn validate(catalog: &str) -> Result<(), String> {
    let mut keys = std::collections::BTreeSet::new();
    for (number, row) in catalog.lines().enumerate() {
        let fields: Vec<_> = row.split('\t').collect();
        let line = number + 1;
        if fields.len() != 4 {
            return Err(format!("line {line}: expected 4 columns: {row}"));
        }
        if fields.iter().any(|s| s.trim().is_empty()) {
            return Err(format!("line {line}: empty column: {row}"));
        }
        if !keys.insert(fields[0]) {
            return Err(format!("line {line}: duplicate key {}", fields[0]));
        }
        let placeholders = fields[0].matches("{}").count();
        if fields
            .iter()
            .any(|f| f.matches("{}").count() != placeholders)
        {
            return Err(format!("line {line}: placeholder mismatch: {row}"));
        }
    }
    Ok(())
}

/// The texts in `procerion_i18n::tr("…")` and `procerion_i18n::format("…")` calls in
/// `source` that have no row in `catalog` (by its Norwegian or English column). For a
/// crate's own test that its catalog is complete.
pub fn missing_rows(catalog: &str, source: &str) -> Vec<String> {
    let keys: std::collections::HashSet<&str> = catalog
        .lines()
        .flat_map(|row| row.split('\t').take(2))
        .collect();
    let mut missing = Vec::new();
    for call in ["procerion_i18n::tr(", "procerion_i18n::format("] {
        for (at, _) in source.match_indices(call) {
            let rest = source[at + call.len()..].trim_start();
            let Some(body) = rest.strip_prefix('"') else {
                continue;
            };
            let mut text = String::new();
            let mut chars = body.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('n') => text.push_str("\\n"),
                        Some(other) => text.push(other),
                        None => break,
                    },
                    c => text.push(c),
                }
            }
            if !keys.contains(text.as_str()) {
                missing.push(text);
            }
        }
    }
    missing
}

/// The «Language» menu. It stays in English so it can be found whatever is selected.
/// The choice is stored in [`LANGUAGE_FILE`].
#[cfg(feature = "egui")]
pub fn menu(ui: &mut egui::Ui) {
    ui.menu_button("Language", |ui| {
        for (i, name) in NAMES.iter().enumerate() {
            if ui.selectable_label(index() == i, *name).clicked() {
                set_index(i);
                let _ = save_language_file();
                ui.ctx().request_repaint();
                ui.close_menu();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "Fil\tFile\tDatei\tFichier\n\
        Flere utganger skriver til '{}'\tSeveral outputs write to '{}'\tMehrere Ausgänge schreiben auf '{}'\tPlusieurs sorties écrivent sur '{}'\n\
        Første linje\\nAndre\tFirst line\\nSecond\tErste Zeile\\nZweite\tPremière ligne\\nDeuxième\n";

    fn sample() -> &'static HashMap<&'static str, [&'static str; 4]> {
        static ROWS: OnceLock<HashMap<&'static str, [&'static str; 4]>> = OnceLock::new();
        ROWS.get_or_init(|| build(&[SAMPLE]))
    }

    #[cfg(windows)]
    #[test]
    fn windows_own_texts_follow_the_language() {
        let text = || std::io::Error::from_raw_os_error(10065).to_string();
        // Not through the global language, which other tests change.
        std::thread::spawn(move || {
            system_language(0);
            assert!(text().contains("unreachable host"), "{}", text());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn formatting_keeps_user_identifiers_literal() {
        assert_eq!(
            format_text("Block {}: {}", &["Motor{}", "Missing input"]),
            "Block Motor{}: Missing input"
        );
        assert_eq!(format_text("{} / {}", &["A"]), "{} / {}");
    }

    #[test]
    fn every_language_formats_without_changing_identifiers() {
        let row = SAMPLE.lines().nth(1).unwrap();
        for template in row.split('\t') {
            let formatted = format_text(template, &["Motor{}"]);
            assert!(formatted.contains("'Motor{}'"));
            assert_eq!(formatted.matches("Motor{}").count(), 1);
        }
    }

    #[test]
    fn rows_are_found_by_norwegian_and_by_english_text_with_line_breaks() {
        let rows = sample();
        assert_eq!(rows.get("Fil"), rows.get("File"));
        assert_eq!(rows["File"][0], "Fil");
        assert!(!rows.contains_key("not in the catalog"));
        assert_eq!(rows["First line\nSecond"][0], "Første linje\nAndre");
        assert_eq!(lookup(rows, "not in the catalog"), "not in the catalog");
    }

    #[test]
    fn language_codes_and_arguments() {
        assert!(set_code("NO"));
        assert_eq!(code(), "nb");
        assert!(!set_code("sv"));
        assert_eq!(code(), "nb");
        assert!(apply_language_argument(&[
            "tool".into(),
            "--language".into(),
            "de".into()
        ]));
        assert_eq!(code(), "de");
        assert!(apply_language_argument(&["--language=fr".into()]));
        assert_eq!(code(), "fr");
        assert!(!apply_language_argument(&["--language".into()]));
        set_index(0);
    }

    #[test]
    fn validation_finds_broken_rows() {
        assert!(validate(SAMPLE).is_ok());
        assert!(validate("a\tb\tc\n").unwrap_err().contains("4 columns"));
        assert!(validate("a\tb\tc\td\na\te\tf\tg\n")
            .unwrap_err()
            .contains("duplicate"));
        assert!(validate("{}\tb\tc\td\n")
            .unwrap_err()
            .contains("placeholder"));
    }
}
