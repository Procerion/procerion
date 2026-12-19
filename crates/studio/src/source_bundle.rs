//! Deterministic, device-scoped ST source assembly for a single entry program: the parts come
//! from the project's objects here, the text is put together in procerion-codegen (MIT).
use crate::objects::{Kind, Language, Object};
use procerion_codegen::assembly::{assemble, Member, Part, Place};
pub fn assemble_entries(
    entries: &[(String, Option<usize>, String)],
    owner: Option<u64>,
    objects: &[Object],
) -> String {
    let mut parts = Vec::new();
    for (index, object) in objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.owner == owner && o.kind != Kind::Program && !o.kind.is_member())
    {
        // SFC function blocks build to ST; one that does not compile is left out here and
        // reported by `check` before a build.
        let text = match object.language {
            Language::St => std::borrow::Cow::Borrowed(object.source.as_str()),
            Language::Sfc if object.kind == Kind::FunctionBlock => match object.sfc_source() {
                Ok(text) => std::borrow::Cow::Owned(text),
                Err(_) => continue,
            },
            _ => continue,
        };
        let members = if object.kind.has_members() {
            members(object, owner, objects)
                .map(|(member_index, member)| Member { name: &member.name, object: member_index, text: &member.source })
                .collect()
        } else {
            Vec::new()
        };
        let place = match object.kind {
            Kind::Interface => Place::Before("END_INTERFACE"),
            Kind::Class => Place::Before("END_CLASS"),
            _ => Place::AfterDeclarations,
        };
        parts.push(Part { name: &object.name, object: index, text, place, members });
    }
    assemble(&parts, entries)
}

/// The methods and properties of `object` (in tree order).
pub fn members<'a>(object: &'a Object, owner: Option<u64>, objects: &'a [Object]) -> impl Iterator<Item = (usize, &'a Object)> {
    objects.iter().enumerate().filter(move |(_, member)| {
        member.owner == owner
            && member.kind.is_member()
            && member.language == Language::St
            && member.parent.as_deref().is_some_and(|parent| parent.eq_ignore_ascii_case(&object.name))
    })
}




/// The first SFC function block of the device that does not compile, or the first method that
/// does not match the interface its block implements, as a build error.
pub fn check(owner: Option<u64>, objects: &[Object]) -> Result<(), String> {
    for object in objects.iter().filter(|o| o.owner == owner && o.kind == Kind::FunctionBlock && o.language == Language::Sfc) {
        object.sfc_source()?;
    }
    check_interfaces(owner, objects)
}

/// The first property of an interface of `owner`, as `Interface.Property`: a property object
/// under the interface, or one written in its own text (0.999.177).
pub fn interface_property(owner: Option<u64>, objects: &[Object]) -> Option<String> {
    objects.iter().filter(|o| o.owner == owner && o.kind == Kind::Interface).find_map(|interface| {
        if let Some((_, property)) = members(interface, owner, objects).find(|(_, m)| m.kind == Kind::Property) {
            return Some(format!("{}.{}", interface.name, property.name));
        }
        let mut words = st_language::lex(&interface.source, st_language::Dialect::Portable)
            .into_iter()
            .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
            .map(|t| &interface.source[t.bytes]);
        while let Some(word) = words.next() {
            if word.eq_ignore_ascii_case("PROPERTY") {
                return Some(format!("{}.{}", interface.name, words.next().unwrap_or("?")));
            }
        }
        None
    })
}

