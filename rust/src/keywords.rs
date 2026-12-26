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

/// How the terms are looked for
#[derive(Clone, Copy, Default)]
pub struct Search {
    /// A term inside a longer word does not count
    pub whole_words: bool,
    /// How many wrong, missing or extra characters a term may have, for what the OCR misreads
    pub mistakes: usize,
}

/// A keyword that a text contains
#[derive(Debug, PartialEq)]
pub struct Found<'a> {
    /// The name of the keyword
    pub keyword: &'a str,
    /// What the text has in its place, in lower case, if that is not the term itself
    pub written: Option<String>,
}

impl Keyword {
    #[cfg(test)]
    pub fn name(&self) -> &str {
        &self.name
    }

    fn find(&self, text: &str, lowercase: &str, search: Search) -> Option<Found<'_>> {
        let exact = match &self.kind {
            Kind::Term(term) if search.whole_words => has_word(lowercase, term),
            Kind::Term(term) => lowercase.contains(term.as_str()),
            Kind::Pattern(pattern) => pattern.is_match(text),
        };
        if exact {
            return Some(Found { keyword: &self.name, written: None });
        }
        let Kind::Term(term) = &self.kind else { return None };
        let written = nearly(lowercase, term, search)?;
        Some(Found { keyword: &self.name, written: Some(written) })
    }
}

/// How many mistakes a term may have: no more than one for every four of its characters, so that short
/// terms are not found everywhere
fn mistakes_for(term_length: usize, most: usize) -> usize {
    most.min(term_length / 4)
}

