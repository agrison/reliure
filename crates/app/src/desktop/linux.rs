//! "Add to Reliure" and "Read in Reliure" in the file managers' "Open With": two `.desktop`
//! files in the user's applications folder, their names in the five languages. Rewritten at
//! start only when they changed (the program moved, a new translation).

use std::path::{Path, PathBuf};

use crate::i18n::LANGUAGES;

/// Writes the two files on a thread of its own: a failure is only logged.
pub fn register() {
    let (Ok(exe), Some(folder)) = (std::env::current_exe(), applications_folder()) else {
        return;
    };
    let names: Vec<(&str, String, String)> = LANGUAGES
        .iter()
        .map(|&language| {
            let (add, read) = super::entry_names(language);
            (language, add, read)
        })
        .collect();
    let add: Vec<(&str, &str)> = names.iter().map(|(l, add, _)| (*l, add.as_str())).collect();
    let read: Vec<(&str, &str)> = names
        .iter()
        .map(|(l, _, read)| (*l, read.as_str()))
        .collect();
    let files = [
        (
            "reliure-add.desktop",
            desktop_entry(
                &exe,
                "add %F",
                "application/epub+zip;application/pdf;",
                &add,
            ),
        ),
        (
            "reliure-read.desktop",
            desktop_entry(&exe, "viewer %f", "application/epub+zip;", &read),
        ),
    ];
    std::thread::spawn(move || {
        if let Err(error) = write_entries(&folder, &files) {
            log::warn!("cannot add Reliure to \"Open With\": {error:#}");
        }
    });
}

/// `$XDG_DATA_HOME/applications`, by default `~/.local/share/applications`.
fn applications_folder() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))?;
    Some(data.join("applications"))
}

/// A desktop entry that opens `mime_types` with `exe <arguments>`. `names`: by language,
/// English first being the untranslated `Name`.
fn desktop_entry(exe: &Path, arguments: &str, mime_types: &str, names: &[(&str, &str)]) -> String {
    let english = names
        .iter()
        .find(|(l, _)| *l == "en")
        .map_or("", |(_, n)| n);
    let mut entry = format!("[Desktop Entry]\nType=Application\nName={english}\n",);
    for (language, name) in names {
        entry.push_str(&format!("Name[{language}]={name}\n"));
    }
    // Quoted for the spaces a path may hold; `"` `\` `$` and `` ` `` are escaped inside.
    let exe: String = exe
        .to_string_lossy()
        .chars()
        .flat_map(|c| match c {
            '"' | '\\' | '$' | '`' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    entry.push_str(&format!(
        "Exec=\"{exe}\" {arguments}\nIcon=reliure\nMimeType={mime_types}\nTerminal=false\n\
         Categories=Office;Viewer;\nStartupWMClass=reliure\n"
    ));
    entry
}

fn write_entries(folder: &Path, files: &[(&str, String)]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut changed = false;
    for (name, content) in files {
        let path = folder.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(content.as_str()) {
            std::fs::write(&path, content)?;
            changed = true;
        }
    }
    if changed {
        // Refreshes the type → application cache where the tool exists; harmless otherwise.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(folder)
            .status();
    }
    Ok(())
}
