use crate::build::Variable;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn field(value: &str) -> String {
    // Quote every field and neutralize spreadsheet formula prefixes.
    let prefix = if value.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{}{}\"", prefix, value.replace('"', "\"\""))
}

pub fn csv(
    md5: &str,
    age: f32,
    variables: &[Variable],
    selected: &BTreeSet<String>,
    values: &BTreeMap<String, String>,
) -> String {
    let mut result = String::from("program_id,age_seconds,variable,type,value,read\r\n");
    for variable in variables.iter().filter(|v| selected.contains(&v.path)) {
        let value = values.get(&variable.path);
        let row = [
            md5.to_owned(),
            format!("{age:.3}"),
            variable.path.clone(),
            variable.kind.clone(),
            value.cloned().unwrap_or_default(),
            value.is_some().to_string(),
        ];
        result.push_str(&row.iter().map(|v| field(v)).collect::<Vec<_>>().join(","));
        result.push_str("\r\n");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exports_only_selected_paths_and_marks_missing_values() {
        let variables: Vec<_> = ["MAIN.A", "MAIN.\"B", "MAIN.C"]
            .into_iter()
            .map(|path| Variable {
                address: None,
                array: 0,
                element: 0,
                path: path.into(),
                kind: "INT".into(),
                size: 2,
            })
            .collect();
        let selected = BTreeSet::from(["MAIN.A".into(), "MAIN.\"B".into()]);
        let values = BTreeMap::from([("MAIN.A".into(), "-12".into())]);
        let text = csv("id", 1.25, &variables, &selected, &values);
        assert!(text.contains("\"id\",\"1.250\",\"MAIN.A\",\"INT\",\"'-12\",\"true\""));
        assert!(text.contains("\"MAIN.\"\"B\",\"INT\",\"\",\"false\""));
        assert!(!text.contains("MAIN.C"));
        assert_eq!(field(" =SUM(1,2)"), "\"' =SUM(1,2)\"");
    }
}
