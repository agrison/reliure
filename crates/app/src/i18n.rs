//! Translations. Texts live in `locales/app.yml`, one entry per key with the five languages
//! side by side. Placeholders are written `{param}`.

use gpui_kit::SharedString;

/// Languages of the interface; the code is the one stored in the settings.
pub const LANGUAGES: [&str; 5] = ["fr", "en", "de", "es", "it"];

/// A language's name in itself, for the language choice.
pub fn language_name(code: &str) -> &'static str {
    match code {
        "en" => "English",
        "de" => "Deutsch",
        "es" => "Español",
        "it" => "Italiano",
        _ => "Français",
    }
}

/// Translates `key` into the current language. An unknown key comes back unchanged, which
/// makes a missing translation easy to spot on screen.
pub fn tr(key: &str) -> SharedString {
    SharedString::from(rust_i18n::t!(key).into_owned())
}

/// Like [`tr`], replacing each `{name}` by its value. `{s}` is the plural mark: give it
/// with [`plural`].
pub fn tr_args(key: &str, args: &[(&str, &str)]) -> SharedString {
    SharedString::from(substitute(&rust_i18n::t!(key), args))
}

/// `key` in a given language, whatever the interface's (texts handed to the system).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn tr_in(key: &str, language: &str) -> String {
    rust_i18n::t!(key, locale = language).into_owned()
}

/// The value of `{s}`: nothing for 1, "s" otherwise.
pub fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Switches the language of the whole interface.
pub fn set_language(code: &str) {
    rust_i18n::set_locale(if LANGUAGES.contains(&code) {
        code
    } else {
        "fr"
    });
}

/// One pass over the text: a `{…}` found inside a replacement value is left alone.
fn substitute(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let replacement = tail.find('}').and_then(|end| {
            let name = &tail[1..end];
            args.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (end, *value))
        });
        match replacement {
            Some((end, value)) => {
                out.push_str(value);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};

    use super::*;

    /// Languages of every key of `locales/app.yml`, read from the file itself: at runtime a
    /// missing translation silently falls back to French.
    fn keys_by_language() -> HashMap<String, HashSet<String>> {
        let mut by_language: HashMap<String, HashSet<String>> = HashMap::new();
        let mut current_key = None;
        for line in include_str!("../locales/app.yml").lines() {
            if !line.starts_with(' ') && line.ends_with(':') {
                current_key = Some(line.trim_end_matches(':').to_string());
            } else if let (Some(key), Some((language, _))) =
                (&current_key, line.trim_start().split_once(": "))
                && LANGUAGES.contains(&language)
            {
                by_language
                    .entry(language.to_string())
                    .or_default()
                    .insert(key.clone());
            }
        }
        by_language
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    /// Keys written in the code as `tr("…")` or `tr_args("…"`.
    fn keys_in_code() -> Vec<(PathBuf, String)> {
        let mut paths = Vec::new();
        rust_files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut paths,
        );
        let mut found = Vec::new();
        for path in paths {
            let text = std::fs::read_to_string(&path).unwrap();
            for opener in ["tr(\"", "tr_args(\""] {
                for (start, _) in text.match_indices(opener) {
                    let rest = &text[start + opener.len()..];
                    let Some(end) = rest.find('"') else { continue };
                    let key = &rest[..end];
                    // Skip examples such as `tr("")` and doc comments.
                    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
                    if key.contains('.') && !text[line_start..start].trim_start().starts_with("//")
                    {
                        found.push((path.clone(), key.to_string()));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn every_key_exists_in_every_language() {
        let by_language = keys_by_language();
        let french = &by_language["fr"];
        assert!(french.len() > 400);
        for language in LANGUAGES {
            let keys = &by_language[language];
            let mut missing: Vec<_> = french.difference(keys).collect();
            missing.sort();
            assert!(missing.is_empty(), "{language} lacks {missing:?}");
        }
    }

    #[test]
    fn every_key_used_in_the_code_exists() {
        let french = &keys_by_language()["fr"];
        for (path, key) in keys_in_code() {
            assert!(
                french.contains(&key),
                "{} uses unknown key {key}",
                path.display()
            );
        }
    }

    #[test]
    fn placeholders_are_replaced_once() {
        let args = [("name", "{count} Dune"), ("count", "3")];
        assert_eq!(
            substitute("{count} livre{s} : {name}", &args),
            "3 livre{s} : {count} Dune"
        );
        assert_eq!(substitute("open { brace", &args), "open { brace");
        assert_eq!(plural(1), "");
        assert_eq!(plural(2), "s");
    }

    #[test]
    fn languages_translate() {
        for (code, expected) in [("fr", "Thème"), ("en", "Theme")] {
            set_language(code);
            assert_eq!(&*tr("settings.theme.label"), expected);
        }
        set_language("fr");
    }
}
