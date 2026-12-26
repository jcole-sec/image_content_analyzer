//! The keywords to look for, and the search for them in the text of an image.

use std::path::Path;

/// Reads the keyword file: one term on each line, compared without regard to case. Empty lines are left out,
/// since an empty term would be found in every text.
pub fn read(path: &Path) -> std::io::Result<Vec<String>> {
    Ok(parse(&String::from_utf8_lossy(&std::fs::read(path)?)))
}

pub fn parse(text: &str) -> Vec<String> {
    let mut keywords: Vec<String> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let keyword = line.trim_end().to_lowercase();
        if !keyword.trim().is_empty() && !keywords.contains(&keyword) {
            keywords.push(keyword);
        }
    }
    keywords
}

/// Returns the keywords that the text contains, in the order of the keyword file
pub fn found<'a>(keywords: &'a [String], text: &str) -> Vec<&'a str> {
    let text = text.to_lowercase();
    keywords.iter().filter(|keyword| text.contains(keyword.as_str())).map(String::as_str).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_are_lowercase_without_empty_lines_or_repeats() {
        let keywords = parse("\u{feff}Secret\r\nusername  \n\n   \npass word\nSECRET\nspider");
        assert_eq!(keywords, ["secret", "username", "pass word", "spider"]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn keywords_are_found_without_regard_to_case() {
        let keywords = parse("secret\nusername\npassword");
        assert_eq!(found(&keywords, "User Name: x\nPASSWORD: y\nUsername"), ["username", "password"]);
        assert!(found(&keywords, "").is_empty());
        assert!(found(&[], "secret").is_empty());
    }
}
