//! Filter build output without discarding structured source locations.
use crate::build_diagnostics::Diagnostic;
pub enum Row<'a> {
    Text(&'a str),
    Diagnostic(Diagnostic),
}
pub fn rows<'a>(log: &'a str, query: &str) -> Vec<Row<'a>> {
    let query = query.trim().to_lowercase();
    log.lines()
        .filter_map(|line| {
            if let Some(issue) = line
                .strip_prefix("PROCERION_DIAGNOSTIC ")
                .and_then(|json| serde_json::from_str::<Diagnostic>(json).ok())
            {
                let text = format!(
                    "{}:{}:{} {} {}",
                    issue.source, issue.line, issue.column, issue.message, issue.code_line
                );
                if query.is_empty() || text.to_lowercase().contains(&query) {
                    Some(Row::Diagnostic(issue))
                } else {
                    None
                }
            } else if query.is_empty() || line.to_lowercase().contains(&query) {
                Some(Row::Text(line))
            } else {
                None
            }
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_preserves_decoded_unicode_locations_and_original_log() {
        let log = concat!("Build stage: compiling\n",
            "PROCERION_DIAGNOSTIC {\"source\":\"M\\u00e5ling\",\"object\":7,\"line\":3,\"column\":5,\"message\":\"Invalid type\",\"code_line\":\"Motor := 1;\"}\n",
            "Process exit: 1\n");
        let visible = rows(log, " M\u{00c5}LING ");
        assert_eq!(visible.len(), 1);
        let Row::Diagnostic(issue) = &visible[0] else {
            panic!("must keep source location");
        };
        assert_eq!(issue.object, Some(7));
        assert_eq!(issue.line, 3);
        assert_eq!(issue.column, 5);
        assert_eq!(rows(log, "motor").len(), 1);
        assert_eq!(rows(log, "[literal]").len(), 0);
        assert!(log.contains("Build stage: compiling"));
        assert_eq!(rows(log, "").len(), 3);
    }
    #[test]
    fn malformed_diagnostics_remain_searchable_text() {
        let visible = rows("PROCERION_DIAGNOSTIC broken JSON\nnormal", "broken");
        assert!(matches!(
            visible.as_slice(),
            [Row::Text("PROCERION_DIAGNOSTIC broken JSON")]
        ));
    }
}
