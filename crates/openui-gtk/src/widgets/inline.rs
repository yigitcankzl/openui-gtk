//! Inline Markdown for `Text`, `ListItem` and `Quote`: `**bold**`/`__bold__`, `*italic*`/
//! `_italic_`, `~~strike~~`, `` `code` `` and `[text](https://...)`, the same tokens and
//! precedence as upstream's `inline()` (`components/Markdown/markdownBlocks.tsx`).
//!
//! The output is Pango markup in which **every** piece of model text is escaped with
//! `g_markup_escape_text`; only the tags this module writes are markup. A link becomes
//! `<a href>` only for an absolute http(s) URL ([`super::style::web_url`]); anything else
//! shows its label as plain text.

use gtk::glib;

/// Escaped Pango markup plus whether it contains a link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Markup {
    pub text: String,
    pub has_links: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Code,
    Bold,
    Strike,
    Italic,
    Link,
}

/// `[^c\n]+` followed by `close`, starting at `from`; returns the end of the run.
fn run_until(s: &[u8], from: usize, excluded: u8, close: &[u8]) -> Option<usize> {
    let mut j = from;
    while j < s.len() && s[j] != excluded && s[j] != b'\n' {
        j += 1;
    }
    (j > from && s[j..].starts_with(close)).then_some(j)
}

/// The token starting at `i`, tried in upstream's alternation order; returns its end.
fn token_at(s: &[u8], i: usize) -> Option<(Token, usize)> {
    match s[i] {
        b'`' => {
            if let Some(j) = run_until(s, i + 1, b'`', b"`") {
                return Some((Token::Code, j + 1));
            }
        }
        b'*' | b'_' => {
            let c = s[i];
            if s.get(i + 1) == Some(&c)
                && let Some(j) = run_until(s, i + 2, c, &[c, c])
            {
                return Some((Token::Bold, j + 2));
            }
        }
        b'~' => {
            if s.get(i + 1) == Some(&b'~')
                && let Some(j) = run_until(s, i + 2, b'~', b"~~")
            {
                return Some((Token::Strike, j + 2));
            }
        }
        b'[' => {
            if let Some(j) = run_until(s, i + 1, b']', b"](") {
                let mut k = j + 2;
                while k < s.len() && s[k] != b')' && !s[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k > j + 2 && s.get(k) == Some(&b')') {
                    return Some((Token::Link, k + 1));
                }
            }
        }
        _ => {}
    }
    // Italic: `*` / `_`, a first character that is neither the marker nor whitespace.
    if matches!(s[i], b'*' | b'_') {
        let c = s[i];
        if let Some(&first) = s.get(i + 1)
            && first != c
            && !first.is_ascii_whitespace()
            && first != b'\n'
        {
            let mut j = i + 1;
            while j < s.len() && s[j] != c && s[j] != b'\n' {
                j += 1;
            }
            if j < s.len() && s[j] == c {
                return Some((Token::Italic, j + 1));
            }
        }
    }
    None
}

fn escape(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

fn render(src: &str, out: &mut Markup) {
    let bytes = src.as_bytes();
    let mut plain_from = 0;
    let mut i = 0;
    while i < bytes.len() {
        let Some((tok, end)) = token_at(bytes, i) else {
            i += 1;
            continue;
        };
        out.text.push_str(&escape(&src[plain_from..i]));
        let token = &src[i..end];
        match tok {
            Token::Code => {
                out.text.push_str("<span font_family=\"monospace\" bgcolor=\"#808080\" bgalpha=\"18%\">");
                out.text.push_str(&escape(&token[1..token.len() - 1]));
                out.text.push_str("</span>");
            }
            Token::Bold => {
                out.text.push_str("<b>");
                render(&token[2..token.len() - 2], out);
                out.text.push_str("</b>");
            }
            Token::Strike => {
                out.text.push_str("<s>");
                render(&token[2..token.len() - 2], out);
                out.text.push_str("</s>");
            }
            Token::Italic => {
                out.text.push_str("<i>");
                render(&token[1..token.len() - 1], out);
                out.text.push_str("</i>");
            }
            Token::Link => {
                let close = token.find("](").expect("link token");
                let label = &token[1..close];
                match super::style::web_url(&token[close + 2..token.len() - 1]) {
                    Some(url) => {
                        out.has_links = true;
                        out.text.push_str(&format!("<a href=\"{}\">", escape(&url)));
                        render(label, out);
                        out.text.push_str("</a>");
                    }
                    None => render(label, out),
                }
            }
        }
        i = end;
        plain_from = end;
    }
    out.text.push_str(&escape(&src[plain_from..]));
}

/// Converts model text with inline Markdown into escaped Pango markup.
pub(crate) fn to_markup(src: &str) -> Markup {
    let mut out = Markup::default();
    render(src, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> String {
        to_markup(s).text
    }

    #[test]
    fn plain_text_and_markup_are_escaped() {
        assert_eq!(m("a < b & c > d"), "a &lt; b &amp; c &gt; d");
        assert_eq!(m("<b>not bold</b>"), "&lt;b&gt;not bold&lt;/b&gt;");
        assert_eq!(m("<span foreground=\"red\">x</span>"), "&lt;span foreground=&quot;red&quot;&gt;x&lt;/span&gt;");
    }

    #[test]
    fn inline_tokens_follow_upstream() {
        assert_eq!(m("**bold** and *it* and _it_ and __b__"), "<b>bold</b> and <i>it</i> and <i>it</i> and <b>b</b>");
        assert_eq!(m("~~gone~~"), "<s>gone</s>");
        assert!(m("use `a<b>`").contains(">a&lt;b&gt;</span>"));
        assert_eq!(m("**bold _nested_ x**"), "<b>bold <i>nested</i> x</b>");
        // Upstream's bold cannot contain `*`, so this is italic from the second star.
        assert_eq!(m("**bold *nested* x**"), "*<i>bold </i>nested* x**");
        // Not tokens: a lone star, a star before a space, an unclosed run.
        assert_eq!(m("2 * 3 = 6"), "2 * 3 = 6");
        assert_eq!(m("* not italic*"), "* not italic*");
        assert_eq!(m("**open"), "**open");
    }

    #[test]
    fn links_only_for_web_urls() {
        let ok = to_markup("see [docs](https://example.com/a?b=1&c=2)");
        assert!(ok.has_links);
        assert_eq!(ok.text, "see <a href=\"https://example.com/a?b=1&amp;c=2\">docs</a>");
        let bad = to_markup("[click](javascript:alert(1))");
        assert!(!bad.has_links);
        assert!(!bad.text.contains("<a"), "{}", bad.text);
        let quote = to_markup("[x](https://e.com/\"onmouseover=\")");
        assert!(!quote.text.contains("href=\"https://e.com/\"o"), "{}", quote.text);
    }

    #[test]
    fn markup_always_parses() {
        for s in ["**a*b**", "[a](https://x.y)**", "`", "_*_*", "<<&&>>", "**[l](https://x.y)**", "ü **ö** 😀 *ç*"]
        {
            let t = m(s);
            // GtkLabel handles `<a>` itself before Pango sees the markup.
            let pango_only = t.replace("</a>", "");
            let pango_only = match pango_only.find("<a href=") {
                Some(i) => {
                    let end = pango_only[i..].find('>').map_or(pango_only.len(), |e| i + e + 1);
                    format!("{}{}", &pango_only[..i], &pango_only[end..])
                }
                None => pango_only,
            };
            assert!(gtk::pango::parse_markup(&pango_only, '\0').is_ok(), "{s:?} -> {t:?}");
        }
    }
}
