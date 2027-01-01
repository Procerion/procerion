//! Project-tree object actions. No runtime operations or implicit cross-source refactoring.
use super::*;

pub(super) struct Dialog {
    index: usize,
    snapshot: String,
    name: String,
    delete: bool,
    error: String,
    focus: bool,
    preview: Option<TypePlan>,
    program: Option<ProgramPlan>,
    gvl: Option<GvlPlan>,
    function: Option<FunctionPlan>,
    deletion: Option<DeleteReview>,
}
struct FunctionPlan {
    name: String,
    context: String,
    edits: Vec<TypeEdit>,
    diagrams: Vec<DiagramEdit>,
}
fn function_uses(source: &str, old: &str, new: &str, definition: bool) -> Result<String, String> {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|token| {
            !matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    let text = |index: usize| {
        tokens
            .get(index)
            .map(|token| &source[token.bytes.clone()])
            .unwrap_or("")
    };
    let mut inside = false;
    let mut headers = 0;
    let mut ranges = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if text(index).eq_ignore_ascii_case("END_FUNCTION") {
            inside = false;
        }
        if token.kind != st_language::Kind::Identifier || !text(index).eq_ignore_ascii_case(old) {
            continue;
        }
        let previous = index.checked_sub(1).map(text).unwrap_or("");
        if definition && previous.eq_ignore_ascii_case("FUNCTION") {
            inside = true;
            headers += 1;
        } else {
            let direct_call = text(index + 1) == "(" && !matches!(previous, "." | ":");
            let return_assignment = inside
                && text(index + 1) == ":"
                && text(index + 2) == "="
                && matches!(
                    previous.to_ascii_uppercase().as_str(),
                    "END_VAR" | ";" | "THEN" | "ELSE" | "DO" | "REPEAT"
                );
            if !direct_call && !return_assignment {
                return Err("Ambiguous or unsupported function use. Only direct calls and plain assignments to this function's return value can be renamed.".into());
            }
        }
        ranges.push(token.bytes.clone());
    }
    if definition && headers != 1 {
        return Err("The source must contain exactly one matching FUNCTION declaration.".into());
    }
    let mut result = source.to_owned();
    for range in ranges.into_iter().rev() {
        result.replace_range(range, new);
    }
    Ok(result)
}
struct GvlPlan {
    name: String,
    context: String,
    mappings: Vec<GlobalMappingEdit>,
}
struct GlobalMappingEdit {
    coupler: u64,
    slot: u16,
    channel: u16,
    after: io_mapping::Target,
    label: String,
}
struct ProgramPlan {
    name: String,
    context: String,
    before: String,
    source: String,
    task_changes: Vec<String>,
}
struct DeleteReview {
    owner: Option<u64>,
    context: String,
    references: Vec<Reference>,
    truncated: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    label: String,
    jump: Jump,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Jump {
    Source {
        object: Option<usize>,
        declarations: bool,
        range: std::ops::Range<usize>,
    },
    Fbd {
        object: usize,
        network: u64,
        block: u64,
        execute: Option<std::ops::Range<usize>>,
    },
    Object(usize),
    Task(usize),
    Mapping {
        coupler: u64,
        slot: u16,
    },
}
impl Jump {
    fn at_range(&self, range: std::ops::Range<usize>) -> Self {
        match self {
            Self::Source {
                object,
                declarations,
                ..
            } => Self::Source {
                object: *object,
                declarations: *declarations,
                range,
            },
            Self::Fbd {
                object,
                network,
                block,
                execute,
            } => Self::Fbd {
                object: *object,
                network: *network,
                block: *block,
                execute: execute.as_ref().map(|_| range),
            },
            jump => jump.clone(),
        }
    }
}
fn global_names(source: &str) -> Vec<String> {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Whitespace | st_language::Kind::Comment
            )
        })
        .collect();
    let mut names = std::collections::BTreeSet::new();
    let mut global = false;
    let mut start = 0;
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        if text.eq_ignore_ascii_case("VAR_GLOBAL") {
            global = true;
            start = index + 1;
        } else if text.eq_ignore_ascii_case("END_VAR") {
            global = false;
        } else if global && text == ";" {
            let declaration = &tokens[start..index];
            if let Some(colon) = declaration
                .iter()
                .position(|t| &source[t.bytes.clone()] == ":")
            {
                for candidate in &declaration[..colon] {
                    if source[candidate.bytes.clone()].eq_ignore_ascii_case("AT") {
                        break;
                    }
                    if candidate.kind == st_language::Kind::Identifier {
                        names.insert(source[candidate.bytes.clone()].to_owned());
                    }
                }
            }
            start = index + 1;
        }
    }
    names.into_iter().collect()
}
fn source_references(
    source: &str,
    names: &[String],
    label: &str,
    jump: Jump,
    references: &mut Vec<Reference>,
) {
    if references.len() >= 201 {
        return;
    }
    let names: std::collections::BTreeSet<_> =
        names.iter().map(|name| name.to_ascii_uppercase()).collect();
    for token in st_language::lex(source, st_language::Dialect::Codesys) {
        if token.kind == st_language::Kind::Identifier
            && names.contains(&source[token.bytes.clone()].to_ascii_uppercase())
        {
            if references.len() >= 201 {
                return;
            }
            let line = source[..token.bytes.start]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1;
            let start = source[..token.bytes.start].chars().count();
            let end = start + source[token.bytes.clone()].chars().count();
            references.push(Reference {
                label: format!("{label} · line {line} · {}", &source[token.bytes]),
                jump: jump.at_range(start..end),
            });
        }
    }
}
#[derive(Clone)]
struct TypeEdit {
    object: Option<usize>,
    declarations: bool,
    label: String,
    before: String,
    after: String,
}
struct TypePlan {
    name: String,
    context: String,
    edits: Vec<TypeEdit>,
    diagrams: Vec<DiagramEdit>,
}
struct DiagramEdit {
    object: usize,
    document: networks::Document,
    changes: Vec<String>,
}
fn renamed_fbd(
    document: &networks::Document,
    old: &str,
    new: &str,
    function_block: bool,
) -> Result<(networks::Document, Vec<String>), String> {
    let mut renamed = document.clone();
    let mut changes = Vec::new();
    for network in &mut renamed.networks {
        for block in &mut network.graph.blocks {
            if [&block.execute_code, &block.binding, &block.numeric_value]
                .iter()
                .any(|text| st_rename::identifier_exists(text, old))
            {
                return Err(format!(
                    "Network {} / {}: code or binding references require semantic refactoring.",
                    network.id, block.name
                ));
            }
            let Some(definition) = &mut block.user_fb else {
                continue;
            };
            let object_match = definition.object_name.eq_ignore_ascii_case(old);
            let type_match = definition.type_name.eq_ignore_ascii_case(old);
            if !object_match && !type_match {
                continue;
            }
            if !function_block
                || !object_match
                || !type_match
                || block.kind != fbd::BlockKind::UserFb
            {
                return Err(format!("Network {} / {}: the cached project-block identity is ambiguous or mismatched.", network.id, block.name));
            }
            definition.validate()?;
            definition.object_name = new.into();
            definition.type_name = new.into();
            changes.push(format!(
                "Network {} / block {} / {}: {} → {}",
                network.id, block.id, block.name, old, new
            ));
        }
    }
    if !changes.is_empty() {
        renamed.validate()?;
    }
    Ok((renamed, changes))
}
// Only declaration type positions are accepted. Every other identifier use rejects
// the plan, including same-spelled field/variable names and enum qualifiers.
fn type_uses(
    source: &str,
    old: &str,
    new: &str,
    definition: Option<&str>,
) -> Result<String, String> {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    let mut in_var = false;
    let mut in_type = false;
    let mut replacements = Vec::new();
    let mut headers = 0;
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        if token.kind == st_language::Kind::Keyword {
            match text.to_ascii_uppercase().as_str() {
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_GLOBAL"
                | "VAR_EXTERNAL" | "VAR_TEMP" | "VAR_STAT" => in_var = true,
                "END_VAR" => in_var = false,
                "TYPE" => in_type = true,
                "END_TYPE" => in_type = false,
                _ => {}
            }
        }
        if token.kind != st_language::Kind::Identifier || !text.eq_ignore_ascii_case(old) {
            continue;
        }
        let previous = index
            .checked_sub(1)
            .map(|i| &source[tokens[i].bytes.clone()])
            .unwrap_or("");
        if definition.is_some_and(|keyword| previous.eq_ignore_ascii_case(keyword)) {
            headers += 1;
        } else if !(in_var || in_type) || !(previous == ":" || previous.eq_ignore_ascii_case("OF"))
        {
            return Err("Unsupported or ambiguous use of this name. Only direct declaration types and ARRAY OF types can be updated automatically.".into());
        }
        replacements.push(token.bytes.clone());
    }
    if definition.is_some() && headers != 1 {
        return Err(
            "The source must contain exactly one matching type or function-block declaration."
                .into(),
        );
    }
    let mut result = source.to_owned();
    for range in replacements.into_iter().rev() {
        result.replace_range(range, new);
    }
    Ok(result)
}
/// `source` with the interface `old` named `new` where a function block or interface lists it
/// (IMPLEMENTS, EXTENDS) and where a declaration has its type (0.999.168).
fn interface_uses(source: &str, old: &str, new: &str) -> String {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|t| !matches!(t.kind, st_language::Kind::Comment | st_language::Kind::Whitespace))
        .collect();
    let mut listing = false;
    let mut replacements = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        if text.eq_ignore_ascii_case("IMPLEMENTS") || text.eq_ignore_ascii_case("EXTENDS") {
            listing = true;
            continue;
        }
        if listing && text != "," && token.kind != st_language::Kind::Identifier {
            listing = false;
        }
        if token.kind != st_language::Kind::Identifier || !text.eq_ignore_ascii_case(old) {
            continue;
        }
        let previous = index.checked_sub(1).map(|i| &source[tokens[i].bytes.clone()]).unwrap_or("");
        if listing || previous == ":" || previous.eq_ignore_ascii_case("OF") || previous.eq_ignore_ascii_case("REF_TO") {
            replacements.push(token.bytes.clone());
        }
        // A list ends at the first name not followed by a comma.
        if listing && tokens.get(index + 1).is_none_or(|next| &source[next.bytes.clone()] != ",") {
            listing = false;
        }
    }
    let mut result = source.to_owned();
    for range in replacements.into_iter().rev() {
        result.replace_range(range, new);
    }
    result
}
fn snapshot(object: &objects::Object) -> String {
    serde_json::to_string(&(
        object.owner,
        object.kind,
        object.language,
        &object.name,
        &object.source,
        &object.declarations,
        &object.fbd.document,
        &object.ladder,
    ))
    .unwrap()
}
fn contains_word(text: &str, name: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .any(|word| word.eq_ignore_ascii_case(name))
}
pub(crate) fn renamed_source(object: &objects::Object, name: &str) -> Result<String, String> {
    if object.kind == objects::Kind::Gvl || object.language != objects::Language::St {
        return Ok(object.source.clone());
    }
    let keyword = match object.kind {
        objects::Kind::Program => "PROGRAM",
        objects::Kind::FunctionBlock => "FUNCTION_BLOCK",
        objects::Kind::Function => "FUNCTION",
        objects::Kind::Dut => "TYPE",
        objects::Kind::Interface => "INTERFACE",
        objects::Kind::Class => "CLASS",
        objects::Kind::Method => "METHOD",
        objects::Kind::Property => "PROPERTY",
        objects::Kind::Gvl => unreachable!(),
    };
    let tokens: Vec<_> = st_language::lex(&object.source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    // A method or property may have PUBLIC, ABSTRACT and such between the keyword and the name.
    const MODIFIERS: [&str; 7] = ["PUBLIC", "PRIVATE", "PROTECTED", "INTERNAL", "ABSTRACT", "FINAL", "OVERRIDE"];
    let header = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| object.source[token.bytes.clone()].eq_ignore_ascii_case(keyword))
        .find_map(|(at, _)| {
            let name = tokens[at + 1..]
                .iter()
                .find(|token| !MODIFIERS.iter().any(|m| object.source[token.bytes.clone()].eq_ignore_ascii_case(m)))?;
            object.source[name.bytes.clone()].eq_ignore_ascii_case(&object.name).then(|| [tokens[at].clone(), name.clone()])
        })
        .ok_or("The ST declaration does not match the object name. Correct it before renaming.")?;
    if !name.eq_ignore_ascii_case(&object.name)
        && tokens.iter().any(|token| {
            token.kind == st_language::Kind::Identifier
                && token.bytes != header[1].bytes
                && object.source[token.bytes.clone()].eq_ignore_ascii_case(&object.name)
        })
    {
        return Err("The name is also used inside this source. Resolve those references before renaming; semantic object refactoring is not yet supported.".into());
    }
    let mut source = object.source.clone();
    source.replace_range(header[1].bytes.clone(), name);
    Ok(source)
}
/// A renamed program keeps its calls in every task; a removed one loses them.
fn update_calls(task: &mut task::Settings, old: &str, new: Option<&str>) {
    for index in 0..task.task_count() {
        let entries = task.calls_of(index);
        if !entries
            .iter()
            .any(|call| call.program.eq_ignore_ascii_case(old))
        {
            continue;
        }
        let calls = entries
            .into_iter()
            .filter_map(|mut call| {
                if call.program.eq_ignore_ascii_case(old) {
                    call.program = new?.into();
                }
                Some(call)
            })
            .collect();
        task.set_calls_of(index, calls);
    }
}
pub(super) fn row_shortcut(
    ui: &mut egui::Ui,
    row: &egui::Response,
    managed: bool,
    dialog_open: bool,
) -> Option<bool> {
    if !row.has_focus() || dialog_open {
        return None;
    }
    ui.input_mut(|input| {
        if !managed && input.consume_key(egui::Modifiers::NONE, egui::Key::F2) {
            Some(false)
        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Delete) {
            Some(true)
        } else {
            None
        }
    })
}
impl Studio {
    pub(super) fn begin_object_action(&mut self, index: usize, delete: bool) {
        let deletion = delete.then(|| self.delete_review(index)).flatten();
        if let Some(object) = self.objects.get(index) {
            self.object_dialog = Some(Dialog {
                index,
                snapshot: snapshot(object),
                name: object.name.clone(),
                delete,
                error: String::new(),
                focus: true,
                preview: None,
                program: None,
                gvl: None,
                function: None,
                deletion,
            });
        }
    }
    fn delete_context(&self, owner: Option<u64>) -> String {
        let mappings = owner
            .and_then(|id| self.instances.iter().find(|device| device.id == id))
            .map(|device| &device.remote_io);
        serde_json::to_string(&(self.type_rename_context(owner), mappings)).unwrap()
    }
    fn delete_review(&self, index: usize) -> Option<DeleteReview> {
        let target = self.objects.get(index)?;
        let mut names = vec![target.name.clone()];
        if target.kind == objects::Kind::Gvl {
            names.extend(global_names(&target.source));
        }
        let mut references = Vec::new();
        source_references(
            self.main_source(target.owner),
            &names,
            "Main",
            Jump::Source {
                object: None,
                declarations: false,
                range: 0..0,
            },
            &mut references,
        );
        for (other_index, object) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == target.owner)
        {
            if other_index == index {
                continue;
            }
            if object.language == objects::Language::St {
                source_references(
                    &object.source,
                    &names,
                    &object.name,
                    Jump::Source {
                        object: Some(other_index),
                        declarations: false,
                        range: 0..0,
                    },
                    &mut references,
                );
            } else {
                source_references(
                    &object.declarations,
                    &names,
                    &format!("{} declarations", object.name),
                    Jump::Source {
                        object: Some(other_index),
                        declarations: true,
                        range: 0..0,
                    },
                    &mut references,
                );
                if object.language == objects::Language::Fbd {
                    for network in &object.fbd.document.networks {
                        for block in &network.graph.blocks {
                            let label = format!(
                                "{} · network {} · {}",
                                object.name, network.id, block.name
                            );
                            if block.user_fb.as_ref().is_some_and(|d| {
                                names.iter().any(|n| {
                                    d.object_name.eq_ignore_ascii_case(n)
                                        || d.type_name.eq_ignore_ascii_case(n)
                                })
                            }) && references.len() < 201
                            {
                                references.push(Reference {
                                    label: format!("{label} · placed project block"),
                                    jump: Jump::Fbd {
                                        object: other_index,
                                        network: network.id,
                                        block: block.id,
                                        execute: None,
                                    },
                                });
                            }
                            source_references(
                                &block.execute_code,
                                &names,
                                &format!("{label} Execute"),
                                Jump::Fbd {
                                    object: other_index,
                                    network: network.id,
                                    block: block.id,
                                    execute: Some(0..0),
                                },
                                &mut references,
                            );
                            source_references(
                                &block.binding,
                                &names,
                                &format!("{label} binding"),
                                Jump::Fbd {
                                    object: other_index,
                                    network: network.id,
                                    block: block.id,
                                    execute: None,
                                },
                                &mut references,
                            );
                        }
                    }
                } else if object.language == objects::Language::Ld
                    && names.iter().any(|name| {
                        contains_word(&serde_json::to_string(&object.ladder).unwrap(), name)
                    })
                    && references.len() < 201
                {
                    references.push(Reference {
                        label: format!("{} · possible Ladder reference", object.name),
                        jump: Jump::Object(other_index),
                    });
                }
            }
        }
        let runtime = match target.owner {
            None => Some(&self.runtime),
            Some(id) => self
                .instances
                .iter()
                .find(|d| d.id == id)
                .map(|d| &d.runtime),
        };
        let mut mapping_names = names;
        if let Some(runtime) = runtime {
            for (call_index, call) in runtime
                .task
                .entries()
                .iter()
                .enumerate()
                .filter(|(_, c)| c.program.eq_ignore_ascii_case(&target.name))
            {
                mapping_names.push(call.instance.clone());
                if references.len() < 201 {
                    references.push(Reference {
                        label: format!(
                            "Task {} · {} : {} · call will be removed",
                            runtime.task.name, call.instance, call.program
                        ),
                        jump: Jump::Task(call_index),
                    });
                }
            }
        }
        if let Some(device) = target
            .owner
            .and_then(|id| self.instances.iter().find(|d| d.id == id))
        {
            for coupler in &device.remote_io {
                for module in &coupler.modules {
                    for channel in &module.channels {
                        if let Some(binding) = &channel.target {
                            if mapping_names.iter().any(|name| {
                                [
                                    &binding.source,
                                    &binding.scope,
                                    &binding.instance,
                                    &binding.path,
                                ]
                                .iter()
                                .any(|text| contains_word(text, name))
                            }) && references.len() < 201
                            {
                                references.push(Reference {
                                    label: format!(
                                        "I/O {} · slot {} · {} → {} · mapping will be kept",
                                        coupler.name, module.slot, channel.name, binding.path
                                    ),
                                    jump: Jump::Mapping {
                                        coupler: coupler.id,
                                        slot: module.slot,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        let truncated = references.len() > 200;
        references.truncate(200);
        Some(DeleteReview {
            owner: target.owner,
            context: self.delete_context(target.owner),
            references,
            truncated,
        })
    }
    pub(super) fn invalidate_object_locations(&mut self) {
        self.project_fbs = user_fb::Catalog::default();
        self.semantic_entry = None;
        self.semantic = semantic::Client::default();
        self.task_semantic = semantic::Client::default();
        self.device_semantic = semantic::Client::default();
        self.task_semantic_owner = None;
        self.device_semantic_owner = None;
        self.semantic_info = None;
        self.rename = None;
        self.symbol_search = symbol_search::Search::default();
        self.project_search = project_search::Search::default();
        self.task_navigation = task_view::Navigation::default();
        self.task_auto_check = semantic::AutoCheck::default();
        self.generated_diagnostic = None;
        self.runtime.invalidate_build_locations();
        for device in &mut self.instances {
            device.runtime.invalidate_build_locations();
        }
    }
    fn type_rename_context(&self, owner: Option<u64>) -> String {
        let objects: Vec<_> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == owner)
            .map(|(index, object)| (index, snapshot(object)))
            .collect();
        let task = match owner {
            None => Some(&self.runtime.task),
            Some(id) => self
                .instances
                .iter()
                .find(|d| d.id == id)
                .map(|d| &d.runtime.task),
        };
        serde_json::to_string(&(self.main_source(owner), objects, task)).unwrap()
    }
    fn prepare_function_rename(&self, index: usize, name: &str) -> Result<FunctionPlan, String> {
        let target = self
            .objects
            .get(index)
            .ok_or("The function no longer exists.")?;
        if target.kind != objects::Kind::Function
            || target.language != objects::Language::St
            || target.library.is_some()
        {
            return Err("Only editable ST functions can be renamed.".into());
        }
        let names: Vec<_> = self
            .object_names(target.owner)
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&target.name))
            .collect();
        add_device::valid_name(name, &names).map_err(String::from)?;
        if name.len() > 64
            || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err("Use a non-keyword identifier of 1–64 characters.".into());
        }
        if !name.eq_ignore_ascii_case(&target.name)
            && (st_rename::identifier_exists(self.main_source(target.owner), name)
                || self
                    .objects
                    .iter()
                    .filter(|o| o.owner == target.owner)
                    .any(|o| {
                        st_rename::identifier_exists(&o.source, name)
                            || st_rename::identifier_exists(&o.declarations, name)
                            || contains_word(&serde_json::to_string(&o.fbd.document).unwrap(), name)
                            || contains_word(&serde_json::to_string(&o.ladder).unwrap(), name)
                    }))
        {
            return Err(
                "The new identifier already occurs in this device's sources or diagrams.".into(),
            );
        }
        let review = self
            .delete_review(index)
            .ok_or("The function no longer exists.")?;
        if review
            .references
            .iter()
            .any(|r| matches!(r.jump, Jump::Task(_) | Jump::Mapping { .. }))
            || review.truncated
        {
            return Err(
                "Task/I/O identities or too many references prevent automatic function rename."
                    .into(),
            );
        }
        let mut edits = Vec::new();
        let mut diagrams = Vec::new();
        let mut prepare = |object,
                           declarations,
                           label: String,
                           source: &str,
                           definition,
                           locked|
         -> Result<(), String> {
            let after = function_uses(source, &target.name, name, definition)
                .map_err(|error| format!("{label}: {error}"))?;
            if after != source {
                if locked {
                    return Err(format!(
                        "{label}: library-managed source cannot be changed."
                    ));
                }
                edits.push(TypeEdit {
                    object,
                    declarations,
                    label,
                    before: source.into(),
                    after,
                });
            }
            Ok(())
        };
        prepare(
            None,
            false,
            "Main".into(),
            self.main_source(target.owner),
            false,
            false,
        )?;
        for (other_index, object) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == target.owner)
        {
            if object.language == objects::Language::St {
                prepare(
                    Some(other_index),
                    false,
                    object.name.clone(),
                    &object.source,
                    other_index == index,
                    object.library.is_some(),
                )?;
            } else {
                prepare(
                    Some(other_index),
                    true,
                    format!("{} declarations", object.name),
                    &object.declarations,
                    false,
                    object.library.is_some(),
                )?;
            }
            if object.language == objects::Language::Fbd {
                let mut document = object.fbd.document.clone();
                let mut changes = Vec::new();
                for network in &mut document.networks {
                    for block in &mut network.graph.blocks {
                        if st_rename::identifier_exists(&block.binding, &target.name)
                            || st_rename::identifier_exists(&block.numeric_value, &target.name)
                            || block.user_fb.as_ref().is_some_and(|d| {
                                d.object_name.eq_ignore_ascii_case(&target.name)
                                    || d.type_name.eq_ignore_ascii_case(&target.name)
                            })
                        {
                            return Err(format!("{} / {}: unsupported function identity in a diagram binding or cached interface.", object.name, block.name));
                        }
                        let after = function_uses(&block.execute_code, &target.name, name, false)?;
                        if after != block.execute_code {
                            if block.kind != fbd::BlockKind::Execute || object.library.is_some() {
                                return Err("Only editable FBD Execute code can be changed.".into());
                            }
                            block.execute_code = after;
                            changes.push(format!(
                                "Network {} / block {} / {}: {} → {} in Execute code",
                                network.id, block.id, block.name, target.name, name
                            ));
                        }
                    }
                }
                if !changes.is_empty() {
                    document.validate()?;
                    diagrams.push(DiagramEdit {
                        object: other_index,
                        document,
                        changes,
                    });
                }
            } else if object.language == objects::Language::Ld
                && contains_word(
                    &serde_json::to_string(&object.ladder).unwrap(),
                    &target.name,
                )
            {
                return Err(format!(
                    "{}: Ladder body references require semantic refactoring.",
                    object.name
                ));
            }
        }
        let changed_lines: usize = edits
            .iter()
            .map(|e| {
                e.before
                    .lines()
                    .zip(e.after.lines())
                    .filter(|(a, b)| a != b)
                    .count()
            })
            .sum();
        if edits.len() + diagrams.len() > 256
            || changed_lines + diagrams.iter().map(|d| d.changes.len()).sum::<usize>() > 1000
            || edits.iter().map(|e| e.after.len()).sum::<usize>() > 4_000_000
        {
            return Err("The function rename exceeds the review limit.".into());
        }
        Ok(FunctionPlan {
            name: name.into(),
            context: review.context,
            edits,
            diagrams,
        })
    }
    fn prepare_gvl_rename(&self, index: usize, name: &str) -> Result<GvlPlan, String> {
        let target = self.objects.get(index).ok_or("The GVL no longer exists.")?;
        if target.kind != objects::Kind::Gvl
            || target.language != objects::Language::St
            || target.library.is_some()
        {
            return Err("Only editable ST global variable lists can be renamed.".into());
        }
        let names: Vec<_> = self
            .object_names(target.owner)
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&target.name))
            .collect();
        add_device::valid_name(name, &names).map_err(String::from)?;
        if name.len() > 64
            || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err("Use a non-keyword identifier of 1–64 characters.".into());
        }
        let old = &target.name;
        let external = st_rename::identifier_exists(self.main_source(target.owner), old)
            || self
                .objects
                .iter()
                .enumerate()
                .any(|(other_index, object)| {
                    other_index != index
                        && object.owner == target.owner
                        && (st_rename::identifier_exists(&object.source, old)
                            || st_rename::identifier_exists(&object.declarations, old)
                            || contains_word(
                                &serde_json::to_string(&object.fbd.document).unwrap(),
                                old,
                            )
                            || contains_word(&serde_json::to_string(&object.ladder).unwrap(), old))
                });
        if external {
            return Err("The GVL name occurs in another source or diagram. Qualified or ambiguous references require semantic refactoring.".into());
        }
        let globals = global_names(&target.source);
        let mut mappings = Vec::new();
        let runtime = match target.owner {
            None => Some(&self.runtime),
            Some(id) => self
                .instances
                .iter()
                .find(|d| d.id == id)
                .map(|d| &d.runtime),
        };
        if runtime.is_some_and(|r| {
            r.task
                .entries()
                .iter()
                .any(|call| call.program.eq_ignore_ascii_case(old))
        }) {
            return Err("A task incorrectly references this GVL as a program. Correct the task before renaming.".into());
        }
        if let Some(id) = target.owner {
            let device = self
                .instances
                .iter()
                .find(|device| device.id == id)
                .ok_or("The owning device no longer exists.")?;
            let mut coupler_ids = std::collections::BTreeSet::new();
            for coupler in &device.remote_io {
                if !coupler_ids.insert(coupler.id) {
                    return Err("Duplicate remote-I/O coupler identity. Correct the topology before renaming.".into());
                }
                coupler.validate()?;
                for module in &coupler.modules {
                    for channel in &module.channels {
                        let Some(binding) = &channel.target else {
                            continue;
                        };
                        if !binding.source.eq_ignore_ascii_case(old) {
                            continue;
                        }
                        if !binding.scope.eq_ignore_ascii_case("GLOBAL")
                            || !binding.instance.is_empty()
                            || !globals
                                .iter()
                                .any(|global| global.eq_ignore_ascii_case(&binding.path))
                        {
                            return Err(format!("{} / slot {} / {}: mapping is not an explicit exported global from this GVL.", coupler.name, module.slot, channel.name));
                        }
                        let mut after = binding.clone();
                        after.source = name.into();
                        mappings.push(GlobalMappingEdit {
                            coupler: coupler.id,
                            slot: module.slot,
                            channel: channel.id,
                            after,
                            label: format!(
                                "{} / slot {} / {}: source {} → {}; path {} unchanged",
                                coupler.name, module.slot, channel.name, old, name, binding.path
                            ),
                        });
                    }
                }
            }
        }
        if mappings.len() > 1000 {
            return Err("Too many mappings for one rename preview.".into());
        }
        Ok(GvlPlan {
            name: name.into(),
            context: self.delete_context(target.owner),
            mappings,
        })
    }
    fn prepare_program_rename(&self, index: usize, name: &str) -> Result<ProgramPlan, String> {
        let target = self
            .objects
            .get(index)
            .ok_or("The program no longer exists.")?;
        if target.kind != objects::Kind::Program
            || target.library.is_some()
            || !matches!(
                target.language,
                objects::Language::St | objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
            )
        {
            return Err("Only editable project programs can be renamed.".into());
        }
        let names: Vec<_> = self
            .object_names(target.owner)
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&target.name))
            .collect();
        add_device::valid_name(name, &names).map_err(String::from)?;
        if name.len() > 64
            || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err("Use a non-keyword identifier of 1–64 characters.".into());
        }
        let review = self
            .delete_review(index)
            .ok_or("The program no longer exists.")?;
        if let Some(reference) = review
            .references
            .iter()
            .find(|reference| !matches!(reference.jump, Jump::Task(_)))
        {
            return Err(format!("{}: this reference requires semantic or I/O refactoring. Only task program references can be updated automatically.", reference.label));
        }
        if review.truncated {
            return Err("Too many references to review this rename safely.".into());
        }
        if !name.eq_ignore_ascii_case(&target.name)
            && (st_rename::identifier_exists(self.main_source(target.owner), name)
                || self
                    .objects
                    .iter()
                    .filter(|o| o.owner == target.owner)
                    .any(|o| {
                        st_rename::identifier_exists(&o.source, name)
                            || st_rename::identifier_exists(&o.declarations, name)
                    }))
        {
            return Err("The new identifier already occurs in this device's sources. Choose an unambiguous name.".into());
        }
        let runtime = match target.owner {
            None => Some(&self.runtime),
            Some(id) => self
                .instances
                .iter()
                .find(|d| d.id == id)
                .map(|d| &d.runtime),
        };
        let task_changes = runtime
            .into_iter()
            .flat_map(|r| {
                r.task
                    .entries()
                    .into_iter()
                    .filter(|c| c.program.eq_ignore_ascii_case(&target.name))
                    .map(|c| {
                        format!(
                            "Task {} · {}: {} → {} (instance unchanged)",
                            r.task.name, c.instance, c.program, name
                        )
                    })
            })
            .collect();
        Ok(ProgramPlan {
            name: name.into(),
            context: review.context,
            before: target.source.clone(),
            source: renamed_source(target, name)?,
            task_changes,
        })
    }
    fn prepare_type_rename(&self, index: usize, name: &str) -> Result<TypePlan, String> {
        let target = self
            .objects
            .get(index)
            .ok_or("The object no longer exists.")?;
        let definition_keyword = match target.kind {
            objects::Kind::Dut => "TYPE",
            objects::Kind::FunctionBlock => "FUNCTION_BLOCK",
            _ => return Err("Only DUT and function-block type references are supported.".into()),
        };
        let names: Vec<_> = self
            .object_names(target.owner)
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&target.name))
            .collect();
        add_device::valid_name(name, &names).map_err(String::from)?;
        if target.library.is_some() || target.language != objects::Language::St {
            return Err("Only editable ST DUT and function-block objects can be renamed.".into());
        }
        if name.len() > 64
            || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err("Use a non-keyword identifier of 1–64 characters.".into());
        }
        if !name.eq_ignore_ascii_case(&target.name)
            && (st_rename::identifier_exists(self.main_source(target.owner), name)
                || self
                    .objects
                    .iter()
                    .filter(|o| o.owner == target.owner)
                    .any(|o| {
                        st_rename::identifier_exists(&o.source, name)
                            || st_rename::identifier_exists(&o.declarations, name)
                            || contains_word(&serde_json::to_string(&o.fbd.document).unwrap(), name)
                            || contains_word(&serde_json::to_string(&o.ladder).unwrap(), name)
                    }))
        {
            return Err("The new identifier already occurs in this device's sources or diagrams. Choose an unambiguous name.".into());
        }
        let mut edits = Vec::new();
        let mut diagrams = Vec::new();
        let mut prepare = |object,
                           declarations,
                           label: String,
                           source: &str,
                           definition,
                           locked|
         -> Result<(), String> {
            let after = type_uses(source, &target.name, name, definition)
                .map_err(|error| format!("{label}: {error}"))?;
            if after != source {
                if locked {
                    return Err(format!(
                        "{label}: library-managed source cannot be changed."
                    ));
                }
                edits.push(TypeEdit {
                    object,
                    declarations,
                    label,
                    before: source.into(),
                    after,
                });
            }
            Ok(())
        };
        prepare(
            None,
            false,
            "Main".into(),
            self.main_source(target.owner),
            None,
            false,
        )?;
        for (other_index, object) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == target.owner)
        {
            if object.language == objects::Language::Fbd {
                let (document, changes) = renamed_fbd(
                    &object.fbd.document,
                    &target.name,
                    name,
                    target.kind == objects::Kind::FunctionBlock,
                )
                .map_err(|error| format!("{}: {error}", object.name))?;
                if !changes.is_empty() {
                    if object.library.is_some() {
                        return Err(format!(
                            "{}: library-managed diagrams cannot be changed.",
                            object.name
                        ));
                    }
                    diagrams.push(DiagramEdit {
                        object: other_index,
                        document,
                        changes,
                    });
                }
            } else if object.language == objects::Language::Ld
                && contains_word(
                    &serde_json::to_string(&object.ladder).unwrap(),
                    &target.name,
                )
            {
                return Err(format!("{}: Ladder uses require semantic refactoring and cannot be changed automatically.", object.name));
            }
            if object.language == objects::Language::St {
                prepare(
                    Some(other_index),
                    false,
                    object.name.clone(),
                    &object.source,
                    (other_index == index).then_some(definition_keyword),
                    object.library.is_some(),
                )?;
            } else {
                prepare(
                    Some(other_index),
                    true,
                    format!("{} declarations", object.name),
                    &object.declarations,
                    None,
                    object.library.is_some(),
                )?;
            }
        }
        if edits.len() + diagrams.len() > 256
            || edits.iter().map(|e| e.after.len()).sum::<usize>() > 4_000_000
        {
            return Err(
                "The rename exceeds the preview limit. Split the change into smaller steps.".into(),
            );
        }
        let changed_lines: usize = edits
            .iter()
            .map(|edit| {
                edit.before
                    .lines()
                    .zip(edit.after.lines())
                    .filter(|(a, b)| a != b)
                    .count()
            })
            .sum();
        if changed_lines + diagrams.iter().map(|d| d.changes.len()).sum::<usize>() > 1000 {
            return Err("The rename exceeds the 1000-line review limit.".into());
        }
        Ok(TypePlan {
            name: name.into(),
            context: self.type_rename_context(target.owner),
            edits,
            diagrams,
        })
    }
    fn apply_type_edits(&mut self, owner: Option<u64>, edits: &[TypeEdit]) {
        for edit in edits {
            if let Some(index) = edit.object {
                let object = &mut self.objects[index];
                if edit.declarations {
                    object.declarations = edit.after.clone();
                } else {
                    object.source = edit.after.clone();
                }
                object.editor = editor::StEditor::default();
            } else if owner == self.main_owner {
                self.source = edit.after.clone();
                self.editor = editor::StEditor::default();
                self.main_epoch = self.main_epoch.wrapping_add(1);
            } else if let Some(id) = owner {
                if let Some(device) = self.instances.iter_mut().find(|d| d.id == id) {
                    device.main = edit.after.clone();
                    device.main_editor = editor::StEditor::default();
                }
            } else {
                self.local_main = edit.after.clone();
                self.local_main_editor = editor::StEditor::default();
            }
        }
    }
    fn object_action(&mut self, dialog: &Dialog) -> Result<(), String> {
        let object = self
            .objects
            .get(dialog.index)
            .ok_or("The object no longer exists.")?;
        if snapshot(object) != dialog.snapshot {
            return Err("The object changed. Close this dialog and try again.".into());
        }
        if dialog.delete
            && dialog.deletion.as_ref().is_none_or(|review| {
                review.owner != object.owner || review.context != self.delete_context(object.owner)
            })
        {
            return Err(
                "Project references changed. Refresh references and review again before deleting."
                    .into(),
            );
        }
        let owner = object.owner;
        let old = object.name.clone();
        let name = dialog.name.trim();
        if !dialog.delete {
            if object.library.is_some() {
                return Err(crate::i18n::tr("Library-managed names cannot be changed.").into());
            }
            let names: Vec<_> = match (object.kind.is_member(), object.parent.clone()) {
                (true, Some(parent)) => self.member_names(owner, &parent),
                _ => self.object_names(owner),
            }
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&old))
            .collect();
            add_device::valid_name(name, &names).map_err(String::from)?;
            if name.len() > 64
                || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
            {
                return Err("Use a non-keyword identifier of 1–64 characters.".into());
            }
            if name == old {
                return Ok(());
            }
            // A method or property: its own declaration; calls of it are not followed.
            if object.kind.is_member() {
                let source = renamed_source(object, name)?;
                self.objects[dialog.index].source = source;
                self.objects[dialog.index].name = name.into();
                self.objects[dialog.index].editor = editor::StEditor::default();
                self.invalidate_object_locations();
                return Ok(());
            }
            // An interface or a class (0.999.181): its declaration, the IMPLEMENTS and EXTENDS
            // lists and declarations of its type, and its members.
            if matches!(object.kind, objects::Kind::Interface | objects::Kind::Class) {
                let source = renamed_source(object, name)?;
                let mut edits = Vec::new();
                for (index, other) in self.objects.iter().enumerate() {
                    if index == dialog.index || other.owner != owner || other.language != objects::Language::St {
                        continue;
                    }
                    let updated = interface_uses(&other.source, &old, name);
                    if updated != other.source {
                        if other.library.is_some() {
                            return Err(crate::i18n::format(if object.kind == objects::Kind::Class { "The library block {} uses the class; it cannot be changed here." } else { "The library block {} uses the interface; it cannot be changed here." }, &[&other.name]));
                        }
                        edits.push((index, updated));
                    }
                }
                for (index, updated) in edits {
                    self.objects[index].source = updated;
                    self.objects[index].editor = editor::StEditor::default();
                }
                self.objects[dialog.index].source = source;
                self.objects[dialog.index].name = name.into();
                self.objects[dialog.index].editor = editor::StEditor::default();
                self.follow_parent(owner, &old, name);
                self.invalidate_object_locations();
                return Ok(());
            }
            if object.kind == objects::Kind::Function {
                let plan = self.prepare_function_rename(dialog.index, name)?;
                let reviewed = dialog
                    .function
                    .as_ref()
                    .ok_or("Preview the function changes before applying.")?;
                if reviewed.name != name || reviewed.context != plan.context {
                    return Err(
                        "Project changed. Preview the function rename again before applying."
                            .into(),
                    );
                }
                self.apply_type_edits(owner, &plan.edits);
                for (index, object) in self
                    .objects
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, o)| o.owner == owner && o.language == objects::Language::Fbd)
                {
                    let document = plan
                        .diagrams
                        .iter()
                        .find(|edit| edit.object == index)
                        .map(|edit| edit.document.clone())
                        .unwrap_or_else(|| object.fbd.document.clone());
                    object.fbd.apply_project_rename(document);
                }
                self.objects[dialog.index].name = name.into();
                self.invalidate_object_locations();
                return Ok(());
            }
            if object.kind == objects::Kind::Gvl {
                let plan = self.prepare_gvl_rename(dialog.index, name)?;
                let reviewed = dialog
                    .gvl
                    .as_ref()
                    .ok_or("Preview the GVL and mapping changes before applying.")?;
                if reviewed.name != name || reviewed.context != plan.context {
                    return Err("Project sources, tasks or mappings changed. Preview again before applying.".into());
                }
                if let Some(owner) = owner {
                    let device = self
                        .instances
                        .iter_mut()
                        .find(|d| d.id == owner)
                        .expect("validated owning device");
                    for edit in plan.mappings {
                        let channel = device
                            .remote_io
                            .iter_mut()
                            .find(|c| c.id == edit.coupler)
                            .expect("validated coupler")
                            .modules
                            .iter_mut()
                            .find(|m| m.slot == edit.slot)
                            .expect("validated slot")
                            .channels
                            .iter_mut()
                            .find(|c| c.id == edit.channel)
                            .expect("validated channel");
                        channel.target = Some(edit.after);
                    }
                }
                self.objects[dialog.index].name = name.into();
                self.objects[dialog.index].editor = editor::StEditor::default();
                for object in self
                    .objects
                    .iter_mut()
                    .filter(|o| o.owner == owner && o.language == objects::Language::Fbd)
                {
                    object.fbd.refresh_project_blocks = true;
                }
                self.invalidate_object_locations();
                return Ok(());
            }
            if object.kind == objects::Kind::Program {
                let plan = self.prepare_program_rename(dialog.index, name)?;
                let reviewed = dialog
                    .program
                    .as_ref()
                    .ok_or("Preview the program and task changes before applying.")?;
                if reviewed.name != name || reviewed.context != plan.context {
                    return Err("Project sources, tasks or mappings changed. Preview again before applying.".into());
                }
                self.objects[dialog.index].source = plan.source;
                self.objects[dialog.index].name = name.into();
                self.objects[dialog.index].editor = editor::StEditor::default();
                for object in self.objects.iter_mut().filter(|object| {
                    object.owner == owner && object.language == objects::Language::Fbd
                }) {
                    object.fbd.refresh_project_blocks = true;
                }
                let runtime = match owner {
                    None => Some(&mut self.runtime),
                    Some(id) => self
                        .instances
                        .iter_mut()
                        .find(|d| d.id == id)
                        .map(|d| &mut d.runtime),
                };
                if let Some(runtime) = runtime {
                    update_calls(&mut runtime.task, &old, Some(name));
                }
                self.invalidate_object_locations();
                return Ok(());
            }
            if matches!(
                object.kind,
                objects::Kind::Dut | objects::Kind::FunctionBlock
            ) {
                let plan = self.prepare_type_rename(dialog.index, name)?;
                let refresh_diagrams = object.kind == objects::Kind::FunctionBlock;
                let reviewed = dialog
                    .preview
                    .as_ref()
                    .ok_or("Preview the declaration changes before applying.")?;
                if reviewed.name != name || reviewed.context != plan.context {
                    return Err("Project sources, task calls or name changed. Preview again before applying.".into());
                }
                self.apply_type_edits(owner, &plan.edits);
                if refresh_diagrams {
                    for (index, object) in
                        self.objects.iter_mut().enumerate().filter(|(_, object)| {
                            object.owner == owner && object.language == objects::Language::Fbd
                        })
                    {
                        let document = plan
                            .diagrams
                            .iter()
                            .find(|edit| edit.object == index)
                            .map(|edit| edit.document.clone())
                            .unwrap_or_else(|| object.fbd.document.clone());
                        object.fbd.apply_project_rename(document);
                    }
                }
                self.objects[dialog.index].name = name.into();
                self.follow_parent(owner, &old, name);
                self.invalidate_object_locations();
                return Ok(());
            }
            return Err("This object kind does not support reviewed rename.".into());
        } else {
            // A function block or interface goes with its methods and properties.
            let mut removed = vec![dialog.index];
            if object.kind.has_members() {
                removed.extend(crate::source_bundle::members(object, owner, &self.objects).map(|(index, _)| index));
            }
            removed.sort_unstable();
            for index in removed.iter().rev() {
                self.objects.remove(*index);
            }
            let remap = |tab| match tab {
                Tab::Object(index) if removed.contains(&index) => None,
                Tab::Object(index) => Some(Tab::Object(index - removed.iter().filter(|r| **r < index).count())),
                tab => Some(tab),
            };
            self.active = remap(self.active).unwrap_or(Tab::Main);
            self.tabs = self.tabs.iter().copied().filter_map(remap).collect();
            if !self.tabs.contains(&self.active) {
                self.tabs.push(self.active);
            }
        }
        let runtime = match owner {
            Some(id) => self
                .instances
                .iter_mut()
                .find(|d| d.id == id)
                .map(|d| &mut d.runtime),
            None => Some(&mut self.runtime),
        };
        if let Some(runtime) = runtime {
            update_calls(&mut runtime.task, &old, None);
        }
        self.invalidate_object_locations();
        Ok(())
    }
    /// Where the project uses the object, for what deletes it without the dialog.
    pub(super) fn object_references(&self, index: usize) -> Vec<String> {
        let review = self.delete_review(index);
        review.map(|r| r.references.into_iter().map(|r| r.label).collect()).unwrap_or_default()
    }
    /// Renames (`Some(name)`) or deletes the object as the dialog does, without it.
    pub(super) fn act_on_object(&mut self, index: usize, rename: Option<&str>) -> Result<(), String> {
        self.begin_object_action(index, rename.is_none());
        let mut dialog = self.object_dialog.take().ok_or("no dialog")?;
        if let Some(name) = rename {
            dialog.name = name.trim().into();
            // What the dialog shows first; the same checks stop what cannot be followed.
            let object = self.objects.get(index).filter(|o| o.library.is_none() && o.name != dialog.name);
            match object.map(|o| o.kind) {
                Some(objects::Kind::Function) => dialog.function = Some(self.prepare_function_rename(index, &dialog.name)?),
                Some(objects::Kind::Gvl) => dialog.gvl = Some(self.prepare_gvl_rename(index, &dialog.name)?),
                Some(objects::Kind::Program) => dialog.program = Some(self.prepare_program_rename(index, &dialog.name)?),
                Some(objects::Kind::FunctionBlock | objects::Kind::Dut) => dialog.preview = Some(self.prepare_type_rename(index, &dialog.name)?),
                _ => {}
            }
        }
        self.object_action(&dialog)
    }
    /// The methods and properties of a renamed function block or interface follow it.
    fn follow_parent(&mut self, owner: Option<u64>, old: &str, new: &str) {
        for member in self.objects.iter_mut().filter(|o| o.owner == owner && o.kind.is_member()) {
            if member.parent.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(old)) {
                member.parent = Some(new.into());
            }
        }
    }
    fn open_delete_reference(&mut self, dialog: &Dialog, index: usize) -> Result<(), String> {
        let review = dialog
            .deletion
            .as_ref()
            .ok_or("Refresh references before opening a source.")?;
        let object = self
            .objects
            .get(dialog.index)
            .ok_or("The object no longer exists.")?;
        if snapshot(object) != dialog.snapshot
            || object.owner != review.owner
            || review.context != self.delete_context(review.owner)
        {
            return Err("Project references changed. Refresh references before navigating.".into());
        }
        let jump = review
            .references
            .get(index)
            .ok_or("The reference is no longer available.")?
            .jump
            .clone();
        self.select_device(review.owner);
        match jump {
            Jump::Source {
                object: None,
                range,
                ..
            } => {
                self.open(Tab::Main);
                self.editor.reveal(range);
            }
            Jump::Source {
                object: Some(index),
                declarations,
                range,
            } => {
                self.open(Tab::Object(index));
                self.objects[index].editor.reveal(range);
                if declarations {
                    self.objects[index].open_declarations();
                }
            }
            Jump::Fbd {
                object,
                network,
                block,
                execute,
            } => {
                self.open(Tab::Object(object));
                let revealed = if let Some(range) = execute {
                    self.objects[object]
                        .fbd
                        .reveal_execute(network, block, range)
                } else {
                    self.objects[object].fbd.reveal_block(network, block)
                };
                if !revealed {
                    return Err("The diagram reference is no longer available.".into());
                }
            }
            Jump::Object(index) => self.open(Tab::Object(index)),
            Jump::Task(index) => {
                self.open(Tab::Tasks);
                self.current_runtime_mut().reveal_task_call(index);
            }
            Jump::Mapping { coupler, slot } => {
                let owner = review
                    .owner
                    .ok_or("The I/O device is no longer available.")?;
                self.io_mapping_search.clear();
                self.io_module_selection.insert((owner, coupler), slot);
                self.wago_scanners.entry((owner, coupler)).or_default().view = 0;
                self.open(Tab::Io);
            }
        }
        Ok(())
    }
    pub(super) fn object_action_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.object_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut reference_to_open = None;
        let is_type = self.objects.get(dialog.index).is_some_and(|object| {
            matches!(
                object.kind,
                objects::Kind::Dut | objects::Kind::FunctionBlock
            )
        });
        let is_function = self
            .objects
            .get(dialog.index)
            .is_some_and(|object| object.kind == objects::Kind::Function);
        let is_gvl = self
            .objects
            .get(dialog.index)
            .is_some_and(|object| object.kind == objects::Kind::Gvl);
        let is_program = self
            .objects
            .get(dialog.index)
            .is_some_and(|object| object.kind == objects::Kind::Program);
        let is_fb = self
            .objects
            .get(dialog.index)
            .is_some_and(|object| object.kind == objects::Kind::FunctionBlock);
        egui::Window::new(if dialog.delete { crate::i18n::tr("Delete project object") } else { "Rename project object" }).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .id(egui::Id::unique("project-object-action")).default_width(720.0).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                if dialog.delete {
                    ui.label(crate::i18n::format("Delete '{}' from the project?", &[&dialog.name.to_string()]));
                    ui.label(crate::i18n::tr("Its code and diagram will be removed, along with its task calls."));
                    ui.label(crate::i18n::tr("References in other code and I/O mappings are kept and must be reviewed."));
                    ui.label(crate::i18n::tr("This does not change the running PLC. This action cannot be undone."));
                    if ui.button(crate::i18n::tr("Refresh references")).clicked() {
                        let valid = self.objects.get(dialog.index).is_some_and(|object| object.name == dialog.name && dialog.deletion.as_ref().is_some_and(|review| review.owner == object.owner));
                        if valid {
                            dialog.snapshot = snapshot(&self.objects[dialog.index]);
                            dialog.deletion = self.delete_review(dialog.index);
                            dialog.error.clear();
                        } else { dialog.error = "The object identity changed. Close this dialog and try again.".into(); }
                    }
                    if let Some(review) = &dialog.deletion {
                        ui.strong(crate::i18n::format("Possible references ({})", &[&(review.references.len()).to_string()]));
                        ui.weak(crate::i18n::tr("Local inspection can include shadowed names and may miss indirect dependencies."));
                        if review.references.is_empty() { ui.label(crate::i18n::tr("No references found by local inspection.")); }
                        egui::ScrollArea::vertical().id_salt("delete-references").max_height(240.0).show(ui, |ui| {
                            for (index, reference) in review.references.iter().enumerate() {
                                if ui.link(&reference.label).on_hover_text(crate::i18n::tr("Open reference and close this confirmation without deleting.")).clicked() { reference_to_open = Some(index); }
                            }
                        });
                        if review.truncated { ui.weak(crate::i18n::tr("Only the first 200 references are shown.")); }
                    }

                } else {
                    ui.label(crate::i18n::tr("New object name"));
                    let response = ui.add(crate::theme::field(&mut dialog.name));
                    if dialog.focus { response.request_focus(); dialog.focus = false; }
                    if response.changed() { dialog.preview = None; dialog.program = None; dialog.gvl = None; dialog.function = None; dialog.error.clear(); }
                    if is_function {
                        ui.label(crate::i18n::tr("Preview the FUNCTION declaration, plain return assignments and direct calls on this device."));
                        ui.weak(crate::i18n::tr("This is a source-based rename. Compiler checks are still required; semantic project refactoring is not yet available."));
                        if ui.button(crate::i18n::tr("Preview changes")).clicked() {
                            match self.prepare_function_rename(dialog.index, dialog.name.trim()) {
                                Ok(plan) => { dialog.function = Some(plan); dialog.error.clear(); }
                                Err(error) => { dialog.function = None; dialog.error = error; }
                            }
                        }
                        if let Some(plan) = &dialog.function {
                            ui.label(crate::i18n::format("{} source(s), {} diagram(s) will change", &[&(plan.edits.len()).to_string(), &(plan.diagrams.len()).to_string()]));
                            ui.weak(crate::i18n::tr("Diagram undo history, clipboard and pending placements will be reset."));
                            egui::ScrollArea::vertical().id_salt("function-rename-preview").max_height(260.0).show(ui, |ui| {
                                for edit in &plan.edits {
                                    ui.strong(&edit.label);
                                    for (line, (before, after)) in edit.before.lines().zip(edit.after.lines()).enumerate().filter(|(_, (a,b))| a != b) {
                                        ui.monospace(format!("{} − {}", line + 1, before));
                                        ui.monospace(format!("{} + {}", line + 1, after));
                                    }
                                }
                                for edit in &plan.diagrams {
                                    if let Some(object) = self.objects.get(edit.object) { ui.strong(&object.name); }
                                    for change in &edit.changes { ui.label(change); }
                                }
                            });
                        }
                    } else if is_gvl {
                        ui.label(crate::i18n::tr("Preview the GVL name and remote-I/O source labels. Variable names, paths, types and channel addresses stay unchanged."));
                        if ui.button(crate::i18n::tr("Preview changes")).clicked() {
                            match self.prepare_gvl_rename(dialog.index, dialog.name.trim()) {
                                Ok(plan) => { dialog.gvl = Some(plan); dialog.error.clear(); }
                                Err(error) => { dialog.gvl = None; dialog.error = error; }
                            }
                        }
                        if let Some(plan) = &dialog.gvl {
                            if let Some(object) = self.objects.get(dialog.index) { ui.monospace(format!("GVL {} → {}", object.name, plan.name)); }
                            ui.label(crate::i18n::format("{} mapping source label(s) will change", &[&(plan.mappings.len()).to_string()]));
                            egui::ScrollArea::vertical().id_salt("gvl-rename-preview").max_height(260.0).show(ui, |ui| {
                                for edit in &plan.mappings { ui.label(&edit.label); }
                            });
                        }
                    } else if is_program {
                        ui.label(crate::i18n::tr("Preview the program name and task calls. Task order and instance names are preserved."));
                        if ui.button(crate::i18n::tr("Preview changes")).clicked() {
                            match self.prepare_program_rename(dialog.index, dialog.name.trim()) {
                                Ok(plan) => { dialog.program = Some(plan); dialog.error.clear(); }
                                Err(error) => { dialog.program = None; dialog.error = error; }
                            }
                        }
                        if let Some(plan) = &dialog.program {
                            egui::ScrollArea::vertical().id_salt("program-rename-preview").max_height(260.0).show(ui, |ui| {
                                if plan.before != plan.source {
                                    for (line, (before, after)) in plan.before.lines().zip(plan.source.lines()).enumerate().filter(|(_, (a,b))| a != b) {
                                        ui.monospace(format!("{} − {}", line + 1, before));
                                        ui.monospace(format!("{} + {}", line + 1, after));
                                    }
                                } else if let Some(object) = self.objects.get(dialog.index) {
                                    ui.monospace(crate::i18n::format("Generated PROGRAM {} → {}", &[&object.name.to_string(), &plan.name.to_string()]));
                                }
                                ui.separator();
                                ui.label(crate::i18n::format("{} task call(s) will change", &[&(plan.task_changes.len()).to_string()]));
                                for change in &plan.task_changes { ui.label(change); }
                            });
                        }
                    } else if is_type {
                        ui.label(crate::i18n::tr("Preview declaration types and placed FBD project blocks on this device. Instance names, ports and wires are preserved."));
                        if ui.button(crate::i18n::tr("Preview changes")).clicked() {
                            match self.prepare_type_rename(dialog.index, dialog.name.trim()) {
                                Ok(plan) => { dialog.preview = Some(plan); dialog.error.clear(); }
                                Err(error) => { dialog.preview = None; dialog.error = error; }
                            }
                        }
                        if let Some(plan) = &dialog.preview {
                            ui.label(crate::i18n::format("{} source(s), {} diagram(s) will change", &[&(plan.edits.len()).to_string(), &(plan.diagrams.len()).to_string()]));
                            if is_fb { ui.weak(crate::i18n::tr("Project-block caches, diagram undo history and pending placements will be reset.")); }
                            egui::ScrollArea::vertical().id_salt("type-rename-preview").max_height(260.0).show(ui, |ui| {
                                for edit in &plan.edits {
                                    ui.strong(&edit.label);
                                    for (line, (before, after)) in edit.before.lines().zip(edit.after.lines()).enumerate().filter(|(_, (a,b))| a != b) {
                                        ui.monospace(format!("{} − {}", line + 1, before));
                                        ui.monospace(format!("{} + {}", line + 1, after));
                                    }
                                    ui.separator();
                                }
                                for edit in &plan.diagrams {
                                    if let Some(object) = self.objects.get(edit.object) { ui.strong(&object.name); }
                                    for change in &edit.changes { ui.monospace(change); }
                                    ui.separator();
                                }
                            });
                        }
                    } else {
                        ui.label(crate::i18n::tr("Updates the object declaration and task calls. Other source references must be resolved first."));
                    }
                }
                if !dialog.error.is_empty() { ui.colored_label(crate::theme::error(), &dialog.error); }
                crate::page::dialog_buttons(ui, |ui| {
                    let ready = dialog.delete || (if is_function { dialog.function.is_some() } else if is_gvl { dialog.gvl.is_some() } else if is_program { dialog.program.is_some() } else if is_type { dialog.preview.is_some() } else { true });
                    apply = if dialog.delete {
                        crate::page::danger(ui, ready, crate::i18n::tr("Delete object"))
                    } else {
                        crate::page::primary(ui, ready, crate::i18n::tr("Rename"))
                    }
                    .clicked();
                    cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            });
        if let Some(index) = reference_to_open {
            match self.open_delete_reference(&dialog, index) {
                Ok(()) => return,
                Err(error) => dialog.error = error,
            }
        }
        if apply {
            match self.object_action(&dialog) {
                Ok(()) => return,
                Err(error) => dialog.error = error,
            }
        }
        cancel |=
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if open && !cancel {
            self.object_dialog = Some(dialog);
        }
    }
}


