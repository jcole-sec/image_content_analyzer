//! The keywords to look for, and the search for them in the text of an image.

use std::path::Path;

use regex::{Regex, RegexBuilder};

/// A line of the keyword file that starts with this is a pattern, not a term
pub const PATTERN_PREFIX: &str = "re:";

/// One line of the keyword file
pub struct Keyword {
    /// What is shown for a match: the term in lower case, or the pattern as it was written
    name: String,
    kind: Kind,
}

enum Kind {
    /// In lower case
    Term(String),
    Pattern(Regex),
}

impl Keyword {
    pub fn name(&self) -> &str {
        &self.name
    }

    fn is_in(&self, text: &str, lowercase: &str, whole_words: bool) -> bool {
        match &self.kind {
            Kind::Term(term) if whole_words => has_word(lowercase, term),
            Kind::Term(term) => lowercase.contains(term.as_str()),
            Kind::Pattern(pattern) => pattern.is_match(text),
        }
    }
}

/// Reads the keyword file: one term or pattern on each line
pub fn read(path: &Path) -> Result<Vec<Keyword>, String> {
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    parse(&String::from_utf8_lossy(&data))
}

/// Terms and patterns are compared without regard to case. Empty lines are left out, since an empty term
/// would be found in every text, and so are repeats.
pub fn parse(text: &str) -> Result<Vec<Keyword>, String> {
    let mut keywords: Vec<Keyword> = Vec::new();
    for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim_end();
        let keyword = match line.strip_prefix(PATTERN_PREFIX) {
            Some(pattern) => {
                // The regex crate takes time in proportion to the text, whatever the pattern
                let built = RegexBuilder::new(pattern).case_insensitive(true).multi_line(true).build();
                let built =
                    built.map_err(|error| format!("line {}: not a pattern that can be used\n{error}", number + 1))?;
                if built.is_match("") {
                    return Err(format!("line {}: the pattern would be found in every text", number + 1));
                }
                Keyword { name: line.to_string(), kind: Kind::Pattern(built) }
            }
            None if line.trim().is_empty() => continue,
            None => Keyword { name: line.to_lowercase(), kind: Kind::Term(line.to_lowercase()) },
        };
        if !keywords.iter().any(|known| known.name == keyword.name) {
            keywords.push(keyword);
        }
    }
    Ok(keywords)
}

/// Whether the term is in the text without a letter, digit or underscore directly before or after it
fn has_word(text: &str, term: &str) -> bool {
    let of_a_word = |character: char| character.is_alphanumeric() || character == '_';
    let mut from = 0;
    while let Some(position) = text[from..].find(term) {
        let (start, end) = (from + position, from + position + term.len());
        if !text[..start].chars().next_back().is_some_and(of_a_word)
            && !text[end..].chars().next().is_some_and(of_a_word)
        {
            return true;
        }
        // The next place may overlap this one
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Returns the names of the keywords that the text contains, in the order of the keyword file. With
/// `whole_words`, a term inside a longer word does not count. Patterns say this for themselves.
pub fn found<'a>(keywords: &'a [Keyword], text: &str, whole_words: bool) -> Vec<&'a str> {
    let lowercase = text.to_lowercase();
    keywords.iter().filter(|keyword| keyword.is_in(text, &lowercase, whole_words)).map(Keyword::name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(keywords: &[Keyword]) -> Vec<&str> {
        keywords.iter().map(Keyword::name).collect()
    }

    #[test]
    fn keywords_are_lowercase_without_empty_lines_or_repeats() {
        let keywords = parse("\u{feff}Secret\r\nusername  \n\n   \npass word\nSECRET\nspider").unwrap();
        assert_eq!(names(&keywords), ["secret", "username", "pass word", "spider"]);
        assert!(parse("").unwrap().is_empty());
    }

    #[test]
    fn keywords_are_found_without_regard_to_case() {
        let keywords = parse("secret\nusername\npassword").unwrap();
        assert_eq!(found(&keywords, "User Name: x\nPASSWORD: y\nUsername", false), ["username", "password"]);
        assert!(found(&keywords, "", false).is_empty());
        assert!(found(&[], "secret", false).is_empty());
    }

    #[test]
    fn whole_words_are_not_found_inside_longer_words() {
        let keywords = parse("pass\nuser name\nc++\naa").unwrap();
        assert_eq!(found(&keywords, "passwords of the user names, in C++", true), ["c++"]);
        assert_eq!(found(&keywords, "Pass: x (user name)", true), ["pass", "user name"]);
        assert_eq!(found(&keywords, "bypass pass_word 1pass, then pass.", true), ["pass"]);
        // A place that does not count can overlap one that does
        assert_eq!(found(&keywords, "aaa aa", true), ["aa"]);
        assert!(found(&keywords, "aaa", true).is_empty());
        assert_eq!(found(&keywords, "passwords", false), ["pass"]);
    }

    #[test]
    fn patterns_are_found() {
        let keywords = parse(
            "re:\\b\\d{4}([ -]?\\d{4}){3}\\b\nRE:literal\nre:^key\\s*[:=]\nre:AKIA[0-9A-Z]{16}  \nre:AKIA[0-9A-Z]{16}",
        )
        .unwrap();
        assert_eq!(
            names(&keywords),
            ["re:\\b\\d{4}([ -]?\\d{4}){3}\\b", "re:literal", "re:^key\\s*[:=]", "re:AKIA[0-9A-Z]{16}"]
        );
        assert_eq!(found(&keywords, "card 4111 1111-11111111.", true), ["re:\\b\\d{4}([ -]?\\d{4}){3}\\b"]);
        assert!(found(&keywords, "card 4111 1111 1111 11112", false).is_empty());
        // Without regard to case, and with ^ at the start of each line
        assert_eq!(
            found(&keywords, "id\nKey = akiaabcdefghij012345", false),
            ["re:^key\\s*[:=]", "re:AKIA[0-9A-Z]{16}"]
        );
        // Only a lowercase prefix makes a pattern
        assert_eq!(found(&keywords, "a RE:Literal b", false), ["re:literal"]);
    }

    #[test]
    fn patterns_that_cannot_be_used_are_refused() {
        assert!(parse("secret\n\nre:(open").is_err_and(|reason| reason.starts_with("line 3: not a pattern")));
        assert!(parse("re:").is_err_and(|reason| reason.contains("line 1") && reason.contains("every text")));
        assert!(parse("re:x*").is_err_and(|reason| reason.contains("every text")));
    }
}
