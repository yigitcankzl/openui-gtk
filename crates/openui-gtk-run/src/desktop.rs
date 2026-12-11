//! `--desktop`: a `.desktop` launcher that opens a `.oui` file with the runner. Written only
//! when the user asks for it, into `$XDG_DATA_HOME/applications` (default
//! `~/.local/share/applications`).

use std::path::{Path, PathBuf};

/// `$XDG_DATA_HOME`, else `$HOME/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    match std::env::var_os("XDG_DATA_HOME") {
        Some(p) if !p.is_empty() && Path::new(&p).is_absolute() => Some(PathBuf::from(p)),
        _ => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")),
    }
}

/// One `Exec` argument, quoted as the Desktop Entry specification asks (inside double quotes
/// `"`, `` ` ``, `$` and `\` are backslash-escaped; then the string value escapes `\` again and
/// field codes need `%%`).
fn exec_arg(arg: &str) -> String {
    let mut quoted = String::from("\"");
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\").replace('%', "%%")
}

fn value(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().replace('\\', "\\\\")
}

/// The launcher text.
pub fn entry(name: &str, runner: &Path, file: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.5\nName={}\nComment={}\nExec={} {}\nIcon=applications-graphics\nTerminal=false\nCategories=Utility;\n",
        value(name),
        value("OpenUI Lang screen rendered by openui-gtk-run"),
        exec_arg(&runner.to_string_lossy()),
        exec_arg(&file.to_string_lossy()),
    )
}

/// Writes `<data_home>/applications/openui-gtk-run-<name>.desktop` for `file` (both paths
/// absolute) and returns its path.
pub fn install(data_home: &Path, name: &str, runner: &Path, file: &Path) -> std::io::Result<PathBuf> {
    let dir = data_home.join("applications");
    std::fs::create_dir_all(&dir)?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("screen");
    let path = dir.join(format!("openui-gtk-run-{}.desktop", crate::app::crate_name(stem)));
    std::fs::write(&path, entry(name, runner, file))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_quoting() {
        assert_eq!(exec_arg("/a b/run"), "\"/a b/run\"");
        assert_eq!(exec_arg("/x/50%$\"`\\.oui"), "\"/x/50%%\\\\$\\\\\"\\\\`\\\\\\\\.oui\"");
    }
}