/// The first class of `owner`: a class object, or a CLASS written in the text of another ST object
/// (0.999.181). Classes are rewritten for STruC++ 0.8.1 only, so OpenPLC builds cannot take them.
pub fn first_class(owner: Option<u64>, objects: &[Object]) -> Option<String> {
    if let Some(class) = objects.iter().find(|o| o.owner == owner && o.kind == Kind::Class) {
        return Some(class.name.clone());
    }
    objects.iter().filter(|o| o.owner == owner && o.language == Language::St).find_map(|object| {
        let mut words = st_language::lex(&object.source, st_language::Dialect::Portable)
            .into_iter()
            .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
            .map(|t| &object.source[t.bytes]);
        while let Some(word) = words.next() {
            if word.eq_ignore_ascii_case("CLASS") {
                return Some(words.find(|w| !w.eq_ignore_ascii_case("ABSTRACT") && !w.eq_ignore_ascii_case("FINAL")).unwrap_or("?").to_owned());
            }
        }
        None
    })
}

/// The first UNION type or variable of the device's ST, by the name in front of it: OpenPLC builds
/// with STruC++ 0.7.0, which has no unions, and only the Procerion runtime rewrites them (0.999.246).
pub fn first_union(owner: Option<u64>, objects: &[Object]) -> Option<String> {
    objects.iter().filter(|o| o.owner == owner && o.language == Language::St).find_map(|object| {
        let words: Vec<&str> = st_language::lex(&object.source, st_language::Dialect::Portable)
            .into_iter()
            .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
            .map(|t| &object.source[t.bytes])
            .collect();
        let at = words.iter().position(|w| w.eq_ignore_ascii_case("UNION"))?;
        Some(if at >= 2 && words[at - 1] == ":" { words[at - 2] } else { "?" }.to_owned())
    })
}

/// A method's return type and inputs, written the same way however they were spaced.
fn signature(source: &str) -> (String, String) {
    let tokens: Vec<String> = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
        .map(|t| source[t.bytes].to_ascii_uppercase())
        .collect();
    let first_section = tokens.iter().position(|t| t.starts_with("VAR")).unwrap_or(tokens.len());
    let result = tokens[..first_section].iter().position(|t| t == ":").map_or(String::new(), |colon| tokens[colon + 1..first_section].join(" "));
    let mut inputs = String::new();
    let mut inside = false;
    for token in &tokens {
        match token.as_str() {
            "VAR_INPUT" => inside = true,
            "END_VAR" => inside = false,
            _ if inside => {
                inputs.push_str(token);
                inputs.push(' ');
            }
            _ => {}
        }
    }
    (result, inputs.trim_end().to_owned())
}

/// The interfaces a function block names after IMPLEMENTS.
fn implemented(source: &str) -> Vec<String> {
    let tokens: Vec<&str> = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
        .map(|t| &source[t.bytes])
        .collect();
    let Some(at) = tokens.iter().position(|t| t.eq_ignore_ascii_case("IMPLEMENTS")) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut i = at + 1;
    while let Some(name) = tokens.get(i) {
        names.push(name.to_string());
        if tokens.get(i + 1) != Some(&",") {
            break;
        }
        i += 2;
    }
    names
}

/// Each method an interface declares as a method object must be in the blocks that implement it
/// with the same return type and inputs. STruC++ 0.7.0 finds a missing one, but lets a different
/// one through to C++, which then fails with "abstract class" (0.999.168).
fn check_interfaces(owner: Option<u64>, objects: &[Object]) -> Result<(), String> {
    for block in objects.iter().filter(|o| o.owner == owner && matches!(o.kind, Kind::FunctionBlock | Kind::Class)) {
        let text = match block.language {
            Language::Sfc => match block.sfc_source() {
                Ok(text) => text,
                Err(_) => continue,
            },
            _ => block.source.clone(),
        };
        for name in implemented(&text) {
            let Some(interface) = objects.iter().find(|o| o.owner == owner && o.kind == Kind::Interface && o.name.eq_ignore_ascii_case(&name)) else {
                continue;
            };
            for (_, wanted) in members(interface, owner, objects).filter(|(_, m)| m.kind == Kind::Method) {
                let Some((_, method)) = members(block, owner, objects).find(|(_, m)| m.kind == Kind::Method && m.name.eq_ignore_ascii_case(&wanted.name)) else {
                    continue;
                };
                let (want, have) = (signature(&wanted.source), signature(&method.source));
                if want.0 != have.0 {
                    return Err(crate::i18n::format(
                        "{}.{} returns {}, but the interface {} has {}.",
                        &[&block.name, &method.name, &have.0, &interface.name, &want.0],
                    ));
                }
                if want.1 != have.1 {
                    return Err(crate::i18n::format(
                        "{}.{} has other inputs than in the interface {}: {} instead of {}.",
                        &[&block.name, &method.name, &interface.name, &or_none(&have.1), &or_none(&want.1)],
                    ));
                }
            }
        }
    }
    Ok(())
}

