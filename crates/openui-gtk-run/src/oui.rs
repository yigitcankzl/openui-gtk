//! The `.oui` program file: plain OpenUI Lang text, optionally preceded by a provenance header.
//!
//! ```text
//! # openui-gtk program v1
//! # title: Inventory: Restock board
//! # generated-by: openui-gtk-demo 0.1.0 (Workbench)
//! # source: recording inventory-restock (authored fixture, not model output)
//! # date: 2026-12-11
//! # tools: list_items (query), stock_summary (query), restock_item (mutation)
//!
//! root = Col([header, filters, body], 4)
//! ...
//! ```
//!
//! The header is optional and made only of `#` comment lines, which OpenUI Lang itself ignores,
//! so a `.oui` file is a valid program as it stands (any OpenUI renderer can read it). The
//! header ends at the first line that is not a comment; one blank separator line after it is
//! not part of the program. Header values are single lines (line breaks become spaces).

/// The first header line (followed by ` v<version>`).
pub const MAGIC: &str = "# openui-gtk program";
/// The header format version this crate writes.
pub const VERSION: u32 = 1;
/// The file extension.
pub const EXTENSION: &str = "oui";

/// Provenance of an exported program. Every field is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// A human title (the recording title or the prompt's first line).
    pub title: Option<String>,
    /// The program that wrote the file, e.g. `openui-gtk-demo 0.1.0 (Workbench)`.
    pub generated_by: Option<String>,
    /// Where the program came from: `recording <id> (<provenance>)` or `live (model <id>)`.
    pub source: Option<String>,
    /// `YYYY-MM-DD` (UTC).
    pub date: Option<String>,
    /// The host tools the program calls, as `name (query)` / `name (mutation)`.
    pub tools: Vec<String>,
    /// Header keys this version does not know, kept in order.
    pub extra: Vec<(String, String)>,
}

fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

impl Header {
    /// The header lines, each ending with `\n`, followed by one blank line.
    pub fn render(&self) -> String {
        let mut out = format!("{MAGIC} v{VERSION}\n");
        let mut line = |key: &str, value: &str| {
            out.push_str(&format!("# {key}: {}\n", one_line(value)));
        };
        if let Some(v) = &self.title {
            line("title", v);
        }
        if let Some(v) = &self.generated_by {
            line("generated-by", v);
        }
        if let Some(v) = &self.source {
            line("source", v);
        }
        if let Some(v) = &self.date {
            line("date", v);
        }
        if !self.tools.is_empty() {
            let tools: Vec<String> = self.tools.iter().map(|t| one_line(t).replace(',', ";")).collect();
            line("tools", &tools.join(", "));
        }
        for (k, v) in &self.extra {
            let key: String = one_line(k).chars().filter(|c| *c != ':').collect();
            line(&key, v);
        }
        out.push('\n');
        out
    }
}

/// A `.oui` file's text: the header (when given) and the program, unchanged.
pub fn write(program: &str, header: Option<&Header>) -> String {
    match header {
        Some(h) => h.render() + program,
        None => program.to_string(),
    }
}

/// A parsed `.oui` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OuiFile {
    pub header: Option<Header>,
    /// The program text (everything after the header and its blank separator line).
    pub program: String,
}

/// Reads a `.oui` file's text. Text without the header is taken as a program as it stands
/// (a plain `.openui` or `.txt` export works too). Never fails.
pub fn parse(text: &str) -> OuiFile {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.split('\n').next().unwrap_or("").trim_end_matches('\r');
    if !first.starts_with(MAGIC) {
        return OuiFile { header: None, program: text.to_string() };
    }
    let mut header = Header::default();
    let mut rest = text;
    let mut first_line = true;
    loop {
        let (line, tail, terminated) = match rest.split_once('\n') {
            Some((l, t)) => (l, t, true),
            None => (rest, "", false),
        };
        let line_trimmed = line.trim_end_matches('\r');
        if !line_trimmed.starts_with('#') {
            if line_trimmed.is_empty() && terminated {
                rest = tail; // the blank separator line
            }
            break;
        }
        rest = tail;
        if first_line {
            first_line = false;
        } else if let Some((key, value)) = line_trimmed.trim_start_matches('#').split_once(':') {
            let (key, value) = (key.trim(), value.trim().to_string());
            match key {
                "title" => header.title = Some(value),
                "generated-by" => header.generated_by = Some(value),
                "source" => header.source = Some(value),
                "date" => header.date = Some(value),
                "tools" => {
                    header.tools =
                        value.split(", ").map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect()
                }
                _ => header.extra.push((key.to_string(), value)),
            }
        }
        if rest.is_empty() {
            break;
        }
    }
    OuiFile { header: Some(header), program: rest.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Header {
        Header {
            title: Some("Restock\nboard".into()),
            generated_by: Some("openui-gtk-demo 0.1.0 (Workbench)".into()),
            source: Some("recording inventory-restock (authored fixture, not model output)".into()),
            date: Some("2026-12-11".into()),
            tools: vec!["list_items (query)".into(), "restock_item (mutation)".into()],
            extra: vec![],
        }
    }

    #[test]
    fn round_trips_header_and_program_byte_for_byte() {
        for program in [
            "root = Text(\"hi\")\n",
            "root = Text(\"hi\")",
            "",
            "\n\nroot = Text(\"blank lines first\")\n",
            "# a comment of the program itself\nroot = Text(\"#not a comment\")\r\n",
        ] {
            let text = write(program, Some(&header()));
            let parsed = parse(&text);
            assert_eq!(parsed.program, program, "program survives: {text:?}");
            let h = parsed.header.expect("header");
            assert_eq!(h.title.as_deref(), Some("Restock board"), "line breaks become spaces");
            assert_eq!(h.tools, header().tools);
            assert_eq!(h.date.as_deref(), Some("2026-12-11"));
            // Without a header, the text is the program.
            assert_eq!(parse(program).program, program);
            assert_eq!(parse(program).header, None);
        }
    }

    #[test]
    fn header_is_comments_only() {
        let text = write("root = Text(\"x\")\n", Some(&header()));
        assert!(text.lines().take_while(|l| !l.is_empty()).all(|l| l.starts_with('#')));
        assert!(text.starts_with("# openui-gtk program v1\n"));
    }
}
