//! The vendored upstream spec and fixtures are byte-identical to the pinned commit: every file
//! listed in the SHA256SUMS manifests matches, and no unlisted file was added.

use std::path::Path;

use openui_gtk_tests::fixtures::repo_root;
use sha2::{Digest, Sha256};

fn check_manifest(dir: &Path) {
    let manifest = std::fs::read_to_string(dir.join("SHA256SUMS")).expect("SHA256SUMS");
    let mut listed = Vec::new();
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (hash, file) = line.split_once("  ").expect("`<sha256>  <path>` lines");
        let bytes = std::fs::read(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let got = format!("{:x}", Sha256::digest(&bytes));
        assert_eq!(got, hash, "{} changed since it was pinned", dir.join(file).display());
        listed.push(file.trim_start_matches("./").to_string());
    }
    fn walk(base: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.file_name().unwrap() != "SHA256SUMS" {
                out.push(p.strip_prefix(base).unwrap().display().to_string());
            }
        }
    }
    let mut present = Vec::new();
    walk(dir, dir, &mut present);
    listed.sort();
    present.sort();
    assert_eq!(listed, present, "files under {} differ from the manifest", dir.display());
}

#[test]
fn upstream_fixtures_match_pinned_hashes() {
    check_manifest(&repo_root().join("tests/fixtures/upstream"));
}

#[test]
fn vendored_specs_match_pinned_hashes() {
    check_manifest(&repo_root().join("specs"));
}
