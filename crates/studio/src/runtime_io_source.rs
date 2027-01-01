//! Guarded navigation from runtime PLC addresses and explicit declaration candidates.
use crate::{build_diagnostics, objects, Studio, Tab};
use eframe::egui;
use std::{collections::BTreeMap, sync::Arc};
pub struct Request {
    pub source: Arc<str>,
    pub diagnostic: build_diagnostics::Diagnostic,
}
pub struct Candidate {
    pub name: String,
    pub datatype: String,
    pub diagnostic: build_diagnostics::Diagnostic,
}
pub struct Declarations {
    pub source: Arc<str>,
    entries: BTreeMap<String, Option<build_diagnostics::Diagnostic>>,
    names: BTreeMap<String, String>,
    candidates: BTreeMap<String, Vec<Candidate>>,
}
impl Declarations {
    pub fn candidates(&self, plc: &str) -> &[Candidate] {
        let Ok((area, kind, index)) = crate::runtime_io::point_location(plc) else {
            return &[];
        };
        self.candidates
            .get(&crate::runtime_io::point_address(area, kind, index))
            .map_or(&[], Vec::as_slice)
    }
    pub fn binding_help(&self, plc: &str) -> String {
        let Ok((area, kind, index)) = crate::runtime_io::point_location(plc) else {
            return "Invalid PLC address".into();
        };
        let expected = crate::runtime_io::point_datatype(kind);
        let key = crate::runtime_io::point_address(area, kind, index);
        match self.candidates.get(&key) {
            None => format!("Missing declaration. Expected: Name AT {key} : {expected};"),
            Some(items) if items.len() > 1 => format!(
                "Multiple declarations use {key}: {}. Each PLC address must have one declaration.",
                items
                    .iter()
                    .map(|item| format!("{} : {}", item.name, item.datatype))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Some(items) => {
                let Candidate { name, datatype, .. } = &items[0];
                if datatype.eq_ignore_ascii_case(expected) {
                    format!("{name} AT {key} : {datatype};\nDouble-click to open the declaration.")
                } else {
                    format!("{name} uses {datatype} at {key}; expected {expected}.")
                }
            }
        }
    }
    pub fn name(&self, plc: &str) -> Option<&str> {
        self.get(plc)?;
        let (area, kind, index) = crate::runtime_io::point_location(plc).ok()?;
        self.names
            .get(&crate::runtime_io::point_address(area, kind, index))
            .map(String::as_str)
    }
    pub fn contains(&self, plc: &str) -> bool {
        crate::runtime_io::point_location(plc).is_ok_and(|(area, kind, index)| {
            self.entries
                .contains_key(&crate::runtime_io::point_address(area, kind, index))
        })
    }
    pub fn get(&self, plc: &str) -> Option<&build_diagnostics::Diagnostic> {
        let (area, kind, index) = crate::runtime_io::point_location(plc).ok()?;
        self.entries
            .get(&crate::runtime_io::point_address(area, kind, index))
            .and_then(Option::as_ref)
    }
}
pub(crate) fn parse(source: &str) -> Declarations {
    let mut bytes = source.as_bytes().to_vec();
    for token in st_language::lex(source, st_language::Dialect::Portable) {
        if matches!(
            token.kind,
            st_language::Kind::Comment | st_language::Kind::String
        ) {
            bytes[token.bytes].fill(b' ');
        }
    }
    let clean = String::from_utf8(bytes).expect("Blanked complete tokens preserve UTF-8");
    let re =
        regex::Regex::new(r"(?i)\b([a-z_][a-z_0-9]*)\s+AT\s*(%[IQ]X[0-9]+\.[0-7]|%I[WD][0-9]+)\s*:\s*([a-z_][a-z_0-9]*)\b")
            .unwrap();
    let mut entries = BTreeMap::new();
    let mut names = BTreeMap::new();
    let mut candidates: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    for capture in re.captures_iter(&clean) {
        let Ok((area, kind, index)) = crate::runtime_io::point_location(&capture[2]) else {
            continue;
        };
        let expected = crate::runtime_io::point_datatype(kind);
        // Wrong-type or duplicate bindings cannot be auto-resolved; users may explicitly select a candidate.
        let correct_type = capture[3].eq_ignore_ascii_case(expected);
        let offset = capture.get(1).unwrap().start();
        let line = source[..offset].bytes().filter(|b| *b == b'\n').count() + 1;
        let start = source[..offset].rfind('\n').map_or(0, |index| index + 1);
        let column = source[start..offset].chars().count() + 1;
        let diagnostic =
            build_diagnostics::locate(source, line, column, "Runtime I/O declaration".into());
        let key = crate::runtime_io::point_address(area, kind, index);
        candidates.entry(key.clone()).or_default().push(Candidate {
            name: capture[1].to_owned(),
            datatype: capture[3].to_owned(),
            diagnostic: diagnostic.clone(),
        });
        names
            .entry(key.clone())
            .or_insert_with(|| capture[1].to_owned());
        entries
            .entry(key)
            .and_modify(|value| *value = None)
            .or_insert(correct_type.then_some(diagnostic));
    }
    Declarations {
        source: Arc::from(source),
        entries,
        names,
        candidates,
    }
}
pub fn lookup(ctx: &egui::Context, source: &str) -> Arc<Declarations> {
    let id = egui::Id::unique("runtime-io-declaration-lookup");
    ctx.data_mut(|data| {
        if let Some(value) = data
            .get_temp::<Arc<Declarations>>(id)
            .filter(|value| value.source.as_ref() == source)
        {
            return value;
        }
        let value = Arc::new(parse(source));
        data.insert_temp(id, value.clone());
        value
    })
}
impl Studio {
    pub(super) fn reveal_runtime_declaration(&mut self, owner: u64, request: Request) -> bool {
        if self.active_device != Some(owner)
            || !self
                .device_analysis_source()
                .is_ok_and(|source| source == request.source.as_ref())
        {
            return false;
        }
        let issue = request.diagnostic;
        if let Some(index) = issue.object {
            let Some(object) = self
                .objects
                .get_mut(index)
                .filter(|object| object.owner == Some(owner) && object.name == issue.source)
            else {
                return false;
            };
            let revealed = if object.language == objects::Language::St {
                if let Some(range) = build_diagnostics::range(&object.source, &issue) {
                    object.editor.reveal(range);
                    true
                } else {
                    false
                }
            } else {
                object.reveal_fbd_diagnostic(&issue)
            };
            if revealed {
                self.open(Tab::Object(index));
            }
            revealed
        } else if let Some(range) = build_diagnostics::range(&self.source, &issue) {
            self.editor.reveal(range);
            self.open(Tab::Main);
            true
        } else {
            false
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dint_navigation_is_typed_canonical_and_unambiguous() {
        let source = "PROGRAM Main\nVAR\nPrice AT %id00100 : DINT;\nEND_VAR\nEND_PROGRAM";
        let declarations = parse(source);
        assert!(declarations.contains("%ID100"));
        assert_eq!(declarations.get("%ID100").unwrap().line, 3);
        assert!(parse("VAR Price AT %ID100:REAL; END_VAR")
            .get("%ID100")
            .is_none());
        assert!(
            parse(&format!("{source} VAR Alias AT %ID100:REAL; END_VAR"))
                .get("%ID100")
                .is_none()
        );
        assert!(parse("(* Fake AT %ID100:DINT; *)").get("%ID100").is_none());
        assert!(declarations.get("%QD100").is_none());
    }
    #[test]
    fn lookup_ignores_comments_strings_and_handles_unicode_crlf_columns() {
        let document="PROGRAM Main\r\nVAR\r\n(* blå *) A AT %QX00.0:BOOL;\r\nText:STRING:='Fake AT %QX0.1:BOOL;';\r\nEND_VAR\r\nEND_PROGRAM";
        let source = format!(
            "{}{}",
            build_diagnostics::marker("Entry program", None),
            document
        );
        let declarations = parse(&source);
        let issue = declarations.get("%QX0.0").unwrap();
        assert_eq!(issue.line, 3);
        let range = build_diagnostics::range(document, issue).unwrap();
        assert_eq!(
            document
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "A"
        );
        assert!(declarations.get("%QX0.1").is_none());
    }
    #[test]
    fn ambiguous_locations_do_not_navigate_and_cache_follows_source() {
        let ctx = egui::Context::default();
        let source = "VAR A AT %QX0.0:BOOL; END_VAR";
        let first = lookup(&ctx, source);
        assert!(Arc::ptr_eq(&first, &lookup(&ctx, source)));
        let duplicate = format!("{source} VAR B AT %QX00.0:BOOL; END_VAR");
        let next = lookup(&ctx, &duplicate);
        assert!(next.get("%QX0.0").is_none());
        assert!(!Arc::ptr_eq(&first, &next));
    }
    #[test]
    fn binding_names_require_unique_correctly_typed_declarations() {
        let declarations = parse("VAR PriceValue AT %id00104:DINT; END_VAR");
        assert_eq!(declarations.name("%ID104"), Some("PriceValue"));
        assert!(parse("VAR A AT %ID104:REAL; END_VAR")
            .name("%ID104")
            .is_none());
        assert!(parse("VAR A AT %ID104:DINT; B AT %ID00104:DINT; END_VAR")
            .name("%ID104")
            .is_none());
        assert!(parse("(* VAR Fake AT %ID104:DINT; END_VAR *)")
            .name("%ID104")
            .is_none());
    }
    #[test]
    fn binding_help_explains_missing_wrong_type_and_duplicate_names() {
        assert!(parse("")
            .binding_help("%ID104")
            .contains("Name AT %ID104 : DINT;"));
        assert!(parse("VAR Price AT %ID104:REAL; END_VAR")
            .binding_help("%ID104")
            .contains("Price uses REAL"));
        let duplicates =
            parse("VAR A AT %ID104:DINT; B AT %ID00104:REAL; END_VAR").binding_help("%ID104");
        assert!(duplicates.contains("A : DINT, B : REAL"));
        assert!(parse("VAR Price AT %ID104:DINT; END_VAR")
            .binding_help("%ID104")
            .contains("Double-click"));
    }
    #[test]
    fn conflict_candidates_navigate_explicitly_to_main_and_gvl_with_stale_guards() {
        let mut studio = studio();
        studio.source = "PROGRAM Main VAR Price AT %ID104:REAL; END_VAR END_PROGRAM".into();
        let mut gvl = objects::Object::new(
            Some(42),
            "Signals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "DINT",
        );
        gvl.source = "VAR_GLOBAL Alias AT %ID00104:DINT; END_VAR".into();
        studio.objects = vec![gvl];
        let source = studio.device_analysis_source().unwrap();
        let declarations = parse(&source);
        assert!(declarations.get("%ID104").is_none());
        let candidates = declarations.candidates("%id00104");
        assert_eq!(candidates.len(), 2);
        let main_index = candidates
            .iter()
            .position(|candidate| candidate.name == "Price")
            .unwrap();
        let gvl_index = candidates
            .iter()
            .position(|candidate| candidate.name == "Alias")
            .unwrap();
        assert_eq!(candidates[main_index].datatype, "REAL");
        assert_eq!(candidates[gvl_index].diagnostic.object, Some(0));
        let request = |index: usize| Request {
            source: declarations.source.clone(),
            diagnostic: candidates[index].diagnostic.clone(),
        };
        assert!(studio.reveal_runtime_declaration(42, request(main_index)));
        assert_eq!(studio.active, Tab::Main);
        assert!(studio.reveal_runtime_declaration(42, request(gvl_index)));
        assert_eq!(studio.active, Tab::Object(0));
        assert!(!studio.reveal_runtime_declaration(43, request(gvl_index)));
        studio.objects[0].source.push(' ');
        assert!(!studio.reveal_runtime_declaration(42, request(gvl_index)));
        assert!(declarations.candidates("%ID103").is_empty());
    }
    fn studio() -> Studio {
        let mut s = Studio::new();
        s.active_device = Some(42);
        s.objects.clear();
        s.source = "PROGRAM Main VAR Output AT %QX0.0:BOOL; END_VAR END_PROGRAM".into();
        s
    }
    #[test]
    fn navigation_opens_main_and_rejects_changed_source_or_device() {
        let mut studio = studio();
        let source = studio.device_analysis_source().unwrap();
        let declarations = parse(&source);
        let request = || Request {
            source: declarations.source.clone(),
            diagnostic: declarations.get("%QX0.0").unwrap().clone(),
        };
        assert!(studio.reveal_runtime_declaration(42, request()));
        assert_eq!(studio.active, Tab::Main);
        assert!(!studio.reveal_runtime_declaration(43, request()));
        studio.source.push(' ');
        assert!(!studio.reveal_runtime_declaration(42, request()));
    }
    #[test]
    fn navigation_follows_gvl_object_and_keeps_other_devices_out_of_lookup() {
        let mut studio = studio();
        let mut gvl = objects::Object::new(
            Some(42),
            "Signals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL Feedback AT %IX0.0:BOOL; END_VAR".into();
        let mut other = objects::Object::new(
            Some(43),
            "Other".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        other.source = gvl.source.clone();
        other.owner = Some(43);
        other.name = "Other".into();
        studio.objects = vec![gvl, other];
        let source = studio.device_analysis_source().unwrap();
        let declarations = parse(&source);
        let diagnostic = declarations.get("%IX0.0").unwrap().clone();
        assert_eq!(diagnostic.object, Some(0));
        assert!(studio.reveal_runtime_declaration(
            42,
            Request {
                source: declarations.source,
                diagnostic
            }
        ));
        assert_eq!(studio.active, Tab::Object(0));
    }
}
