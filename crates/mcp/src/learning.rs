//! Learning content beyond the help: Studio's project templates (what each starts with, which
//! controllers and libraries it offers, its README and ST sources) and the example programs.
//! Built in, read-only.
use serde_json::{json, Value};

include!(concat!(env!("OUT_DIR"), "/learning.rs"));

struct Template {
    folder: String,
    id: String,
    name: String,
    description: String,
    category: String,
    main: String,
    readme: String,
    hardware: Vec<String>,
    libraries: Vec<(String, String, Vec<String>)>,
    sources: Vec<(String, String)>,
}

fn text(value: &toml::Value, key: &str) -> String {
    value.get(key).and_then(toml::Value::as_str).unwrap_or("").trim().to_string()
}

fn templates() -> Vec<Template> {
    let mut out: Vec<(i64, Template)> = Vec::new();
    for (path, content) in LEARNING {
        let Some(folder) = path.strip_prefix("templates/").and_then(|p| p.strip_suffix("/template.toml")) else {
            continue;
        };
        let Ok(manifest) = toml::from_str::<toml::Value>(content) else {
            continue;
        };
        let file = |name: &str| {
            LEARNING
                .iter()
                .find(|(p, _)| *p == format!("templates/{folder}/{name}"))
                .map(|(_, text)| text.to_string())
        };
        let list = |key: &str| manifest.get(key).and_then(toml::Value::as_array).cloned().unwrap_or_default();
        let hardware = list("hardware").iter().map(|h| text(h, "name")).filter(|n| !n.is_empty()).collect();
        let libraries = list("libraries")
            .iter()
            .map(|l| {
                let sources = l
                    .get("sources")
                    .and_then(toml::Value::as_array)
                    .map(|s| s.iter().map(|s| text(s, "file")).collect())
                    .unwrap_or_default();
                (text(l, "name"), text(l, "description"), sources)
            })
            .collect();
        let main = text(&manifest, "main");
        let mut sources: Vec<(String, String)> = LEARNING
            .iter()
            .filter_map(|(p, t)| {
                let name = p.strip_prefix(&format!("templates/{folder}/"))?;
                name.ends_with(".st").then(|| (name.to_string(), t.to_string()))
            })
            .collect();
        // Main first, then the blocks.
        sources.sort_by_key(|(name, _)| (name != &main, name.clone()));
        out.push((
            manifest.get("order").and_then(toml::Value::as_integer).unwrap_or(1000),
            Template {
                folder: folder.to_string(),
                id: text(&manifest, "id"),
                name: text(&manifest, "name"),
                description: text(&manifest, "description"),
                category: text(&manifest, "category"),
                main,
                readme: file("README.md").unwrap_or_default(),
                hardware,
                libraries,
                sources,
            },
        ));
    }
    out.sort_by_key(|(order, t)| (*order, t.name.clone()));
    out.into_iter().map(|(_, t)| t).collect()
}

fn examples() -> Vec<(&'static str, &'static str)> {
    LEARNING
        .iter()
        .filter_map(|(p, t)| p.strip_prefix("examples/").and_then(|n| n.strip_suffix(".st")).map(|n| (n, *t)))
        .collect()
}

pub fn tools() -> Vec<Value> {
    let read_only = json!({"readOnlyHint": true, "openWorldHint": false});
    vec![
        json!({
            "name": "list_templates",
            "title": "List the project templates and example programs",
            "description": "The project templates on Studio's start page (name, id, category, what it \
                is for, which controllers and libraries it offers) and the example programs. A \
                beginner usually starts from a template: suggest one, then read it with read_template.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        }),
        json!({
            "name": "read_template",
            "title": "Read a template or example program",
            "description": "One template: what it is for, its choices (controllers, libraries), its \
                README and every Structured Text source it creates (Main first). Or one example \
                program by name. The sources build with Studio's compiler.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Template name, id or folder (HVAC, org.procerion.hvac-starter, 04-hvac), or an example program (Accumulator, Blink)."}
                },
                "required": ["name"]
            },
            "annotations": read_only
        }),
    ]
}

