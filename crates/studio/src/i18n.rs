//! Studio's UI catalog on top of the shared `procerion-i18n` crate.
//! Untranslated technical diagnostics retain their source text.
pub use procerion_i18n::{code, index, set_index, save_language_file, NAMES};
const CATALOG: &str = include_str!("translations.tsv");
/// Installs Studio's catalog and the language stored by the last session, or the one given
/// with `--language <code>` for this run only (the stored choice is not changed).
pub fn load() {
    procerion_i18n::install(&[CATALOG, plc_runtime_client::CATALOG, plc_catalog::CATALOG, procerion_codegen::CATALOG]);
    procerion_i18n::set_language_file(plc_studio::state::path("language"));
    procerion_i18n::load_language_file();
    let args: Vec<String> = std::env::args().collect();
    procerion_i18n::apply_language_argument(&args);
}
/// The text in the current language. The catalog is installed on first use, so lookups
/// never depend on whether `load` ran first (tests, early start-up).
pub fn tr(text: &str) -> &str {
    procerion_i18n::install(&[CATALOG, plc_runtime_client::CATALOG, plc_catalog::CATALOG, procerion_codegen::CATALOG]);
    procerion_i18n::tr(text)
}
/// Translates a template and inserts the values in place of each `{}`.
pub fn format(text: &str, values: &[&str]) -> String {
    procerion_i18n::install(&[CATALOG, plc_runtime_client::CATALOG, plc_catalog::CATALOG, procerion_codegen::CATALOG]);
    procerion_i18n::format(text, values)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_is_valid() {
        procerion_i18n::validate(CATALOG).unwrap();
        // Line breaks are written as \n in the catalog.
        assert!(CATALOG.lines().any(|row| row.contains("\\n")));
    }
    /// Every `tr("…")` and `i18n::format("…")` literal in Studio has a catalog row, so no
    /// Norwegian text shows in another language and no English text stays untranslated.
    #[test]
    fn every_translated_literal_has_a_catalog_row() {
        let mut keys = std::collections::HashSet::new();
        for row in CATALOG.lines() {
            for field in row.split('\t').take(2) {
                keys.insert(field.replace("\\n", "\n"));
            }
        }
        let call =
            regex::Regex::new(r#"\b(?:tr|(?:procerion_)?i18n::format|i18n::tr)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
        let escape = regex::Regex::new(r"\\u\{([0-9a-fA-F]+)\}").unwrap();
        let mut missing = Vec::new();
        let mut files = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            // This file only names the calls in its own comments.
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("i18n.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for found in call.captures_iter(&text) {
                let literal = escape
                    .replace_all(&found[1], |c: &regex::Captures| {
                        char::from_u32(u32::from_str_radix(&c[1], 16).unwrap())
                            .unwrap()
                            .to_string()
                    })
                    .replace("\\n", "\n")
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\");
                if !keys.contains(&literal) {
                    let file = path.file_name().unwrap().to_string_lossy().into_owned();
                    missing.push(format!("{file}: {literal:?}"));
                }
            }
        }
        assert!(missing.is_empty(), "literals without a catalog row:\n{}", missing.join("\n"));
    }
    #[test]
    fn task_catalog_formats_all_four_languages_without_changing_identifiers() {
        let row = CATALOG
            .lines()
            .find(|row| row.starts_with("Flere utganger skriver til '{}'\t"))
            .unwrap();
        for template in row.split('\t') {
            let formatted = template.replacen("{}", "Motor{}", 1);
            assert!(formatted.contains("'Motor{}'"));
        }
        assert!(CATALOG.lines().any(|row| row.starts_with("Fil\tFile\t")));
    }
}
