use fancy_regex::Regex;
use std::sync::OnceLock;

fn text_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(\\(operatorname|mathrm|text|mathbf)\s?\*?\s?\{.*?\})").expect("text pattern")
    })
}

fn no_letter_space_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?!\\ )([^\p{L}])\s+?([^\p{L}])").expect("pattern 1"))
}

fn no_letter_letter_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?!\\ )([^\p{L}])\s+?([a-zA-Z])").expect("pattern 2"))
}

fn letter_no_letter_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"([a-zA-Z])\s+?([^\p{L}])").expect("pattern 3"))
}

pub fn post_process_latex(input: &str) -> String {
    let collapsed = text_pattern().replace_all(input, |caps: &fancy_regex::Captures<'_>| {
        caps.get(0)
            .map(|matched| matched.as_str().replace(' ', ""))
            .unwrap_or_default()
    });

    let mut result = collapsed.to_string();
    for _ in 0..10_000 {
        let mut next = no_letter_space_pattern()
            .replace_all(&result, "$1$2")
            .to_string();
        next = no_letter_letter_pattern()
            .replace_all(&next, "$1$2")
            .to_string();
        next = letter_no_letter_pattern()
            .replace_all(&next, "$1$2")
            .to_string();
        if next == result {
            break;
        }
        result = next;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_spaces_between_symbols_but_keeps_commands() {
        assert_eq!(post_process_latex("x ^ 2 + 1"), "x^2+1");
        assert_eq!(post_process_latex("\\frac { 1 } { 2 }"), "\\frac{1}{2}");
    }

    #[test]
    fn collapses_text_commands() {
        assert_eq!(post_process_latex("\\text { hello }"), "\\text{hello}");
    }

    #[test]
    fn removes_spaces_around_operators() {
        assert_eq!(post_process_latex("a + b = c"), "a+b=c");
    }

    #[test]
    fn keeps_escaped_spaces_and_letter_sequences() {
        assert_eq!(post_process_latex("a\\ b"), "a\\ b");
        assert_eq!(post_process_latex("\\alpha \\beta"), "\\alpha\\beta");
    }
}
