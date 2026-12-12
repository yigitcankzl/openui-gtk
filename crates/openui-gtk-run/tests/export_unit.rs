//! Export formats without GTK: tool discovery on every recording, `.oui` round trips, and the
//! Rust app generator's escaping checked by `rustc` itself (a probe program prints the literals
//! back and must reproduce the input byte for byte).

use std::path::{Path, PathBuf};
use std::process::Command;

use openui_gtk::{ToolKind, program_tools};
use openui_gtk_run::app::{self, AppOptions, SdkDependency, rust_string_literal};
use openui_gtk_run::oui;
use serde_json::{Value, json};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// (id, declared tools, final program text) of every recording in `recordings/`.
fn recordings() -> Vec<(String, Vec<String>, String)> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(repo().join("recordings"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
            let text: String = v["chunks"].as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap()).collect();
            let tools = v["tools"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect();
            (v["id"].as_str().unwrap().to_string(), tools, text)
        })
        .collect()
}

/// A program that tries every escaping trap: quotes, backslashes, `"#` and `"###` sequences,
/// non-ASCII, tool names and keys that are not identifiers or are Rust keywords.
pub const ADVERSARIAL: &str = r####"root = Col([Title("Quotes \" and \\ backslash, \"# and \"### and ünïcödé ✓ 🚀"), Text(q.note), Button("Delete all", Action([@Run(m)]))])
$x = "it's \"quoted\""
q = Query("weird \"tool\"#\\name", {type: "a", self: 1, "1st": true, "ünï key": null, match: $x}, {note: "r#\"raw\"# and \"##"})
m = Mutation("delete-all.items", {match: $x, fn: 2})
"####;

#[test]
fn tool_discovery_on_every_recording() {
    let recs = recordings();
    assert_eq!(recs.len(), 11, "the eleven recordings");
    for (id, declared, program) in &recs {
        let tools = program_tools(program);
        assert!(!tools.is_empty(), "{id}: calls tools");
        for t in &tools {
            assert!(declared.contains(&t.name), "{id}: {} is one of the recording's tools {declared:?}", t.name);
            assert!(!t.statements.is_empty());
            if t.kind == ToolKind::Query {
                assert!(t.defaults.is_some(), "{id}: query {} declares literal defaults", t.name);
            }
        }
    }
    let restock = &recs.iter().find(|r| r.0 == "inventory-restock").unwrap().2;
    let tools = program_tools(restock);
    let names: Vec<(&str, ToolKind)> = tools.iter().map(|t| (t.name.as_str(), t.kind)).collect();
    assert_eq!(
        names,
        [("list_items", ToolKind::Query), ("restock_item", ToolKind::Mutation), ("stock_summary", ToolKind::Query)]
    );
    let restock_args: Vec<(&str, Option<Value>)> =
        tools[1].args.iter().map(|a| (a.key.as_str(), a.sample.clone())).collect();
    assert_eq!(restock_args, [("sku", Some(json!(""))), ("quantity", Some(json!(25))), ("note", Some(json!("")))]);
    let triage = &recs.iter().find(|r| r.0 == "triage-board").unwrap().2;
    let close = program_tools(triage).into_iter().find(|t| t.name == "close_issue").unwrap();
    assert_eq!(close.kind, ToolKind::Mutation);
    assert_eq!(close.args.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["id", "reason"]);
    assert!(app::is_destructive_name("close_issue") && app::is_destructive_name("discontinue_item"));
}

#[test]
fn oui_round_trip_on_every_recording() {
    for (id, _, program) in recordings() {
        let header = oui::Header {
            title: Some(format!("Recording {id}")),
            generated_by: Some(openui_gtk_run::generated_by("export_unit", "test")),
            source: Some(format!("recording {id} (authored fixture, not model output)")),
            date: Some("2026-12-11".into()),
            tools: openui_gtk_run::tool_list(&program),
            extra: vec![],
        };
        let text = oui::write(&program, Some(&header));
        let parsed = oui::parse(&text);
        assert_eq!(parsed.program, program, "{id}: program survives byte for byte");
        assert_eq!(parsed.header.as_ref(), Some(&header), "{id}: header survives");
        // The header is comments only: the file is the same program to the parser.
        assert_eq!(program_tools(&text), program_tools(&program), "{id}");
    }
}

#[test]
fn adversarial_program_discovery() {
    let tools = program_tools(ADVERSARIAL);
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["weird \"tool\"#\\name", "delete-all.items"]);
    let keys: Vec<&str> = tools[0].args.iter().map(|a| a.key.as_str()).collect();
    assert_eq!(keys, ["type", "self", "1st", "ünï key", "match"]);
    assert_eq!(tools[0].args[4].sample, Some(json!("it's \"quoted\"")));
    assert_eq!(tools[0].defaults, Some(json!({"note": "r#\"raw\"# and \"##"})));
}