impl Studio {
    pub(super) fn library_removal_snapshot(&self) -> Result<String, String> {
        serde_json::to_string(&(self.active_device, self.project_text()?)).map_err(|error| error.to_string())
    }
    pub(super) fn library_removal_review(&self, id: &str) -> Result<(Vec<usize>, Vec<String>), String> {
        let indices: Vec<_> = self.objects.iter().enumerate().filter(|(_, object)| object.owner == self.active_device
            && object.library.as_ref().is_some_and(|lock| lock.id == id)).map(|(index, _)| index).collect();
        if indices.is_empty() { return Err("This library is no longer referenced by the active target.".into()); }
        let mut labels = std::collections::BTreeSet::new();
        for index in &indices {
            let review = self.delete_review(*index).ok_or("Library object is unavailable")?;
            if review.truncated { labels.insert("Too many references to review safely. Resolve usages before removing this library.".into()); }
            for reference in review.references {
                let inside = match reference.jump {
                    Jump::Source { object: Some(object), .. } | Jump::Fbd { object, .. } | Jump::Object(object) => indices.contains(&object),
                    _ => false,
                };
                if !inside { labels.insert(reference.label); }
            }
        }
        Ok((indices, labels.into_iter().collect()))
    }
    pub(super) fn remove_project_library(&mut self, id: &str, snapshot: &str) -> Result<usize, String> {
        if self.library_removal_snapshot()? != snapshot { return Err("The target or project changed. Review library removal again.".into()); }
        let (indices, references) = self.library_removal_review(id)?;
        if !references.is_empty() { return Err("This library is in use. Resolve the listed references before removal.".into()); }
        let remap = |tab| match tab {
            Tab::Object(index) if indices.contains(&index) => None,
            Tab::Object(index) => Some(Tab::Object(index - indices.iter().filter(|removed| **removed < index).count())),
            tab => Some(tab),
        };
        self.active = remap(self.active).unwrap_or(Tab::Main);
        self.tabs = self.tabs.iter().copied().filter_map(remap).collect();
        if !self.tabs.contains(&self.active) { self.tabs.push(self.active); }
        for index in indices.iter().rev() { self.objects.remove(*index); }
        self.invalidate_object_locations();
        Ok(indices.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_shortcuts_require_row_focus_and_respect_dialog_and_library_lock() {
        let ctx = egui::Context::default();
        for (key, focused, managed, dialog, expected) in [
            (egui::Key::F2, true, false, false, Some(false)),
            (egui::Key::Delete, true, false, false, Some(true)),
            (egui::Key::F2, false, false, false, None),
            (egui::Key::Delete, false, false, false, None),
            (egui::Key::F2, true, true, false, None),
            (egui::Key::Delete, true, false, true, None),
        ] {
            let mut actual = None;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let row = ui.selectable_label(true, "Test POU");
                        if focused {
                            row.request_focus();
                        } else {
                            row.surrender_focus();
                        }
                        actual = row_shortcut(ui, &row, managed, dialog);
                    });
                },
            );
            assert_eq!(actual, expected);
        }
    }
    #[test]
    fn rename_handles_diagrams_and_rejects_internal_references() {
        let mut s = studio();
        for language in [objects::Language::Fbd, objects::Language::Ld] {
            s.objects[0].language = language;
            s.begin_object_action(0, false);
            let mut d = s.object_dialog.take().unwrap();
            d.name = if language == objects::Language::Fbd {
                "Diagram"
            } else {
                "Ladder"
            }
            .into();
            d.program = Some(s.prepare_program_rename(0, &d.name).unwrap());
            s.object_action(&d).unwrap();
            assert_eq!(s.objects[0].name, d.name);
        }
        s.objects[1]
            .source
            .push_str("\nVAR nested: MyType; END_VAR");
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "OtherType".into();
        assert!(s.object_action(&d).is_err());
    }
    #[test]
    fn type_positions_preserve_comments_strings_and_unicode_offsets() {
        let source = "(* ø MyType *)\nTYPE Alias : ARRAY[0..2] OF MyType; END_TYPE\nVAR b : MyType; text : STRING := 'MyType'; END_VAR";
        let after = type_uses(source, "MyType", "Renamed", None).unwrap();
        assert_eq!(after, "(* ø MyType *)\nTYPE Alias : ARRAY[0..2] OF Renamed; END_TYPE\nVAR b : Renamed; text : STRING := 'MyType'; END_VAR");
        for source in [
            "VAR MyType : INT; END_VAR",
            "b := MyType;",
            "b.MyType := TRUE;",
            "VAR b : INT := MyType; END_VAR",
            "MyType(Value := 1);",
        ] {
            assert!(
                type_uses(source, "MyType", "Renamed", None).is_err(),
                "{source}"
            );
        }
    }
    #[test]
    fn reviewed_dut_rename_updates_main_objects_and_diagram_declarations_on_same_owner() {
        let mut s = studio();
        s.main_owner = None;
        s.source = "PROGRAM Main VAR b : MyType; END_VAR END_PROGRAM".into();
        s.objects[0].source =
            "PROGRAM Logic VAR values : ARRAY[0..2] OF MyType; END_VAR END_PROGRAM".into();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.declarations = "VAR value : MyType; END_VAR".into();
        s.objects.push(diagram);
        let other = objects::Object::new(
            Some(99),
            "OtherDevice".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        s.objects.push(other);
        let other_source = s.objects[4].source.clone();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Renamed".into();
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        assert_eq!(d.preview.as_ref().unwrap().edits.len(), 4);
        assert!(s.source.contains("MyType")); // Preview is read-only.
        s.object_action(&d).unwrap();
        assert!(s.source.contains("b : Renamed"));
        assert!(s.objects[0].source.contains("OF Renamed"));
        assert!(s.objects[1].source.starts_with("TYPE Renamed"));
        assert!(s.objects[3].declarations.contains(": Renamed"));
        assert_eq!(s.objects[4].source, other_source);
    }
    #[test]
    fn dut_rename_rejects_changed_context_without_partial_edits() {
        let mut s = studio();
        s.main_owner = None;
        s.source = "PROGRAM Main VAR b : MyType; END_VAR END_PROGRAM".into();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Renamed".into();
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        s.objects[0].source.push_str("\n// changed after review");
        let before = s.source.clone();
        let definition = s.objects[1].source.clone();
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.source, before);
        assert_eq!(s.objects[1].source, definition);
        assert_eq!(s.objects[1].name, "MyType");
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        s.runtime.task.name = "ChangedTask".into();
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.source, before);
    }
    #[test]
    fn dut_preview_rejects_unknown_uses_and_name_conflicts_atomically() {
        let mut s = studio();
        s.main_owner = None;
        s.source = "PROGRAM Main VAR b : MyType; END_VAR b.MyType := TRUE; END_PROGRAM".into();
        assert!(s.prepare_type_rename(1, "Renamed").is_err());
        assert!(s.source.contains("b : MyType"));
        s.source = "PROGRAM Main VAR Renamed : BOOL; b : MyType; END_VAR END_PROGRAM".into();
        assert!(s.prepare_type_rename(1, "Renamed").is_err());
        assert!(s.prepare_type_rename(1, "END_VAR").is_err());
        assert!(s.prepare_type_rename(1, "Logic").is_err());
    }
    #[test]
    fn fb_rename_updates_instance_types_and_preserves_instance_calls_and_members() {
        let mut s = studio();
        s.main_owner = None;
        s.objects[1] = objects::Object::new(
            None,
            "FB_Pump".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        s.objects[1].source = "FUNCTION_BLOCK FB_Pump\nVAR_INPUT Enabled : BOOL; END_VAR\nVAR_OUTPUT Ready : BOOL; END_VAR\nReady := Enabled;\nEND_FUNCTION_BLOCK".into();
        s.source = "PROGRAM Main\nVAR Pump : FB_Pump; Motors : ARRAY[0..1] OF FB_Pump; END_VAR\nPump(Enabled := TRUE);\nIF Pump.Ready THEN Pump.Enabled := FALSE; END_IF;\n// FB_Pump stays in this comment\nEND_PROGRAM".into();
        s.objects[0].source =
            "PROGRAM Logic VAR Backup : FB_Pump; END_VAR Backup(Enabled := FALSE); END_PROGRAM"
                .into();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "FB_Motor".into();
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        assert_eq!(d.preview.as_ref().unwrap().edits.len(), 3);
        assert!(s.objects[1].source.starts_with("FUNCTION_BLOCK FB_Pump"));
        s.object_action(&d).unwrap();
        assert!(s.objects[1].source.starts_with("FUNCTION_BLOCK FB_Motor"));
        assert!(s.objects[1].source.contains("Ready := Enabled;"));
        assert!(s.source.contains("Pump : FB_Motor"));
        assert!(s.source.contains("OF FB_Motor"));
        assert!(s.source.contains("Pump(Enabled := TRUE)"));
        assert!(s.source.contains("Pump.Ready"));
        assert!(s.source.contains("// FB_Pump stays in this comment"));
        assert!(s.objects[0].source.contains("Backup : FB_Motor"));
        assert!(s.objects[0].source.contains("Backup(Enabled := FALSE)"));
    }
    #[test]
    fn fb_rename_rejects_inheritance_wrong_header_and_library_references() {
        let mut s = studio();
        s.main_owner = None;
        s.objects[1] = objects::Object::new(
            None,
            "FB_Pump".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        s.source = "FUNCTION_BLOCK Child EXTENDS FB_Pump END_FUNCTION_BLOCK".into();
        assert!(s.prepare_type_rename(1, "FB_Motor").is_err());
        s.source = "PROGRAM Main END_PROGRAM".into();
        s.objects[0].source = "PROGRAM Logic VAR Pump : FB_Pump; END_VAR END_PROGRAM".into();
        s.objects[0].library = Some(library_repository::Lock {
            id: "test.library".into(),
            version: "1.0.0".into(),
            namespace: "Test".into(),
            license: "test".into(),
            package_sha256: "a".repeat(64),
            source_sha256: "b".repeat(64),
        });
        assert!(s.prepare_type_rename(1, "FB_Motor").is_err());
        s.objects[0].library = None;
        s.objects[1].source = "TYPE FB_Pump : BOOL; END_TYPE".into();
        assert!(s.prepare_type_rename(1, "FB_Motor").is_err());
        assert_eq!(s.objects[1].name, "FB_Pump");
    }
    #[test]
    fn fbd_rename_preserves_geometry_wires_ports_and_generated_instance_code() {
        let definition = user_fb::tests::pump_definition();
        let document = user_fb::tests::pump_diagram(&definition);
        let (renamed, changes) =
            renamed_fbd(&document, "FB_PumpControl", "FB_NewPump", true).unwrap();
        assert_eq!(changes.len(), 1);
        let mut normalized = renamed.clone();
        for network in &mut normalized.networks {
            for block in &mut network.graph.blocks {
                if let Some(cached) = &mut block.user_fb {
                    cached.object_name = definition.object_name.clone();
                    cached.type_name = definition.type_name.clone();
                }
            }
        }
        assert_eq!(normalized, document);
        let declarations = "VAR Enable,PumpRunning,Alarm:BOOL; Pressure,Setpoint:REAL; END_VAR";
        let before = fbd_compile::with_declarations(&document, "PumpDemo", declarations).unwrap();
        let after = fbd_compile::with_declarations(&renamed, "PumpDemo", declarations).unwrap();
        assert_eq!(after, before.replace("FB_PumpControl", "FB_NewPump"));
        let restored: networks::Document =
            toml::from_str(&toml::to_string(&renamed).unwrap()).unwrap();
        assert_eq!(restored, renamed);
    }
    #[test]
    fn fbd_rename_updates_disabled_networks_but_keeps_labels_comments_and_instance_names() {
        let definition = user_fb::tests::pump_definition();
        let mut document = user_fb::tests::pump_diagram(&definition);
        let mut disabled = document.networks[0].clone();
        disabled.id = 2;
        disabled.enabled = false;
        document.networks.push(disabled);
        document.networks[0].name = "FB_PumpControl".into();
        document.networks[0].comment = "Uses FB_PumpControl".into();
        document.networks[0].graph.blocks[3].name = "FB_PumpControl".into();
        let (renamed, changes) =
            renamed_fbd(&document, "FB_PumpControl", "FB_NewPump", true).unwrap();
        assert_eq!(changes.len(), 2);
        assert!(!renamed.networks[1].enabled);
        assert_eq!(renamed.networks[0].name, document.networks[0].name);
        assert_eq!(renamed.networks[0].comment, document.networks[0].comment);
        assert_eq!(renamed.networks[0].graph.blocks[3].name, "FB_PumpControl");
        assert_eq!(
            renamed.networks[1].graph.blocks[3]
                .user_fb
                .as_ref()
                .unwrap()
                .type_name,
            "FB_NewPump"
        );
    }
    #[test]
    fn fbd_rename_rejects_mismatched_identity_and_embedded_code_references() {
        let definition = user_fb::tests::pump_definition();
        let mut document = user_fb::tests::pump_diagram(&definition);
        document.networks[0].graph.blocks[3]
            .user_fb
            .as_mut()
            .unwrap()
            .object_name = "Other".into();
        let before = document.clone();
        assert!(renamed_fbd(&document, "FB_PumpControl", "FB_NewPump", true).is_err());
        assert_eq!(document, before);
        document = user_fb::tests::pump_diagram(&definition);
        document.networks[0].graph.blocks[0].execute_code = "FB_PumpControl();".into();
        assert!(renamed_fbd(&document, "FB_PumpControl", "FB_NewPump", true).is_err());
        assert!(renamed_fbd(
            &user_fb::tests::pump_diagram(&definition),
            "FB_PumpControl",
            "NewType",
            false
        )
        .is_err());
    }
    #[test]
    fn reviewed_fb_rename_changes_placed_blocks_atomically_and_rejects_changed_wires() {
        let mut s = studio();
        s.main_owner = None;
        s.objects[1] = objects::Object::new(
            None,
            "FB_PumpControl".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        let mut diagram = objects::Object::new(
            None,
            "PumpDemo".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.fbd.document = user_fb::tests::pump_diagram(&user_fb::tests::pump_definition());
        s.objects.push(diagram);
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "FB_NewPump".into();
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        assert_eq!(d.preview.as_ref().unwrap().diagrams.len(), 1);
        let source_before = s.objects[1].source.clone();
        s.objects[3].fbd.document.networks[0].graph.wires[0].feedback = true;
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[1].source, source_before);
        assert_eq!(
            s.objects[3].fbd.document.networks[0].graph.blocks[3]
                .user_fb
                .as_ref()
                .unwrap()
                .type_name,
            "FB_PumpControl"
        );
        d.preview = Some(s.prepare_type_rename(1, &d.name).unwrap());
        s.object_action(&d).unwrap();
        assert_eq!(s.objects[1].name, "FB_NewPump");
        assert_eq!(
            s.objects[3].fbd.document.networks[0].graph.blocks[3]
                .user_fb
                .as_ref()
                .unwrap()
                .type_name,
            "FB_NewPump"
        );
        assert!(s.objects[3].fbd.refresh_project_blocks);
        assert!(s.objects[3].fbd.document.networks[0].graph.wires[0].feedback);
    }
    #[test]
    fn delete_gvl_review_includes_exported_names_but_ignores_comments_and_strings() {
        assert_eq!(
            global_names("VAR_GLOBAL CONSTANT A,B:BOOL; Located AT %QX0.0:BOOL; END_VAR"),
            vec!["A", "B", "Located"]
        );
        let mut s = studio();
        s.main_owner = None;
        s.objects[2].source = "VAR_GLOBAL Enable : BOOL; END_VAR".into();
        s.source = "PROGRAM Main\n// ø Enable\nVAR text:STRING := 'Enable'; END_VAR\nEnable := TRUE;\nEND_PROGRAM".into();
        let review = s.delete_review(2).unwrap();
        assert_eq!(review.references.len(), 1);
        assert!(review.references[0]
            .label
            .contains("Main · line 4 · Enable"));
        let mut other = objects::Object::new(
            Some(99),
            "Other".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        other.source = "Enable := FALSE;".into();
        s.objects.push(other);
        assert_eq!(s.delete_review(2).unwrap().references, review.references);
    }
    #[test]
    fn delete_fb_review_lists_placed_blocks_and_gvl_report_is_bounded() {
        let mut s = studio();
        s.main_owner = None;
        s.objects[1] = objects::Object::new(
            None,
            "FB_PumpControl".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        let mut diagram = objects::Object::new(
            None,
            "PumpDemo".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.fbd.document = user_fb::tests::pump_diagram(&user_fb::tests::pump_definition());
        s.objects.push(diagram);
        let review = s.delete_review(1).unwrap();
        assert!(review.references.iter().any(|r| r
            .label
            .contains("PumpDemo · network 1 · Pump · placed project block")));
        s.source = "Enable := TRUE;\n".repeat(250);
        s.begin_object_action(2, true);
        let d = s.object_dialog.take().unwrap();
        assert_eq!(d.deletion.as_ref().unwrap().references.len(), 200);
        assert!(d.deletion.as_ref().unwrap().truncated);
        assert_eq!(s.objects.len(), 4);
    }
    #[test]
    fn delete_rejects_changed_sources_and_tasks_until_review_is_refreshed() {
        let mut s = studio();
        s.begin_object_action(0, true);
        let mut d = s.object_dialog.take().unwrap();
        s.objects[1].source.push_str("\n// changed");
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects.len(), 3);
        d.deletion = s.delete_review(0);
        s.runtime.task.calls.push(task::Call {
            program: "Logic".into(),
            instance: "LogicInstance".into(),
        });
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects.len(), 3);
        d.deletion = s.delete_review(0);
        assert!(d.deletion.as_ref().unwrap().references.iter().any(|r| r
            .label
            .contains("LogicInstance : Logic · call will be removed")));
        s.object_action(&d).unwrap();
        assert_eq!(s.objects.len(), 2);
        assert!(s.runtime.task.calls.is_empty());
    }
    #[test]
    fn delete_review_reports_remote_mapping_and_rejects_changes_before_removal() {
        let mut s = studio();
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        let entry = RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        s.add_instance(add_device::DeviceSelection {
            name: "TestDevice".into(),
            entry,
        })
        .unwrap();
        let id = s.instances[0].id;
        s.objects[0].owner = Some(id);
        s.instances[0].runtime.task.calls.push(task::Call {
            program: "Logic".into(),
            instance: "LogicInstance".into(),
        });
        let mut coupler = io_topology::Coupler::wago(1);
        let mut channel = io_mapping::Channel::new(1);
        channel.target = Some(io_mapping::Target {
            source: "Logic".into(),
            scope: "Logic".into(),
            instance: "LogicInstance".into(),
            path: "LogicInstance.Enable".into(),
            datatype: io_mapping::DataType::Bool,
            writable: true,
        });
        coupler.modules.push(io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 1,
            model: "750-400".into(),
            version: "1".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel],
        });
        s.instances[0].remote_io.push(coupler);
        assert!(s.prepare_program_rename(0, "NewLogic").is_err());
        assert_eq!(s.objects[0].name, "Logic");
        s.begin_object_action(0, true);
        let mut d = s.object_dialog.take().unwrap();
        assert!(d.deletion.as_ref().unwrap().references.iter().any(|r| r
            .label
            .contains("LogicInstance.Enable · mapping will be kept")));
        let references = &d.deletion.as_ref().unwrap().references;
        let task_index = references
            .iter()
            .position(|r| matches!(r.jump, Jump::Task(0)))
            .unwrap();
        let mapping_index = references
            .iter()
            .position(|r| {
                matches!(
                    r.jump,
                    Jump::Mapping {
                        coupler: 1,
                        slot: 1
                    }
                )
            })
            .unwrap();
        s.open_delete_reference(&d, task_index).unwrap();
        assert_eq!(s.active, Tab::Tasks);
        assert_eq!(s.instances[0].runtime.task_call, 0);
        s.io_mapping_search = "hidden by old filter".into();
        s.open_delete_reference(&d, mapping_index).unwrap();
        assert_eq!(s.active, Tab::Io);
        assert_eq!(s.io_module_selection.get(&(id, 1)), Some(&1));
        assert!(s.io_mapping_search.is_empty());
        assert_eq!(s.wago_scanners.get(&(id, 1)).unwrap().view, 0);
        s.instances[0].remote_io[0].modules[0].channels[0].address = 10;
        assert!(s.open_delete_reference(&d, mapping_index).is_err());
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[0].name, "Logic");
        d.deletion = s.delete_review(0);
        s.object_action(&d).unwrap();
        assert!(s.instances[0].runtime.task.calls.is_empty());
        assert_eq!(
            s.instances[0].remote_io[0].modules[0].channels[0]
                .target
                .as_ref()
                .unwrap()
                .path,
            "LogicInstance.Enable"
        );
    }
    #[test]
    fn delete_reference_navigation_selects_unicode_source_without_deleting_or_editing() {
        let mut s = studio();
        s.main_owner = None;
        s.source = "PROGRAM Main\n// ø æ å\nEnable := TRUE;\nEND_PROGRAM".into();
        s.begin_object_action(2, true);
        let d = s.object_dialog.take().unwrap();
        let reference = &d.deletion.as_ref().unwrap().references[0];
        let Jump::Source {
            object: None,
            range,
            ..
        } = &reference.jump
        else {
            panic!("expected Main source");
        };
        assert_eq!(
            s.source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Enable"
        );
        let before = s.source.clone();
        s.active = Tab::Object(0);
        s.open_delete_reference(&d, 0).unwrap();
        assert_eq!(s.active, Tab::Main);
        assert_eq!(s.objects.len(), 3);
        assert_eq!(s.source, before);
        s.source.push_str("\n// source changed");
        s.active = Tab::Object(0);
        assert!(s.open_delete_reference(&d, 0).is_err());
        assert_eq!(s.active, Tab::Object(0));
    }
    #[test]
    fn delete_reference_navigation_opens_diagram_declarations_and_stable_blocks() {
        let mut s = studio();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.declarations = "VAR data : MyType; END_VAR".into();
        s.objects.push(diagram);
        s.begin_object_action(1, true);
        let d = s.object_dialog.take().unwrap();
        let references = &d.deletion.as_ref().unwrap().references;
        let index = references
            .iter()
            .position(|r| {
                matches!(
                    r.jump,
                    Jump::Source {
                        object: Some(3),
                        declarations: true,
                        ..
                    }
                )
            })
            .unwrap();
        s.open_delete_reference(&d, index).unwrap();
        assert_eq!(s.active, Tab::Object(3));
        s.objects[1] = objects::Object::new(
            None,
            "FB_PumpControl".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        s.objects[3].declarations =
            "VAR Enable,PumpRunning,Alarm:BOOL; Pressure,Setpoint:REAL; END_VAR".into();
        s.objects[3].fbd.document =
            user_fb::tests::pump_diagram(&user_fb::tests::pump_definition());
        let before = s.objects[3].fbd.document.clone();
        s.begin_object_action(1, true);
        let d = s.object_dialog.take().unwrap();
        let index = d
            .deletion
            .as_ref()
            .unwrap()
            .references
            .iter()
            .position(|r| {
                matches!(
                    r.jump,
                    Jump::Fbd {
                        object: 3,
                        network: 1,
                        block: 4,
                        execute: None
                    }
                )
            })
            .unwrap();
        s.open_delete_reference(&d, index).unwrap();
        assert_eq!(s.active, Tab::Object(3));
        assert_eq!(s.objects[3].fbd.document, before);
        assert_eq!(s.objects.len(), 4);
    }
    #[test]
    fn delete_reference_navigation_opens_execute_code_at_character_range() {
        let mut s = studio();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.declarations = "VAR END_VAR".into();
        let mut block = fbd::Graph::default().blocks[0].clone();
        block.kind = fbd::BlockKind::Execute;
        block.id = 77;
        block.name = "Assignment".into();
        block.binding.clear();
        block.execute_code = "// ø\nEnable := TRUE;".into();
        diagram.fbd.document.networks[0].graph.blocks = vec![block];
        diagram.fbd.document.networks[0].graph.wires.clear();
        s.objects.push(diagram);
        s.begin_object_action(2, true);
        let d = s.object_dialog.take().unwrap();
        let index = d
            .deletion
            .as_ref()
            .unwrap()
            .references
            .iter()
            .position(|r| {
                matches!(
                    r.jump,
                    Jump::Fbd {
                        object: 3,
                        network: 1,
                        block: 77,
                        execute: Some(_)
                    }
                )
            })
            .unwrap();
        let Jump::Fbd {
            execute: Some(range),
            ..
        } = &d.deletion.as_ref().unwrap().references[index].jump
        else {
            unreachable!()
        };
        let code = s.objects[3].fbd.document.networks[0].graph.blocks[0]
            .execute_code
            .clone();
        assert_eq!(
            code.chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Enable"
        );
        s.open_delete_reference(&d, index).unwrap();
        assert_eq!(s.active, Tab::Object(3));
        assert_eq!(s.objects.len(), 4);
        assert_eq!(
            s.objects[3].fbd.document.networks[0].graph.blocks[0].execute_code,
            code
        );
    }
    #[test]
    fn reviewed_program_rename_preserves_task_order_instances_and_cycle_settings() {
        let mut s = studio();
        s.runtime.task.interval_ms = 250;
        s.objects.push(objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        let diagram_before = s.objects[3].fbd.document.clone();
        s.runtime.task.calls = vec![
            task::Call {
                program: "@main".into(),
                instance: "MainInstance".into(),
            },
            task::Call {
                program: "Logic".into(),
                instance: "First".into(),
            },
            task::Call {
                program: "logic".into(),
                instance: "Second".into(),
            },
        ];
        let before = s.objects[0].source.clone();
        s.begin_object_action(0, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Control".into();
        assert!(s.object_action(&d).is_err());
        d.program = Some(s.prepare_program_rename(0, &d.name).unwrap());
        assert_eq!(d.program.as_ref().unwrap().task_changes.len(), 2);
        assert_eq!(s.objects[0].source, before);
        s.object_action(&d).unwrap();
        assert!(s.objects[0].source.starts_with("PROGRAM Control"));
        assert_eq!(s.runtime.task.interval_ms, 250);
        assert!(s.objects[3].fbd.refresh_project_blocks);
        assert_eq!(s.objects[3].fbd.document, diagram_before);
        assert_eq!(
            s.runtime
                .task
                .calls
                .iter()
                .map(|c| c.program.as_str())
                .collect::<Vec<_>>(),
            vec!["@main", "Control", "Control"]
        );
        assert_eq!(
            s.runtime
                .task
                .calls
                .iter()
                .map(|c| c.instance.as_str())
                .collect::<Vec<_>>(),
            vec!["MainInstance", "First", "Second"]
        );
    }
    #[test]
    fn program_rename_rejects_changed_tasks_and_unsupported_code_references() {
        let mut s = studio();
        s.main_owner = None;
        s.begin_object_action(0, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Control".into();
        d.program = Some(s.prepare_program_rename(0, &d.name).unwrap());
        s.runtime.task.interval_ms += 1;
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[0].name, "Logic");
        s.source = "PROGRAM Main VAR value : INT; END_VAR Logic(); END_PROGRAM".into();
        assert!(s.prepare_program_rename(0, "Control").is_err());
        s.source = "PROGRAM Main VAR Control : BOOL; END_VAR END_PROGRAM".into();
        assert!(s.prepare_program_rename(0, "Control").is_err());
    }
    #[test]
    fn program_rename_handles_legacy_task_settings_without_renaming_instance() {
        let mut s = studio();
        s.runtime.task.program = Some("Logic".into());
        s.runtime.task.instance = "ExistingInstance".into();
        s.begin_object_action(0, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Control".into();
        d.program = Some(s.prepare_program_rename(0, &d.name).unwrap());
        assert_eq!(d.program.as_ref().unwrap().task_changes.len(), 1);
        s.object_action(&d).unwrap();
        assert_eq!(
            s.runtime.task.entries(),
            vec![task::Call {
                program: "Control".into(),
                instance: "ExistingInstance".into()
            }]
        );
    }
    #[test]
    fn uncalled_program_rename_keeps_legacy_task_representation_exactly() {
        let mut s = studio();
        s.runtime.task.program = Some("@main".into());
        s.runtime.task.instance = "ExistingMain".into();
        let task_before = s.runtime.task.clone();
        s.begin_object_action(0, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Control".into();
        d.program = Some(s.prepare_program_rename(0, &d.name).unwrap());
        assert!(d.program.as_ref().unwrap().task_changes.is_empty());
        s.object_action(&d).unwrap();
        assert_eq!(s.runtime.task, task_before);
        assert_eq!(s.objects[0].name, "Control");
    }
    fn mapped_globals() -> Studio {
        let mut s = studio();
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        let entry = RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        for name in ["PLC_A", "PLC_B"] {
            s.add_instance(add_device::DeviceSelection {
                name: name.into(),
                entry: entry.clone(),
            })
            .unwrap();
            s.source = "PROGRAM Main Enable := TRUE; END_PROGRAM".into();
            let mut coupler = io_topology::Coupler::wago(1);
            let mut channel = io_mapping::Channel::new(1);
            channel.name = "DI1".into();
            channel.address = 7;
            channel.address_confirmed = true;
            channel.target = Some(io_mapping::Target {
                source: "Globals".into(),
                scope: "GLOBAL".into(),
                instance: String::new(),
                path: "Enable".into(),
                datatype: io_mapping::DataType::Bool,
                writable: true,
            });
            coupler.modules.push(io_topology::Module { submodule: String::new(), parameters: Vec::new(),
                slot: 1,
                model: "750-400".into(),
                version: "1".into(),
                source_hash: "a".repeat(64),
                channels: vec![channel],
            });
            s.instances.last_mut().unwrap().remote_io.push(coupler);
        }
        s.objects[2].owner = Some(s.instances[0].id);
        s
    }
    #[test]
    fn reviewed_gvl_rename_updates_only_source_metadata_on_owning_device() {
        let mut s = mapped_globals();
        let source = s.objects[2].source.clone();
        let active_source = s.source.clone();
        let mut expected = s.instances[0].remote_io[0].clone();
        expected.modules[0].channels[0]
            .target
            .as_mut()
            .unwrap()
            .source = "PlantGlobals".into();
        let other = s.instances[1].remote_io.clone();
        let tasks: Vec<_> = s.instances.iter().map(|d| d.runtime.task.clone()).collect();
        s.begin_object_action(2, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "PlantGlobals".into();
        assert!(s.object_action(&d).is_err());
        d.gvl = Some(s.prepare_gvl_rename(2, &d.name).unwrap());
        assert_eq!(d.gvl.as_ref().unwrap().mappings.len(), 1);
        assert_eq!(s.objects[2].name, "Globals");
        s.object_action(&d).unwrap();
        assert_eq!(s.objects[2].name, "PlantGlobals");
        assert_eq!(s.objects[2].source, source);
        assert_eq!(s.source, active_source);
        assert_eq!(s.instances[0].remote_io[0], expected);
        assert_eq!(s.instances[1].remote_io, other);
        assert_eq!(
            s.instances
                .iter()
                .map(|d| d.runtime.task.clone())
                .collect::<Vec<_>>(),
            tasks
        );
        let restored: io_topology::Coupler =
            toml::from_str(&toml::to_string(&s.instances[0].remote_io[0]).unwrap()).unwrap();
        assert_eq!(restored, expected);
    }
    #[test]
    fn gvl_rename_rejects_stale_mapping_without_partial_source_label_changes() {
        let mut s = mapped_globals();
        s.begin_object_action(2, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "PlantGlobals".into();
        d.gvl = Some(s.prepare_gvl_rename(2, &d.name).unwrap());
        s.instances[0].remote_io[0].modules[0].channels[0].address = 8;
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[2].name, "Globals");
        assert_eq!(
            s.instances[0].remote_io[0].modules[0].channels[0]
                .target
                .as_ref()
                .unwrap()
                .source,
            "Globals"
        );
        d.gvl = Some(s.prepare_gvl_rename(2, &d.name).unwrap());
        s.object_action(&d).unwrap();
        assert_eq!(
            s.instances[0].remote_io[0].modules[0].channels[0].address,
            8
        );
        assert_eq!(
            s.instances[0].remote_io[0].modules[0].channels[0]
                .target
                .as_ref()
                .unwrap()
                .path,
            "Enable"
        );
    }
    #[test]
    fn gvl_rename_rejects_ambiguous_mapping_qualified_references_and_duplicate_topology() {
        let mut s = mapped_globals();
        s.instances[0].remote_io[0].modules[0].channels[0]
            .target
            .as_mut()
            .unwrap()
            .scope = "Logic".into();
        assert!(s.prepare_gvl_rename(2, "PlantGlobals").is_err());
        s.instances[0].remote_io[0].modules[0].channels[0]
            .target
            .as_mut()
            .unwrap()
            .scope = "GLOBAL".into();
        s.instances[0].remote_io[0].modules[0].channels[0]
            .target
            .as_mut()
            .unwrap()
            .path = "Unknown".into();
        assert!(s.prepare_gvl_rename(2, "PlantGlobals").is_err());
        s.instances[0].remote_io[0].modules[0].channels[0]
            .target
            .as_mut()
            .unwrap()
            .path = "Enable".into();
        s.instances[0].main = "PROGRAM Main Globals.Enable := TRUE; END_PROGRAM".into();
        assert!(s.prepare_gvl_rename(2, "PlantGlobals").is_err());
        s.instances[0].main = "PROGRAM Main Enable := TRUE; // Globals.Enable\nEND_PROGRAM".into();
        assert!(s.prepare_gvl_rename(2, "PlantGlobals").is_ok());
        let duplicate = s.instances[0].remote_io[0].clone();
        s.instances[0].remote_io.push(duplicate);
        assert!(s.prepare_gvl_rename(2, "PlantGlobals").is_err());
        assert_eq!(s.objects[2].name, "Globals");
    }
    const CALC_SOURCE: &str =
        "FUNCTION Calc : INT\nVAR_INPUT X : INT; END_VAR\nCalc := X + 1;\nEND_FUNCTION";
    fn function_studio() -> Studio {
        let mut s = studio();
        s.main_owner = None;
        s.source = "PROGRAM Main VAR Value:INT; END_VAR Value := Calc(X := 1); END_PROGRAM".into();
        s.objects[1] = objects::Object::new(
            None,
            "Calc".into(),
            objects::Kind::Function,
            objects::Language::St,
            "INT",
        );
        s.objects[1].source = CALC_SOURCE.into();
        s.objects[0].source =
            "PROGRAM Logic VAR Value:INT; END_VAR Value := Calc(X := 2); END_PROGRAM".into();
        let mut diagram = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        diagram.declarations = "VAR Value:INT; END_VAR".into();
        let mut block = fbd::Graph::default().blocks[0].clone();
        block.id = 77;
        block.kind = fbd::BlockKind::Execute;
        block.name = "Calculation".into();
        block.binding.clear();
        block.execute_code = "Value := Calc(X := 3); // Calc stays here".into();
        let mut run = fbd::Graph::default().blocks[0].clone();
        run.id = 1;
        run.name = "Run".into();
        run.value = true;
        run.binding.clear();
        block.x = 280.0;
        diagram.fbd.document.networks[0].graph.blocks = vec![run, block];
        diagram.fbd.document.networks[0].graph.wires = vec![fbd::Wire {
            from: 1,
            from_pin: 0,
            to: 77,
            pin: 0,
            feedback: false,
            inverted: false,
        }];
        s.objects.push(diagram);
        s
    }
    #[test]
    fn function_rewrite_supports_plain_returns_and_calls_but_keeps_literals() {
        let source = "FUNCTION Calc : INT VAR_INPUT X:INT; END_VAR VAR Text:STRING := 'Calc'; END_VAR IF X > 0 THEN Calc := Calc(X := X - 1); ELSE Calc := 0; END_IF; (* ø Calc *) END_FUNCTION";
        let after = function_uses(source, "Calc", "Adjusted", true).unwrap();
        assert!(after.starts_with("FUNCTION Adjusted : INT"));
        assert!(after.contains("THEN Adjusted := Adjusted(X := X - 1)"));
        assert!(after.contains("ELSE Adjusted := 0"));
        assert!(after.contains("'Calc'"));
        assert!(after.contains("(* ø Calc *)"));
        for source in [
            "VAR Calc:INT; END_VAR",
            "Drive.Calc(X:=1);",
            "Namespace::Calc(1);",
            "Value := Calc;",
            "FUNCTION Calc:INT VAR END_VAR Other(Calc := 1); Calc:=0; END_FUNCTION",
        ] {
            assert!(
                function_uses(source, "Calc", "Adjusted", source.starts_with("FUNCTION")).is_err(),
                "{source}"
            );
        }
    }
    #[test]
    fn reviewed_function_rename_updates_st_and_execute_without_changing_geometry() {
        let mut s = function_studio();
        let before = s.objects[3].fbd.document.clone();
        let mut other = objects::Object::new(
            Some(99),
            "Other".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        other.source = "PROGRAM Other Calc(); END_PROGRAM".into();
        s.objects.push(other);
        let other_source = s.objects[4].source.clone();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Adjusted".into();
        assert!(s.object_action(&d).is_err());
        d.function = Some(s.prepare_function_rename(1, &d.name).unwrap());
        assert_eq!(d.function.as_ref().unwrap().edits.len(), 3);
        assert_eq!(d.function.as_ref().unwrap().diagrams.len(), 1);
        assert_eq!(s.objects[1].name, "Calc");
        s.object_action(&d).unwrap();
        assert!(s.source.contains("Adjusted(X := 1)"));
        assert!(s.objects[0].source.contains("Adjusted(X := 2)"));
        assert!(s.objects[1].source.contains("FUNCTION Adjusted"));
        assert!(s.objects[1].source.contains("Adjusted := X + 1"));
        let mut expected = before;
        expected.networks[0].graph.blocks[1].execute_code =
            "Value := Adjusted(X := 3); // Calc stays here".into();
        assert_eq!(s.objects[3].fbd.document, expected);
        assert!(s.objects[3].fbd.refresh_project_blocks);
        assert_eq!(s.objects[4].source, other_source);
    }
    #[test]
    fn function_rename_rejects_stale_scope_shadowing_and_library_edits_atomically() {
        let mut s = function_studio();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        d.name = "Adjusted".into();
        d.function = Some(s.prepare_function_rename(1, &d.name).unwrap());
        s.objects[3].fbd.document.networks[0].graph.blocks[0].x += 10.0;
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[1].name, "Calc");
        assert!(s.source.contains("Calc(X"));
        s.objects[0].source = "PROGRAM Logic VAR Calc:INT; END_VAR END_PROGRAM".into();
        assert!(s.prepare_function_rename(1, "Adjusted").is_err());
        s.objects[0].source =
            "PROGRAM Logic VAR Value:INT; END_VAR Value:=Calc(X:=1); END_PROGRAM".into();
        s.objects[0].library = Some(library_repository::Lock {
            id: "test.library".into(),
            version: "1.0.0".into(),
            namespace: "Test".into(),
            license: "test".into(),
            package_sha256: "a".repeat(64),
            source_sha256: "b".repeat(64),
        });
        assert!(s.prepare_function_rename(1, "Adjusted").is_err());
        assert_eq!(s.objects[1].name, "Calc");
    }
    #[test]
    #[ignore = "requires installed semantic service and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_function_rename_in_st_and_execute() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut s = function_studio();
        let mut results = Vec::new();
        for pass in 0..2 {
            if pass == 1 {
                s.begin_object_action(1, false);
                let mut d = s.object_dialog.take().unwrap();
                d.name = "Adjusted".into();
                d.function = Some(s.prepare_function_rename(1, &d.name).unwrap());
                s.object_action(&d).unwrap();
            }
            let mut entries = vec![("Main".into(), None, s.source.clone())];
            for (index, object) in s
                .objects
                .iter()
                .enumerate()
                .filter(|(_, o)| o.kind == objects::Kind::Program && o.owner.is_none())
            {
                let source = if object.language == objects::Language::Fbd {
                    fbd_compile::with_declarations(
                        &object.fbd.document,
                        &object.name,
                        &object.declarations,
                    )
                    .unwrap()
                } else {
                    object.source.clone()
                };
                entries.push((object.name.clone(), Some(index), source));
            }
            let mut client = semantic::Client::default();
            client.request(
                source_bundle::assemble_entries(&entries, None, &s.objects),
                &egui::Context::default(),
            );
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while client.busy && std::time::Instant::now() < deadline {
                client.poll();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            results.push(client.result.take());
        }
        std::env::set_current_dir(previous).unwrap();
        for result in results {
            let report = result
                .expect("analysis completed")
                .expect("compiler report");
            let errors: Vec<_> = report
                .diagnostics
                .iter()
                .filter(|d| d.severity == "error")
                .map(|d| d.location.message.clone())
                .collect();
            assert!(errors.is_empty(), "{errors:?}");
        }
    }
    fn studio() -> Studio {
        let mut studio = Studio::new();
        studio.objects.clear();
        studio.tabs = vec![Tab::Main];
        studio.active_device = None;
        for (name, kind) in [
            ("Logic", objects::Kind::Program),
            ("MyType", objects::Kind::Dut),
            ("Globals", objects::Kind::Gvl),
        ] {
            studio.objects.push(objects::Object::new(
                None,
                name.into(),
                kind,
                objects::Language::St,
                "BOOL",
            ));
        }
        studio
    }
    #[test]
    fn rename_updates_declarations_and_task_calls_but_not_gvl_variables() {
        let mut s = studio();
        s.runtime.task.calls.push(task::Call {
            program: "Logic".into(),
            instance: "Instance".into(),
        });
        for (index, name) in [(0, "NewLogic"), (1, "NewType"), (2, "NewGlobals")] {
            s.begin_object_action(index, false);
            let mut d = s.object_dialog.take().unwrap();
            d.name = name.into();
            if s.objects[index].kind == objects::Kind::Gvl {
                d.gvl = Some(s.prepare_gvl_rename(index, name).unwrap());
            }
            if s.objects[index].kind == objects::Kind::Program {
                d.program = Some(s.prepare_program_rename(index, name).unwrap());
            }
            if s.objects[index].kind == objects::Kind::Dut {
                d.preview = Some(s.prepare_type_rename(index, name).unwrap());
            }
            s.object_action(&d).unwrap();
            assert_eq!(s.objects[index].name, name);
        }
        assert!(s.objects[0].source.starts_with("PROGRAM NewLogic"));
        assert!(s.objects[1].source.starts_with("TYPE NewType"));
        assert!(s.objects[2].source.contains("Enable : BOOL"));
        assert_eq!(s.runtime.task.calls[0].program, "NewLogic");
        assert_eq!(s.runtime.task.calls[0].instance, "Instance");
    }
    #[test]
    fn rename_rejects_duplicates_keywords_external_references_and_stale_source() {
        let mut s = studio();
        s.begin_object_action(1, false);
        let mut d = s.object_dialog.take().unwrap();
        for name in ["Logic", "END_VAR", "bad name"] {
            d.name = name.into();
            assert!(s.object_action(&d).is_err());
        }
        d.name = "NewType".into();
        s.objects[0].source.push_str("\nVAR value: MyType; END_VAR");
        assert!(s.object_action(&d).is_err());
        assert_eq!(s.objects[1].name, "MyType");
        s.objects[1].source.push(' ');
        assert!(s.object_action(&d).is_err());
    }
    #[test]
    fn delete_remaps_tabs_and_removes_only_matching_task_calls() {
        let mut s = studio();
        s.tabs = vec![Tab::Main, Tab::Object(0), Tab::Object(1), Tab::Object(2)];
        s.active = Tab::Object(2);
        s.runtime.task.calls = vec![
            task::Call {
                program: "Logic".into(),
                instance: "One".into(),
            },
            task::Call {
                program: "@main".into(),
                instance: "Two".into(),
            },
        ];
        s.begin_object_action(0, true);
        let d = s.object_dialog.take().unwrap();
        assert_eq!(s.objects.len(), 3); // Opening the confirmation does not delete.
        s.object_action(&d).unwrap();
        assert_eq!(s.objects.len(), 2);
        assert_eq!(s.active, Tab::Object(1));
        assert_eq!(s.tabs, vec![Tab::Main, Tab::Object(0), Tab::Object(1)]);
        assert_eq!(s.runtime.task.calls.len(), 1);
        assert_eq!(s.runtime.task.calls[0].program, "@main");
        assert!(s.object_action(&d).is_err());
    }
}
