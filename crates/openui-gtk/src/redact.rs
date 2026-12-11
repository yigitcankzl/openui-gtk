//! Secret redaction for text that may end up in logs, inspectors or recordings.
//!
//! The SDK itself never reads API keys, never logs and has no network client. Text it hands
//! out for display or logging ([`crate::OpenUiView::diagnostics`]) can still echo model output
//! or tool messages, so it passes through [`redact_secrets`]: well-known key formats, bearer
//! tokens, `key=value` credentials, JWTs, private key blocks and every value registered with
//! [`register_secret`] become `[REDACTED]`. Hosts can use the same function on their own logs.

use std::borrow::Cow;
use std::sync::{Mutex, OnceLock};

use regex::Regex;

/// The replacement text.
pub const REDACTED: &str = "[REDACTED]";

fn patterns() -> &'static [Regex] {
    static P: OnceLock<Vec<Regex>> = OnceLock::new();
    P.get_or_init(|| {
        [
            // Private key blocks (PEM).
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
            // Provider key formats: OpenAI/Anthropic `sk-`, AWS access keys, GitHub, Slack,
            // Google API keys, Hugging Face.
            r"\bsk-[A-Za-z0-9_\-]{16,}",
            r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
            r"\bgh[pousr]_[A-Za-z0-9]{20,}",
            r"\bgithub_pat_[A-Za-z0-9_]{20,}",
            r"\bxox[abprs]-[A-Za-z0-9\-]{10,}",
            r"\bAIza[0-9A-Za-z_\-]{35}",
            r"\bhf_[A-Za-z0-9]{20,}",
            // JSON Web Tokens.
            r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
            // Bearer / Basic credentials.
            r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9._~+/=\-]{12,}",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("valid redaction pattern"))
        .collect()
    })
}

/// `name = value` / `"name": "value"` credentials: the value is replaced, the name kept.
fn assignment() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| {
        Regex::new(
            r#"(?i)((?:api[_\-]?key|apikey|secret|token|password|passwd|authorization|access[_\-]?key|private[_\-]?key|client[_\-]?secret)["']?\s*[:=]\s*["']?)([^\s"',;}&]{4,})"#,
        )
        .expect("valid assignment pattern")
    })
}

fn registered() -> &'static Mutex<Vec<String>> {
    static S: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

/// Adds an exact value (an API key the host loaded from the environment or a secret store)
/// that [`redact_secrets`] always removes, in every view of the process. Values shorter than
/// 4 characters are ignored (they would redact ordinary words).
pub fn register_secret(value: &str) {
    let value = value.trim();
    if value.chars().count() < 4 {
        return;
    }
    let mut s = registered().lock().unwrap_or_else(|e| e.into_inner());
    if !s.iter().any(|v| v == value) {
        s.push(value.to_string());
        // Longest first, so a secret containing another is removed whole.
        s.sort_by_key(|v| std::cmp::Reverse(v.len()));
    }
}

/// `text` with secrets replaced by [`REDACTED`]; borrowed when nothing matched.
pub fn redact_secrets(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    {
        let secrets = registered().lock().unwrap_or_else(|e| e.into_inner());
        for s in secrets.iter() {
            if out.contains(s.as_str()) {
                out = Cow::Owned(out.replace(s.as_str(), REDACTED));
            }
        }
    }
    for re in patterns() {
        if re.is_match(&out) {
            out = Cow::Owned(re.replace_all(&out, REDACTED).into_owned());
        }
    }
    let re = assignment();
    if re.is_match(&out) {
        out = Cow::Owned(re.replace_all(&out, format!("${{1}}{REDACTED}")).into_owned());
    }
    out
}

/// A diagnostic with its message redacted.
pub(crate) fn redact_diagnostic(mut d: crate::Diagnostic) -> crate::Diagnostic {
    if let Cow::Owned(m) = redact_secrets(&d.message) {
        d.message = m;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_formats_are_redacted() {
        let cases = [
            "key sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWx failed",
            "AKIAIOSFODNN7EXAMPLE in use",
            "token ghp_0123456789abcdefghijABCDEFGHIJ",
            "Authorization: Bearer abcdefghijklmnop.qrstuv",
            "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----",
            "AIzaSyA-1234567890abcdefghijklmnopqrstu",
        ];
        for c in cases {
            let r = redact_secrets(c);
            assert!(r.contains(REDACTED), "{c} -> {r}");
        }
        assert_eq!(redact_secrets("api_key=hunter2hunter2 ok"), "api_key=[REDACTED] ok");
        assert_eq!(redact_secrets(r#"{"password": "letmein!"}"#), r#"{"password": "[REDACTED]"}"#);
    }

    #[test]
    fn ordinary_text_is_untouched_and_borrowed() {
        let t = "The program called `list_items`, which the host did not register.";
        assert!(matches!(redact_secrets(t), Cow::Borrowed(_)));
        assert_eq!(redact_secrets("A token of thanks"), "A token of thanks");
    }

    #[test]
    fn registered_values_are_redacted() {
        register_secret("my-very-private-value-42");
        register_secret("ab"); // too short: ignored
        assert_eq!(redact_secrets("x my-very-private-value-42 y ab"), "x [REDACTED] y ab");
    }
}
