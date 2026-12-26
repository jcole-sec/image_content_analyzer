//! Prints what was found: as text for people, or as JSON or CSV for other programs.

use std::path::Path;

use clap::ValueEnum;

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum Format {
    /// For reading, in the form that the Python script prints
    Text,
    /// One JSON document, printed when all images are read
    Json,
    /// One line for each match, after a line with the column names
    Csv,
}

struct Match {
    file: String,
    keyword: String,
    text: Option<String>,
}

pub struct Report {
    format: Format,
    with_text: bool,
    // Kept only for JSON, which is one document
    matches: Vec<Match>,
    failures: Vec<(String, String)>,
}

/// A JSON string, with its quotes
fn json_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            other if u32::from(other) < 0x20 => quoted.push_str(&format!("\\u{:04x}", u32::from(other))),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// One line of CSV, without its line end. A field is quoted if it has to be.
fn csv_line(fields: &[&str]) -> String {
    let field = |text: &&str| {
        if text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ') {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.to_string()
        }
    };
    fields.iter().map(field).collect::<Vec<_>>().join(",")
}

impl Report {
    pub fn new(format: Format, with_text: bool) -> Report {
        Report { format, with_text, matches: Vec::new(), failures: Vec::new() }
    }

    /// What is printed before the first match
    pub fn start(&self) {
        if self.format == Format::Csv {
            println!("{}", if self.with_text { "file,keyword,text" } else { "file,keyword" });
        }
    }

    /// A keyword that was found in the text of an image
    pub fn found(&mut self, file: &Path, keyword: &str, text: &str) {
        let file = file.display().to_string();
        let text = text.trim();
        match self.format {
            Format::Text => {
                println!("[+] Match found:\n keyword: {keyword}\n file: {file}\n");
                if self.with_text {
                    println!("********** START TEXT **********\n\n{text}\n\n********** END TEXT **********\n\n");
                }
            }
            Format::Csv if self.with_text => println!("{}", csv_line(&[&file, keyword, text])),
            Format::Csv => println!("{}", csv_line(&[&file, keyword])),
            Format::Json => self.matches.push(Match {
                file,
                keyword: keyword.to_string(),
                text: self.with_text.then(|| text.to_string()),
            }),
        }
    }

    /// An image that could not be read
    pub fn failed(&mut self, file: &Path, reason: &str) {
        match self.format {
            // Among the matches, as the Python script does
            Format::Text => println!("[*] OCR Error on file: {} ({reason})", file.display()),
            // Beside them, so that every line of the output is a match
            Format::Csv => eprintln!("[!] OCR Error on file: {} ({reason})", file.display()),
            Format::Json => self.failures.push((file.display().to_string(), reason.to_string())),
        }
    }

    /// What is printed after the last image, of which there were `images`
    pub fn finish(&self, images: usize) {
        if self.format == Format::Json {
            println!("{}", self.json(images));
        }
    }

    fn json(&self, images: usize) -> String {
        let list = |items: Vec<String>| {
            if items.is_empty() {
                "[]".to_string()
            } else {
                format!("[\n    {}\n  ]", items.join(",\n    "))
            }
        };
        let matches = self.matches.iter().map(|found| {
            let text = found.text.as_ref().map(|text| format!(", \"text\": {}", json_string(text)));
            format!(
                "{{\"file\": {}, \"keyword\": {}{}}}",
                json_string(&found.file),
                json_string(&found.keyword),
                text.unwrap_or_default()
            )
        });
        let failures = self
            .failures
            .iter()
            .map(|(file, reason)| format!("{{\"file\": {}, \"reason\": {}}}", json_string(file), json_string(reason)));
        format!(
            "{{\n  \"images\": {images},\n  \"matches\": {},\n  \"errors\": {}\n}}",
            list(matches.collect()),
            list(failures.collect())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_fields_are_quoted_if_they_have_to_be() {
        assert_eq!(csv_line(&["a/b.png", "secret"]), "a/b.png,secret");
        assert_eq!(
            csv_line(&["a,b.png", "say \"x\"", "one\ntwo", " x", ""]),
            "\"a,b.png\",\"say \"\"x\"\"\",\"one\ntwo\",\" x\","
        );
    }

    #[test]
    fn json_is_one_document() {
        let mut report = Report::new(Format::Json, true);
        assert_eq!(report.json(0), "{\n  \"images\": 0,\n  \"matches\": [],\n  \"errors\": []\n}");
        report.found(Path::new("a\\b \"c\".png"), "re:\\d+", " one\ttwo\r\nthree\u{1} \u{e9} ");
        report.found(Path::new("d.png"), "secret", "");
        report.failed(Path::new("e.png"), "not an image");
        assert_eq!(
            report.json(3),
            concat!(
                "{\n  \"images\": 3,\n  \"matches\": [\n",
                "    {\"file\": \"a\\\\b \\\"c\\\".png\", \"keyword\": \"re:\\\\d+\", ",
                "\"text\": \"one\\ttwo\\r\\nthree\\u0001 \u{e9}\"},\n",
                "    {\"file\": \"d.png\", \"keyword\": \"secret\", \"text\": \"\"}\n  ],\n",
                "  \"errors\": [\n    {\"file\": \"e.png\", \"reason\": \"not an image\"}\n  ]\n}"
            )
        );
        let mut report = Report::new(Format::Json, false);
        report.found(Path::new("d.png"), "secret", "text");
        assert!(report.json(1).contains("{\"file\": \"d.png\", \"keyword\": \"secret\"}"));
    }
}