fn or_none(inputs: &str) -> String {
    if inputs.is_empty() { "-".into() } else { inputs.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use procerion_codegen::assembly::after_declarations;
    /// Studio 0.999.168: methods and properties build inside their function block, and the
    /// interface's methods inside it; a message finds the object and its own line.
    #[test]
    fn members_build_inside_their_parent_and_messages_find_them() {
        let mut motor = Object::new(Some(1), "Motor".into(), Kind::FunctionBlock, Language::St, "BOOL");
        motor.source = "FUNCTION_BLOCK Motor IMPLEMENTS I_Run\nVAR S : INT; END_VAR\nS := S + 1;\nEND_FUNCTION_BLOCK\n".into();
        let interface = Object::new(Some(1), "I_Run".into(), Kind::Interface, Language::St, "BOOL");
        let prototype = Object::member(Some(1), "I_Run", true, "Run".into(), Kind::Method, "INT");
        let mut run = Object::member(Some(1), "Motor", false, "Run".into(), Kind::Method, "INT");
        run.source = "METHOD PUBLIC Run : INT\nVAR_INPUT\nEND_VAR\nRun := S;\nEND_METHOD\n".into();
        let speed = Object::member(Some(1), "motor", false, "Speed".into(), Kind::Property, "INT");
        let elsewhere = Object::member(Some(2), "Motor", false, "Run".into(), Kind::Method, "INT");
        let objects = vec![interface, motor, run, prototype, speed, elsewhere];
        let source = assemble_entries(&[("Main".into(), None, "PROGRAM Main\nEND_PROGRAM\n".into())], Some(1), &objects);
        // For a look with the compiler: PROCERION_MEMBERS_ST=<file>.
        if let Some(path) = std::env::var_os("PROCERION_MEMBERS_ST") {
            std::fs::write(path, &source).unwrap();
        }
        // The interface with its prototype, the block with its method and property before its end.
        let at = |text: &str| source.find(text).unwrap_or_else(|| panic!("{text} in {source}"));
        assert!(at("INTERFACE I_Run") < at("METHOD Run : INT") && at("METHOD Run : INT") < at("END_INTERFACE"));
        // STruC++ wants them after the declarations and before the body.
        assert!(at("END_VAR") < at("METHOD PUBLIC Run") && at("PROPERTY PUBLIC Speed") < at("S := S + 1;"));
        assert_eq!(source.matches("METHOD PUBLIC Run").count(), 1, "not the other device's method");
        // Line 4 of the method is in the method; the block's body after it is its line 3, its end
        // line 4.
        let line_of = |text: &str| source[..at(text)].matches('\n').count() + 1;
        let diagnostic = crate::build_diagnostics::locate(&source, line_of("Run := S;"), 1, String::new());
        assert_eq!((diagnostic.object, diagnostic.line), (Some(2), 4));
        let diagnostic = crate::build_diagnostics::locate(&source, line_of("S := S + 1;"), 1, String::new());
        assert_eq!((diagnostic.source.as_str(), diagnostic.object, diagnostic.line), ("Motor", Some(1), 3));
        let diagnostic = crate::build_diagnostics::locate(&source, line_of("END_FUNCTION_BLOCK"), 1, String::new());
        assert_eq!((diagnostic.object, diagnostic.line), (Some(1), 4));
        // The place after the declarations: header lists, several sections, comments.
        let block = "FUNCTION_BLOCK FINAL B EXTENDS A IMPLEMENTS I, J (* x *)\nVAR_INPUT X : INT; END_VAR\nVAR Y : INT; END_VAR\nY := X;\nEND_FUNCTION_BLOCK";
        assert_eq!(&block[after_declarations(block).unwrap()..], "Y := X;\nEND_FUNCTION_BLOCK");
        let bare = "FUNCTION_BLOCK B\nY := 1;\nEND_FUNCTION_BLOCK";
        assert_eq!(&bare[after_declarations(bare).unwrap()..], "Y := 1;\nEND_FUNCTION_BLOCK");
        // The method matches the interface's; a different return type or input does not.
        assert!(check(Some(1), &objects).is_ok());
        let mut objects = objects;
        let original = objects[2].source.clone();
        objects[2].source = original.replace("Run : INT", "Run : DINT");
        assert!(check(Some(1), &objects).unwrap_err().contains("returns DINT"));
        objects[2].source = original;
        let original = objects[3].source.clone();
        objects[3].source = original.replace("VAR_INPUT\n", "VAR_INPUT\n    X : INT;\n");
        let error = check(Some(1), &objects).unwrap_err();
        assert!(error.contains("X : INT ;"), "{error}");
        objects[3].source = original;
        assert_eq!(implemented("FUNCTION_BLOCK B EXTENDS A IMPLEMENTS I, J\nEND_FUNCTION_BLOCK"), ["I", "J"]);
        // Without members a block stays as it was.
        let alone = assemble_entries(&[], Some(1), &objects[1..2]);
        assert!(alone.contains("S := S + 1;\nEND_FUNCTION_BLOCK\n") && !alone.contains("\"line\""));
    }
    #[test]
    fn sfc_function_blocks_build_with_the_program_and_a_broken_one_stops_the_build() {
        let mut block = Object::new(Some(1), "Sequence".into(), Kind::FunctionBlock, Language::Sfc, "BOOL");
        block.declarations = "VAR_INPUT\n    Go : BOOL;\nEND_VAR".into();
        let mut objects = vec![block];
        let source = assemble_entries(&[("Entry".into(), None, "PROGRAM Entry END_PROGRAM".into())], Some(1), &objects);
        assert!(source.contains("FUNCTION_BLOCK Sequence\nVAR_INPUT"), "{source}");
        assert!(source.contains("END_FUNCTION_BLOCK"));
        assert!(check(Some(1), &objects).is_ok());
        objects[0].sfc.steps.iter_mut().for_each(|step| step.initial = false);
        assert!(check(Some(1), &objects).is_err());
        let source = assemble_entries(&[("Entry".into(), None, "PROGRAM Entry END_PROGRAM".into())], Some(1), &objects);
        assert!(!source.contains("Sequence"), "a chart that does not compile is left out");
    }
    #[test]
    fn dependencies_stay_with_their_device_and_exclude_other_programs() {
        let objects = vec![
            Object::new(
                Some(1),
                "Helper".into(),
                Kind::Function,
                Language::St,
                "BOOL",
            ),
            Object::new(
                Some(2),
                "OtherDevice".into(),
                Kind::Function,
                Language::St,
                "BOOL",
            ),
            Object::new(
                Some(1),
                "OtherProgram".into(),
                Kind::Program,
                Language::St,
                "BOOL",
            ),
        ];
        let source = assemble_entries(
            &[("Entry".into(), None, "PROGRAM Entry END_PROGRAM".into())],
            Some(1),
            &objects,
        );
        assert!(source.contains("FUNCTION Helper"));
        assert!(!source.contains("OtherDevice"));
        assert!(!source.contains("OtherProgram"));
        assert!(source.ends_with("PROGRAM Entry END_PROGRAM\n(* @procerion-end-source *)\n"));
    }
}