/// Runs a learning tool: `None` when there is no such tool.
pub fn call(name: &str, arguments: &Value) -> Option<Result<String, String>> {
    let wanted = arguments.get("name").and_then(Value::as_str).unwrap_or("").trim();
    Some(match name {
        "list_templates" => Ok(list()),
        "read_template" => read(wanted),
        _ => return None,
    })
}

fn list() -> String {
    let mut out = String::from("Project templates (Start page → choose a template):\n");
    for t in templates() {
        out += &format!("- {} ({}) · {}: {}", t.name, t.id, t.category, t.description);
        if !t.hardware.is_empty() {
            out += &format!(" Controllers: {}.", t.hardware.join(", "));
        }
        out += "\n";
    }
    out += "\nExample programs (Structured Text):\n";
    for (name, text) in examples() {
        let first = text
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("(*") || l.starts_with("//"))
            .map(|l| l.trim_start_matches("(*").trim_end_matches("*)").trim_start_matches("//").trim().to_string())
            .unwrap_or_default();
        out += &format!("- {name}{}\n", if first.is_empty() { String::new() } else { format!(": {first}") });
    }
    out
}

fn read(wanted: &str) -> Result<String, String> {
    if wanted.is_empty() {
        return Err("Give a template or example name; list_templates lists them.".into());
    }
    let all = templates();
    if let Some(t) = all.iter().find(|t| {
        t.name.eq_ignore_ascii_case(wanted) || t.id.eq_ignore_ascii_case(wanted) || t.folder.eq_ignore_ascii_case(wanted)
    }) {
        let mut out = format!("# {} ({})\n{}\nCategory: {}\n", t.name, t.id, t.description, t.category);
        if !t.hardware.is_empty() {
            out += &format!("Controllers to choose: {}.\n", t.hardware.join(", "));
        }
        if !t.libraries.is_empty() {
            out += "Libraries:\n";
            for (name, description, files) in &t.libraries {
                out += &format!("- {name}: {description} ({})\n", files.join(", "));
            }
        }
        if !t.readme.trim().is_empty() {
            out += &format!("\n## README\n{}\n", t.readme.trim());
        }
        for (name, source) in &t.sources {
            let role = if *name == t.main { " (Main)" } else { "" };
            out += &format!("\n## {name}{role}\n```iecst\n{}\n```\n", source.trim_end());
        }
        return Ok(out);
    }
    if let Some((name, source)) = examples().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(wanted)) {
        return Ok(format!("# Example program {name}\n```iecst\n{}\n```\n", source.trim_end()));
    }
    let names: Vec<String> = all.iter().map(|t| t.name.clone()).chain(examples().into_iter().map(|(n, _)| n.to_string())).collect();
    Err(format!("No template or example named {wanted}. Available: {}.", names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_built_in_with_its_sources() {
        let all = templates();
        assert!(all.len() >= 9, "{}", all.len());
        let hvac = all.iter().find(|t| t.id == "org.procerion.hvac-starter").unwrap();
        assert_eq!(hvac.sources[0].0, "Main.st", "Main first");
        assert!(hvac.sources.iter().any(|(n, _)| n == "FB_HeatingDemand.st"));
        assert!(hvac.hardware.contains(&"Procerion".to_string()));
        let listed = list();
        assert!(listed.contains("HVAC (org.procerion.hvac-starter)") && listed.contains("Accumulator"), "{listed}");
        let read_hvac = read("04-hvac").unwrap();
        assert!(read_hvac.contains("## Main.st (Main)") && read_hvac.contains("FUNCTION_BLOCK FB_HeatingDemand"), "{read_hvac}");
        assert_eq!(read("hvac").unwrap(), read_hvac, "by name, any case");
        assert!(read("blink").unwrap().contains("PROGRAM"));
        assert!(read("nope").unwrap_err().contains("Available"));
        assert!(read("").is_err());
    }
}
