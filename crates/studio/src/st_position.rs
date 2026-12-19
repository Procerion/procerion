pub fn position(source: &str, primary: usize, secondary: usize) -> (usize, usize, usize) {
    let mut line = 1;
    let mut column = 1;
    let mut length = 0;
    for (index, ch) in source.chars().enumerate() {
        length = index + 1;
        if index < primary {
            match ch {
                '\n' => {
                    line += 1;
                    column = 1;
                }
                '\r' => {}
                _ => column += 1,
            }
        }
    }
    (
        line,
        column,
        primary.min(length).abs_diff(secondary.min(length)),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_counts_characters_and_handles_crlf_and_invalid_cursors() {
        assert_eq!(position("øæ\r\n\tA", 5, 4), (2, 2, 1));
        assert_eq!(position("øæ\r\n\tA", 4, 4), (2, 1, 0));
        assert_eq!(position("", 100, 0), (1, 1, 0));
        assert_eq!(position("abc", 100, 1), (1, 4, 2));
    }
}
