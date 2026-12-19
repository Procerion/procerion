//! Markdown inventory from the same immutable snapshot as the other report formats.
use super::Snapshot;
use serde_json::Value;

// JSON strings retain exact newlines and whitespace; variable-length code spans
// prevent project text from becoming Markdown links, HTML, or formatting.
fn scalar(value: &Value) -> String {
    let text = value.to_string();
    let longest = text.split(|character| character != '`').map(str::len).max().unwrap_or(0);
    let delimiter = "`".repeat(longest + 1);
    format!("{delimiter} {text} {delimiter}")
}
fn label(key: &str) -> String {
    key.replace('_', " ").chars().map(|character| {
        if character.is_ascii_alphanumeric() || character == ' ' { character } else { ' ' }
    }).collect()
}
fn entry(output: &mut String, name: &str, value: &Value, depth: usize) {
    let indent = "  ".repeat(depth);
    let title = label(name);
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            output.push_str(&format!("{indent}- **{title}**\n"));
            for (key, value) in fields { entry(output, key, value, depth + 1); }
        }
        Value::Array(items) if !items.is_empty() => {
            output.push_str(&format!("{indent}- **{title}** ({} items)\n", items.len()));
            for (index, value) in items.iter().enumerate() { entry(output, &format!("Item {}", index + 1), value, depth + 1); }
        }
        _ => output.push_str(&format!("{indent}- **{title}:** {}\n", scalar(value))),
    }
}
impl Snapshot {
    pub(super) fn markdown(&self) -> Result<String, String> {
        let value = serde_json::to_value(self).map_err(|error| error.to_string())?;
        let fields = value.as_object().ok_or("Report snapshot must be an object")?;
        let mut output = String::from("# Procerion project inventory\n\nGenerated from the current in-memory project. This report documents configuration; it does not confirm deployed code, live values or physical I/O.\n\nString values use JSON notation to preserve exact field text. Full source and graphical diagrams remain available in the HTML, PDF and JSON report options.\n");
        for (name, value) in fields {
            output.push_str(&format!("\n## {}\n\n", label(name)));
            match value {
                Value::Object(_) | Value::Array(_) => entry(&mut output, name, value, 0),
                _ => output.push_str(&format!("{}\n", scalar(value))),
            }
        }
        Ok(output)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Studio;
    #[test]
    fn inventory_preserves_snapshot_identity_and_all_serialized_sections() {
        let studio = Studio::new();let snapshot = Snapshot::capture(&studio).unwrap();
        let json = serde_json::to_value(&snapshot).unwrap();let markdown = snapshot.markdown().unwrap();
        assert!(markdown.contains(&snapshot.snapshot_sha256));
        assert!(markdown.contains("## contains unsaved changes\n\n` true `"));
        for key in json.as_object().unwrap().keys() { assert!(markdown.contains(&format!("## {}\n", label(key)))); }
        assert_eq!(markdown, snapshot.markdown().unwrap());
    }
    #[test]
    fn project_text_cannot_break_code_spans_and_newlines_are_preserved() {
        let value = Value::String("\n[link](https://example.invalid) <img src=x> ` `` ``` | æøå".into());
        let encoded = scalar(&value);
        assert!(encoded.starts_with("```` "));assert!(encoded.ends_with(" ````"));
        assert!(encoded.contains("\\n"));assert!(!encoded.contains('\n'));assert!(encoded.contains("æøå"));
        let mut nested = String::new();entry(&mut nested, "channels", &serde_json::json!([{ "address": 0, "confirmed": false, "mapping": null }]), 0);
        assert!(nested.contains("**address:** ` 0 `"));assert!(nested.contains("**confirmed:** ` false `"));assert!(nested.contains("**mapping:** ` null `"));
    }
}