/// Compiles a probe with `rustc` that prints each literal and compares the output.
#[test]
fn string_literals_survive_rustc() {
    let samples: Vec<String> = vec![
        String::new(),
        "plain".into(),
        "quote \" inside".into(),
        "backslash \\ and \\n not a newline".into(),
        "raw-string breakers: \"# \"## \"### \"####".into(),
        "unicode: ünïcödé ✓ 🚀 中文 \u{200b} \u{2028}".into(),
        "multi\nline\n\ttabbed\n".into(),
        "carriage\r\nreturn and \u{0} nul and \u{7f} del".into(),
        "/* not a comment */ // nor this".into(),
        "#\"#\"##\"".into(),
        ADVERSARIAL.into(),
    ];
    let dir = std::env::temp_dir().join(format!("openui-literal-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut src = String::from("fn main() {\n    let all: &[&str] = &[\n");
    for s in &samples {
        src.push_str(&format!("        {},\n", rust_string_literal(s)));
    }
    src.push_str("    ];\n    for s in all {\n        print!(\"{}\\u{1}\", s);\n    }\n}\n");
    let probe = dir.join("probe.rs");
    std::fs::write(&probe, &src).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = Command::new(&rustc)
        .args(["--edition", "2024", "-o"])
        .arg(dir.join("probe"))
        .arg(&probe)
        .output()
        .expect("rustc runs");
    assert!(out.status.success(), "probe compiles: {}", String::from_utf8_lossy(&out.stderr));
    let run = Command::new(dir.join("probe")).output().unwrap();
    let printed = String::from_utf8(run.stdout).unwrap();
    let back: Vec<&str> = printed.split('\u{1}').collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(back.len(), samples.len() + 1);
    for (s, b) in samples.iter().zip(&back) {
        assert_eq!(s, b, "literal {} decodes to the input", rust_string_literal(s));
    }
}

#[test]
fn generated_sources_embed_model_text_only_as_literals() {
    let title = "Title \"#\" with \\ and ✓";
    let options = AppOptions {
        name: "Weird App!".into(),
        title: title.into(),
        sdk: SdkDependency::Path(PathBuf::from("/opt/open \"ui\"\\gtk")),
        header: None,
    };
    let files = app::generate(ADVERSARIAL, &options);
    let get = |p: &str| files.iter().find(|f| f.path == p).unwrap().contents.clone();
    let main = get("src/main.rs");
    let tools = get("src/tools.rs");
    let cargo = get("Cargo.toml");
    assert!(main.contains(&format!("const PROGRAM: &str = {};", rust_string_literal(ADVERSARIAL))));
    assert!(main.contains(&format!("const TITLE: &str = {};", rust_string_literal(title))));
    assert!(cargo.contains("name = \"weird-app\""));
    assert!(cargo.contains(r#"path = "/opt/open \"ui\"\\gtk""#), "TOML-escaped path: {cargo}");
    // Tool names reach the code as literals; identifiers are rebuilt from [a-z0-9_].
    assert!(tools.contains(&rust_string_literal("weird \"tool\"#\\name")));
    assert!(tools.contains("fn weird_tool_name(args: WeirdToolNameArgs)"));
    assert!(tools.contains("pub type_: String,") && tools.contains("pub self_: f64,"));
    assert!(tools.contains("pub n_1st: bool,") && tools.contains("pub n_key: Value,"));
    assert!(tools.contains("pub match_: String,"));
    // A destructive-looking mutation asks first; queries are query-only.
    assert!(tools.contains("sync_tool(|call| delete_all_items(DeleteAllItemsArgs::from_json(&call.args))),\n        ToolOptions::default().destructive(),"));
    assert!(tools.contains("ToolOptions::default().queries_only()"));
    // No todo!() / unimplemented!(): stubs answer with documented placeholders.
    assert!(!tools.contains("todo!") && !tools.contains("unimplemented!"));
    assert!(tools.contains("// TODO: connect your data"));
    // Every non-literal line of tools.rs/main.rs is template text: strip the literals the
    // generator emitted and no program text is left.
    for marker in ["ünïcödé", "delete-all.items", "ünï key", "#\\name"] {
        let without: String = [&main, &tools]
            .iter()
            .map(|s| {
                let mut s = s.to_string();
                for lit in [
                    rust_string_literal(ADVERSARIAL),
                    rust_string_literal("weird \"tool\"#\\name"),
                    rust_string_literal("delete-all.items"),
                    rust_string_literal("1st"),
                    rust_string_literal("ünï key"),
                    format!("{:?}", "weird \"tool\"#\\name"),
                    format!("{:?}", "delete-all.items"),
                    format!("{:?}", "1st"),
                    format!("{:?}", "ünï key"),
                ] {
                    s = s.replace(&lit, "");
                }
                s
            })
            .collect();
        assert!(!without.contains(marker), "{marker:?} appears outside a literal");
    }
}
