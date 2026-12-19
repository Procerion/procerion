//! Bounded source description of a one-dimensional named-element array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayType {
    pub element: String,
    pub lower: i64,
    pub upper: i64,
}
impl ArrayType {
    pub fn parse(datatype: &str) -> Option<Self> {
        if datatype.len() > 4096 {
            return None;
        }
        let compact: String = datatype
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let bounds = compact.strip_prefix("ARRAY[")?;
        let (range, _) = bounds.split_once("]OF")?;
        let element_tail = datatype.split_once(']')?.1.trim_start();
        if !element_tail.get(..2)?.eq_ignore_ascii_case("OF") {
            return None;
        }
        let element = element_tail.get(2..)?.trim();
        let (lower, upper) = range.split_once("..")?;
        let lower = lower.parse::<i64>().ok()?;
        let upper = upper.parse::<i64>().ok()?;
        if lower > upper
            || element.is_empty()
            || (!element.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
                && crate::type_aliases::bounded_text(element).is_none())
        {
            return None;
        }
        Some(Self {
            element: crate::type_aliases::bounded_text(element)
                .unwrap_or_else(|| element.to_ascii_uppercase()),
            lower,
            upper,
        })
    }
    pub fn element_at(&self, literal: Option<i64>) -> Option<&str> {
        if literal.is_some_and(|index| index < self.lower || index > self.upper) {
            return None;
        }
        Some(&self.element)
    }
}
