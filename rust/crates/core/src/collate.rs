//! Text comparison for sorting and filtering.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// A key that sorts names the way a reader expects: ignoring case and accents
/// ("Émile" → "emile", "Œuvre" → "oeuvre"). Compute it once per name, then compare keys.
pub fn sort_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.nfd().filter(|c| !is_combining_mark(*c)) {
        fold_into(c, &mut |c| key.push(c));
    }
    key
}

/// Lowercases one character, spelling out the ligatures that have no accent to strip:
/// the shared rule of sorting and of finding words in a text.
pub fn fold_into(c: char, push: &mut impl FnMut(char)) {
    for c in c.to_lowercase() {
        match c {
            'œ' => {
                push('o');
                push('e');
            }
            'æ' => {
                push('a');
                push('e');
            }
            'ß' => {
                push('s');
                push('s');
            }
            _ => push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ignore_case_and_accents() {
        assert_eq!(sort_key("Émile Zola"), "emile zola");
        assert_eq!(sort_key("Œuvre"), "oeuvre");
        assert_eq!(sort_key("Straße"), "strasse");
        let mut names = vec!["zèbre", "Zébu", "Éclair", "eclat", "Zoo"];
        names.sort_by_key(|name| sort_key(name));
        assert_eq!(names, ["Éclair", "eclat", "zèbre", "Zébu", "Zoo"]);
    }
}
