//! Prints what was found: as text for people, or as JSON or CSV for other programs.

use std::path::Path;

use clap::ValueEnum;

use crate::keywords::Found;

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum Format {
    /// For reading, in the form that the Python script prints
    Text,
    /// One JSON document, printed when all images are read
    Json,
    /// One line for each match, after a line with the column names
    Csv,
}

/// What is known of a match, as names and values in the order in which they are printed
type Match = Vec<(&'static str, String)>;

pub struct Report {
    format: Format,
    with_text: bool,
    /// Whether terms are also found with mistakes, and so what the text has in their place is printed
    with_written: bool,
    /// Whether the details of the image files are printed
    with_details: bool,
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
    pub fn new(format: Format, with_text: bool, with_written: bool, with_details: bool) -> Report {
        Report { format, with_text, with_written, with_details, matches: Vec::new(), failures: Vec::new() }
    }

    /// What is printed before the first match
    pub fn start(&self) {
        if self.format == Format::Csv {
            let mut names = vec!["file", "keyword"];
            names.extend(self.with_written.then_some("written"));
            names.extend(crate::details::NAMES.iter().filter(|_| self.with_details));
            names.extend(self.with_text.then_some("text"));
            println!("{}", csv_line(&names));
        }
    }

    /// A keyword that was found in the text of an image
    pub fn found(&mut self, file: &Path, keyword: &Found, text: &str, details: &[(&'static str, String)]) {
        let file = file.display().to_string();
        let text = text.trim();
        let written = keyword.written.as_deref().unwrap_or_default();
        if self.format == Format::Text {
            // In the form of the Python script, with one more line for a term that is written differently
            // and for each detail that the image has
            let mut more = if written.is_empty() { String::new() } else { format!(" written: {written}\n") };
            for (name, value) in details.iter().filter(|(_, value)| !value.is_empty()) {
                more.push_str(&format!(" {name}: {value}\n"));
            }
            println!("[+] Match found:\n keyword: {}\n file: {file}\n{more}", keyword.keyword);
            if self.with_text {
                println!("********** START TEXT **********\n\n{text}\n\n********** END TEXT **********\n\n");
            }
            return;
        }
        let mut found: Match = vec![("file", file), ("keyword", keyword.keyword.to_string())];
        if self.with_written {
            found.push(("written", written.to_string()));
        }
        if self.with_details {
            found.extend(details.iter().cloned());
        }
        if self.with_text {
            found.push(("text", text.to_string()));
        }
        if self.format == Format::Csv {
            println!("{}", csv_line(&found.iter().map(|(_, value)| value.as_str()).collect::<Vec<_>>()));
        } else {
            self.matches.push(found);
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
            let values = found.iter().map(|(name, value)| format!("\"{name}\": {}", json_string(value)));
            format!("{{{}}}", values.collect::<Vec<_>>().join(", "))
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
        let exact = |keyword: &'static str| Found { keyword, written: None };
        let mut report = Report::new(Format::Json, true, false, false);
        assert_eq!(report.json(0), "{\n  \"images\": 0,\n  \"matches\": [],\n  \"errors\": []\n}");
        report.found(Path::new("a\\b \"c\".png"), &exact("re:\\d+"), " one\ttwo\r\nthree\u{1} \u{e9} ", &[]);
        report.found(Path::new("d.png"), &exact("secret"), "", &[]);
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
        let mut report = Report::new(Format::Json, false, false, false);
        report.found(Path::new("d.png"), &exact("secret"), "text", &[]);
        assert!(report.json(1).contains("{\"file\": \"d.png\", \"keyword\": \"secret\"}"));

        // With what the text has in the place of a term
        let mut report = Report::new(Format::Json, false, true, false);
        report.found(Path::new("d.png"), &exact("secret"), "text", &[]);
        report.found(Path::new("d.png"), &Found { keyword: "password", written: Some("passw0rd".into()) }, "text", &[]);
        let printed = report.json(1);
        assert!(printed.contains("{\"file\": \"d.png\", \"keyword\": \"secret\", \"written\": \"\"}"), "{printed}");
        assert!(printed.contains("\"keyword\": \"password\", \"written\": \"passw0rd\"}"), "{printed}");
    }
}