/// Returns the part of the text that is the term but for a few mistakes: wrong, missing or extra characters.
/// Of several such parts, the first one with the fewest mistakes.
fn nearly(text: &str, term: &str, search: Search) -> Option<String> {
    let term: Vec<char> = term.chars().collect();
    let allowed = mistakes_for(term.len(), search.mistakes);
    if allowed == 0 {
        return None;
    }
    let text: Vec<char> = text.chars().collect();
    let of_a_word = |character: &char| character.is_alphanumeric() || *character == '_';
    let mut best: Option<(usize, usize, usize)> = None;
    for start in 0..text.len() {
        if search.whole_words && start > 0 && of_a_word(&text[start - 1]) {
            continue;
        }
        // A part that starts with a space is the part after it with one more mistake
        if text[start].is_whitespace() {
            continue;
        }
        // The edit distance between the term and each part of the text that starts here
        let longest = (term.len() + allowed).min(text.len() - start);
        let mut distances: Vec<usize> = (0..=term.len()).collect();
        for length in 1..=longest {
            let character = text[start + length - 1];
            let mut diagonal = distances[0];
            distances[0] = length;
            for position in 1..=term.len() {
                let above = distances[position];
                let changed = diagonal + usize::from(term[position - 1] != character);
                distances[position] = changed.min(above + 1).min(distances[position - 1] + 1);
                diagonal = above;
            }
            let mistakes = distances[term.len()];
            let ends_a_word = text.get(start + length).is_none_or(|next| !of_a_word(next));
            if mistakes <= allowed
                && (!search.whole_words || ends_a_word)
                && !text[start + length - 1].is_whitespace()
                && best.is_none_or(|(fewest, _, _)| mistakes < fewest)
            {
                best = Some((mistakes, start, length));
            }
        }
        if best.is_some_and(|(fewest, _, _)| fewest <= 1) {
            break;
        }
    }
    best.map(|(_, start, length)| text[start..start + length].iter().collect())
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

/// Returns the keywords that the text contains, in the order of the keyword file. The search options are
/// for the terms; patterns say for themselves what they find.
pub fn found<'a>(keywords: &'a [Keyword], text: &str, search: Search) -> Vec<Found<'a>> {
    let lowercase = text.to_lowercase();
    keywords.iter().filter_map(|keyword| keyword.find(text, &lowercase, search)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the keywords that are found exactly
    fn named<'a>(keywords: &'a [Keyword], text: &str, whole_words: bool) -> Vec<&'a str> {
        let all = found(keywords, text, Search { whole_words, mistakes: 0 });
        assert!(all.iter().all(|one| one.written.is_none()));
        all.iter().map(|one| one.keyword).collect()
    }

    /// The keywords that are found with up to so many mistakes, each with what the text has in its place
    fn nearly_found<'a>(
        keywords: &'a [Keyword],
        text: &str,
        mistakes: usize,
        whole_words: bool,
    ) -> Vec<(&'a str, String)> {
        let all = found(keywords, text, Search { whole_words, mistakes });
        all.into_iter().map(|one| (one.keyword, one.written.unwrap_or_default())).collect()
    }

    #[test]
    fn terms_are_found_with_a_few_mistakes() {
        let keywords = parse("password\nkey\nuser name\nre:secret\nspider").unwrap();
        let pair = |keyword: &'static str, written: &str| (keyword, written.to_string());
        // A wrong, a missing and an extra character
        assert_eq!(nearly_found(&keywords, "the Passw0rd: x", 1, false), [pair("password", "passw0rd")]);
        assert_eq!(nearly_found(&keywords, "pasword=1", 1, false), [pair("password", "pasword")]);
        assert_eq!(nearly_found(&keywords, "my pass word", 1, false), [pair("password", "pass word")]);
        // The term itself is found as before, also among parts that are near it
        assert_eq!(nearly_found(&keywords, "pasword password", 2, false), [pair("password", "")]);
        // Of several parts, the one with the fewest mistakes
        assert_eq!(nearly_found(&keywords, "pa5sw0rd passw0rd", 2, false), [pair("password", "passw0rd")]);
        assert_eq!(nearly_found(&keywords, "pa5sw0rd", 2, false), [pair("password", "pa5sw0rd")]);
        assert!(nearly_found(&keywords, "pa5sw0rd", 1, false).is_empty());
        assert!(nearly_found(&keywords, "passw0rd", 0, false).is_empty());
        // One mistake for every four characters: none in short terms, and no more than asked for
        assert!(nearly_found(&keywords, "kev kay ke", 3, false).is_empty());
        assert_eq!(nearly_found(&keywords, "sp1der sp1d3r", 3, false), [pair("spider", "sp1der")]);
        assert!(nearly_found(&keywords, "sp1d3r", 3, false).is_empty());
        assert_eq!(nearly_found(&keywords, "usernane", 2, false), [pair("user name", "usernane")]);
        // Patterns are not changed
        assert!(nearly_found(&keywords, "secrat", 3, false).is_empty());
        assert_eq!(nearly_found(&keywords, "a secret", 3, false), [pair("re:secret", "")]);
        // Whole words stay whole words
        assert_eq!(nearly_found(&keywords, "passw0rd.", 1, true), [pair("password", "passw0rd")]);
        assert!(nearly_found(&keywords, "passw0rds xpassw0rd", 1, true).is_empty());
        assert_eq!(nearly_found(&keywords, "passwords", 1, true), [pair("password", "passwords")]);
        // Other alphabets count by characters
        let keywords = parse("gru\u{df}wort").unwrap();
        assert_eq!(nearly_found(&keywords, "Das Grusswort", 2, false), [pair("gru\u{df}wort", "grusswort")]);
        assert_eq!(nearly_found(&keywords, "GRU\u{df}W0RT", 1, false), [pair("gru\u{df}wort", "gru\u{df}w0rt")]);
    }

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
        assert_eq!(named(&keywords, "User Name: x\nPASSWORD: y\nUsername", false), ["username", "password"]);
        assert!(named(&keywords, "", false).is_empty());
        assert!(named(&[], "secret", false).is_empty());
    }

    #[test]
    fn whole_words_are_not_found_inside_longer_words() {
        let keywords = parse("pass\nuser name\nc++\naa").unwrap();
        assert_eq!(named(&keywords, "passwords of the user names, in C++", true), ["c++"]);
        assert_eq!(named(&keywords, "Pass: x (user name)", true), ["pass", "user name"]);
        assert_eq!(named(&keywords, "bypass pass_word 1pass, then pass.", true), ["pass"]);
        // A place that does not count can overlap one that does
        assert_eq!(named(&keywords, "aaa aa", true), ["aa"]);
        assert!(named(&keywords, "aaa", true).is_empty());
        assert_eq!(named(&keywords, "passwords", false), ["pass"]);
    }

    #[test]
    fn patterns_are_found() {
        let keywords = parse(
            "re:\\b\\d{4}([ -]?\\d{4}){3}\\b\nRE:literal\nre:^key\\s*[:=]\nre:tok_[0-9a-f]{8}  \nre:tok_[0-9a-f]{8}",
        )
        .unwrap();
        assert_eq!(
            names(&keywords),
            ["re:\\b\\d{4}([ -]?\\d{4}){3}\\b", "re:literal", "re:^key\\s*[:=]", "re:tok_[0-9a-f]{8}"]
        );
        assert_eq!(named(&keywords, "card 4111 1111-11111111.", true), ["re:\\b\\d{4}([ -]?\\d{4}){3}\\b"]);
        assert!(named(&keywords, "card 4111 1111 1111 11112", false).is_empty());
        // Without regard to case, and with ^ at the start of each line
        assert_eq!(named(&keywords, "id\nKey = TOK_0123ABCD", false), ["re:^key\\s*[:=]", "re:tok_[0-9a-f]{8}"]);
        // Only a lowercase prefix makes a pattern
        assert_eq!(named(&keywords, "a RE:Literal b", false), ["re:literal"]);
    }

    #[test]
    fn patterns_that_cannot_be_used_are_refused() {
        assert!(parse("secret\n\nre:(open").is_err_and(|reason| reason.starts_with("line 3: not a pattern")));
        assert!(parse("re:").is_err_and(|reason| reason.contains("line 1") && reason.contains("every text")));
        assert!(parse("re:x*").is_err_and(|reason| reason.contains("every text")));
    }
}
