//! Reliure in the system: the command line (`reliure add …`, `reliure viewer …`), one
//! Reliure per library (a second launch hands its files to the first), and the file
//! manager's menu entries "Add to Reliure" and "Read in Reliure":
//! - macOS: services of the Finder's context menu (`packaging/macos`), answered here;
//! - Windows: verbs of the Explorer's context menu, written in the user's registry;
//! - Linux: two `.desktop` files offered by "Open With".

pub mod instance;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use std::path::{Path, PathBuf};

use gpui_kit::App;

use crate::app_state;

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub enum Launch {
    /// The library window; files given with `add` are imported once it is open.
    Library { import: Vec<PathBuf> },
    /// Only the viewer, on this EPUB.
    Viewer(PathBuf),
}

pub const USAGE: &str = "usage: reliure [add <file>…] [viewer <file.epub>]";

/// Reads the arguments (without the program's name). Paths come back absolute.
pub fn parse_arguments(mut args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let Some(command) = args.next() else {
        return Ok(Launch::Library { import: Vec::new() });
    };
    let files: Vec<String> = args.collect();
    match command.trim_start_matches("--") {
        "viewer" => {
            let [file] = files.as_slice() else {
                return Err("the viewer opens one file".into());
            };
            let path = existing_file(file)?;
            if !is_epub(&path) {
                return Err(format!("{file}: the viewer reads EPUB files only"));
            }
            Ok(Launch::Viewer(path))
        }
        "add" => {
            if files.is_empty() {
                return Err("no file to add".into());
            }
            let import = files
                .iter()
                .map(|f| existing_file(f))
                .collect::<Result<_, _>>()?;
            Ok(Launch::Library { import })
        }
        _ => Err(format!("unknown argument {command:?}")),
    }
}

fn existing_file(file: &str) -> Result<PathBuf, String> {
    std::fs::canonicalize(file).map_err(|error| format!("{file}: {error}"))
}

pub fn is_epub(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("epub"))
}

/// Once the library window is up: answers the other launches and the file manager's menu
/// entries, and registers those entries. `pending` are the files given on the command line.
pub fn start(listener: Option<instance::Listener>, pending: Vec<PathBuf>, cx: &mut App) {
    let events = app_state::events(cx);
    if let Some(listener) = listener {
        instance::serve(listener, events.clone());
    }
    if !pending.is_empty() {
        let _ = events.send_blocking(app_state::AppEvent::ImportFiles(pending));
    }
    #[cfg(target_os = "macos")]
    macos::register(events);
    #[cfg(target_os = "windows")]
    windows::register(&app_state::settings(cx).language);
    #[cfg(target_os = "linux")]
    linux::register();
}

/// The two menu entries, in `language`: (add, read).
#[cfg(any(target_os = "windows", target_os = "linux", test))]
fn entry_names(language: &str) -> (String, String) {
    (
        crate::i18n::tr_in("system.addToReliure", language),
        crate::i18n::tr_in("system.readInReliure", language),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Launch, String> {
        parse_arguments(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn the_command_line_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let epub = dir.path().join("Livre.EPUB");
        let pdf = dir.path().join("a.pdf");
        std::fs::write(&epub, b"x").unwrap();
        std::fs::write(&pdf, b"x").unwrap();
        let (epub_arg, pdf_arg) = (epub.to_string_lossy(), pdf.to_string_lossy());
        let absent = dir.path().join("absent.epub");

        assert_eq!(parse(&[]), Ok(Launch::Library { import: vec![] }));
        let Ok(Launch::Viewer(opened)) = parse(&["viewer", &epub_arg]) else {
            panic!("viewer not read");
        };
        assert!(opened.is_absolute() && opened.ends_with("Livre.EPUB"));
        assert!(matches!(
            parse(&["--viewer", &epub_arg]),
            Ok(Launch::Viewer(_))
        ));
        assert!(parse(&["viewer"]).is_err());
        assert!(parse(&["viewer", &epub_arg, &pdf_arg]).is_err());
        assert!(parse(&["viewer", &pdf_arg]).is_err());
        assert!(parse(&["viewer", &absent.to_string_lossy()]).is_err());

        let Ok(Launch::Library { import }) = parse(&["add", &epub_arg, &pdf_arg]) else {
            panic!("add not read");
        };
        assert_eq!(import.len(), 2);
        assert!(parse(&["add"]).is_err());
        assert!(parse(&["add", &absent.to_string_lossy()]).is_err());
        assert!(parse(&["open", &epub_arg]).is_err());
    }

    #[test]
    fn the_menu_entries_are_translated() {
        assert_eq!(entry_names("fr").0, "Ajouter à Reliure");
        assert_eq!(entry_names("en").1, "Read in Reliure");
    }

    /// The Finder's menu reads its names from `packaging/macos/<language>.lproj`: they must
    /// say what `app.yml` says.
    #[test]
    fn the_finder_names_follow_the_translations() {
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/macos");
        for language in crate::i18n::LANGUAGES {
            let file = packaging.join(format!("{language}.lproj/ServicesMenu.strings"));
            let text = std::fs::read_to_string(&file).unwrap();
            let (add, read) = entry_names(language);
            assert!(
                text.contains(&format!("\"Add to Reliure\" = \"{add}\";")),
                "{file:?}"
            );
            assert!(
                text.contains(&format!("\"Read in Reliure\" = \"{read}\";")),
                "{file:?}"
            );
        }
    }
}
