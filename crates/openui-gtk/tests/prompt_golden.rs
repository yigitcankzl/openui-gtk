//! Compares the Rust system prompt generator byte for byte with upstream
//! `generateSystemPrompt({ library, promptOptions })` (`@openuidev/lang-core` 1.3.0). The goldens in
//! `tests/fixtures/local/prompts/<library>/` were written by `scripts/gen-prompt-goldens.mjs`: each
//! `<name>.options.json` is the exact `promptOptions` passed to JavaScript and `<name>.prompt.txt` the
//! returned string. No GTK display is needed.

use std::path::{Path, PathBuf};

use openui_gtk::Library;
use openui_gtk::prompt::{PromptOptions, generate_system_prompt};
use serde_json::Value;

/// Golden folder -> LibrarySpec JSON it was generated from (paths relative to the repo root).
const LIBRARIES: &[(&str, &str)] = &[
    ("intelligent-ui", "specs/intelligent-ui/library.json"),
    ("openui-default", "specs/openui-default/library.json"),
    ("conformance-1.0", "tests/fixtures/upstream/1.0/library.json"),
    ("synthetic", "tests/fixtures/local/prompts/synthetic/library.json"),
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

/// A readable description of the first byte where `actual` leaves `expected`.
fn first_difference(expected: &str, actual: &str) -> String {
    let at = expected.bytes().zip(actual.bytes()).position(|(a, b)| a != b).unwrap_or(expected.len().min(actual.len()));
    let line = expected[..at.min(expected.len())].matches('\n').count() + 1;
    let context = |text: &str| -> String {
        let mut start = at.saturating_sub(120).min(text.len());
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (at + 120).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        text[start..end].to_owned()
    };
    format!(
        "first difference at byte {at} (line {line}); expected {} bytes, got {}\n--- expected ---\n{}\n--- actual ---\n{}",
        expected.len(),
        actual.len(),
        context(expected),
        context(actual)
    )
}

#[test]
fn prompts_match_upstream_goldens_byte_for_byte() {
    let root = repo_root();
    let mut checked = 0;
    let mut failures = Vec::new();
    for (folder, library_path) in LIBRARIES {
        let spec = read_json(&root.join(library_path));
        let dir = root.join("tests/fixtures/local/prompts").join(folder);
        let mut option_files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|p| p.to_string_lossy().ends_with(".options.json"))
            .collect();
        option_files.sort();
        assert!(option_files.len() >= 7, "{folder}: expected at least 7 option sets, found {}", option_files.len());

        for options_path in option_files {
            let name = options_path.file_name().unwrap().to_string_lossy().trim_end_matches(".options.json").to_owned();
            let expected_path = dir.join(format!("{name}.prompt.txt"));
            let expected = std::fs::read_to_string(&expected_path)
                .unwrap_or_else(|e| panic!("read {}: {e}", expected_path.display()));
            let options = PromptOptions::from_json(&read_json(&options_path));

            let actual = generate_system_prompt(&spec, &options);
            let again = generate_system_prompt(&spec, &options);
            assert_eq!(actual, again, "{folder}/{name}: two calls gave different prompts");

            if actual == expected {
                checked += 1;
            } else {
                failures.push(format!("{folder}/{name}: {}", first_difference(&expected, &actual)));
            }
        }
    }
    assert!(failures.is_empty(), "{} prompt golden(s) differ:\n\n{}", failures.len(), failures.join("\n\n"));
    assert!(checked >= 32, "only {checked} goldens checked");
}

#[test]
fn library_system_prompt_is_the_same_generator() {
    let library = Library::intelligent_ui_spec_only();
    let dir = repo_root().join("tests/fixtures/local/prompts/intelligent-ui");
    let options = PromptOptions::from_json(&read_json(&dir.join("07-everything.options.json")));
    let expected = std::fs::read_to_string(dir.join("07-everything.prompt.txt")).expect("golden");
    assert_eq!(library.system_prompt(&options), expected);
    assert_eq!(
        library.system_prompt(&PromptOptions::default()),
        generate_system_prompt(library.spec(), &PromptOptions::default())
    );
}

#[test]
fn options_json_round_trips_through_the_rust_api() {
    // Every golden options file except the edge-case one (which has explicit empty lists, a form
    // the Rust options leave out) maps to `PromptOptions` and back to the same JSON object.
    let dir = repo_root().join("tests/fixtures/local/prompts/intelligent-ui");
    for entry in std::fs::read_dir(&dir).expect("golden dir") {
        let path = entry.expect("directory entry").path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        if !file.ends_with(".options.json") || file.starts_with("10-") {
            continue;
        }
        let json = read_json(&path);
        // serde_json object equality ignores key order.
        assert_eq!(PromptOptions::from_json(&json).to_json(), json, "{file}");
    }
}
