//! Moving a file to the system trash, with the same commands as the Go version.

use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};

/// Sends `path` to the trash of the system. The path is passed as an argument to the helper
/// program, never pasted into a script.
pub fn move_to_trash(path: &Path) -> Result<()> {
    match std::env::consts::OS {
        "macos" => run(Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "set theFile to POSIX file (item 1 of argv)",
                "-e",
                r#"tell application "Finder" to delete theFile"#,
                "-e",
                "end run",
            ])
            .arg(path)),
        "windows" => {
            let script = "Add-Type -AssemblyName Microsoft.VisualBasic\n\
                [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($args[0], 'OnlyErrorDialogs', 'SendToRecycleBin')";
            run(Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .arg(path))
        }
        "linux" => {
            if which("gio") {
                return run(Command::new("gio").arg("trash").arg(path));
            }
            for client in ["kioclient5", "kioclient"] {
                if which(client) {
                    return run(Command::new(client).arg("move").arg(path).arg("trash:/"));
                }
            }
            bail!("no system trash command found")
        }
        other => bail!("moving files to the trash is not supported on {other}"),
    }
}

fn run(command: &mut Command) -> Result<()> {
    let output = command.output()?;
    if !output.status.success() {
        bail!(
            "trash command failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn which(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}
