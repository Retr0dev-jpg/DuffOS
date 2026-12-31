//! Scripts in a file with what they write and the number they end with, and
//! the other shell that has to agree.

use std::path::Path;
use std::process::{Command, Stdio};

pub struct Case {
    pub script: String,
    pub status: i32,
    pub output: String,
}

/// Reads a file such as language.txt, which says what its marks mean.
pub fn cases(text: &str) -> Vec<Case> {
    let mut cases = Vec::new();
    for block in text.trim_end().split("\n%%\n").skip(1) {
        let (script, rest) = block.split_once("\n%= ").unwrap();
        let (status, rest) = rest.split_once('\n').unwrap_or((rest, ""));
        // A title stands behind an empty line.
        let output = rest.split_once("\n\n# ").map_or(rest, |(output, _)| output);
        let output = if output.is_empty() || output.starts_with("\n# ") { String::new() } else { format!("{output}\n") };
        cases.push(Case {
            script: format!("{script}\n"),
            status: status.parse().unwrap(),
            output,
        });
    }
    cases
}

/// Whether a program of this name can be started here, and what it writes.
pub fn answer_of(program: &str, argument: &str) -> Option<String> {
    let mut command = Command::new(program);
    command.args([argument, ":"]).stdin(Stdio::null()).stderr(Stdio::null());
    command.output().ok().map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned())
}

/// Holds a case against what `dash` makes of it.
pub fn hold_against_dash(case: &Case, files: &[(&str, &[u8])], folder: &Path) {
    let (output, status) = dash(&case.script, files, folder);
    assert_eq!(String::from_utf8_lossy(&output), case.output, "{}", case.script);
    assert_eq!(status, Some(case.status), "{}", case.script);
}

/// Lets `dash` run a script in a new folder with these files. What ends in a
/// / is a folder with nothing in it, and what ends in .app a program that is
/// found by its name.
pub fn dash(script: &str, files: &[(&str, &[u8])], folder: &Path) -> (Vec<u8>, Option<i32>) {
    let work = folder.join("w");
    for (name, text) in files {
        let (folder, name) = name.rsplit_once('/').unwrap_or(("", name));
        std::fs::create_dir_all(work.join(folder)).unwrap();
        if !name.is_empty() {
            let file = work.join(folder).join(name);
            std::fs::write(&file, text).unwrap();
            // Where files have no such mark there is no `dash` either.
            #[cfg(unix)]
            if name.ends_with(".app") {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }
    std::fs::write(folder.join("case.sh"), script).unwrap();
    let mut dash = Command::new("dash");
    dash.arg("../case.sh").current_dir(work).env("LC_ALL", "C.UTF-8");
    dash.env("PATH", format!(".:{}", std::env::var("PATH").unwrap_or_default()));
    let answer = dash.stdin(Stdio::null()).stderr(Stdio::null()).output().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    (answer.stdout, answer.status.code())
}
