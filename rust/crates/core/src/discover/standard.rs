//! Standard Ebooks: the list of their public GitHub repositories. A repository is named
//! `author_title[_translator]` and the addresses of the cover and the EPUB follow from it.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{Book, Entry, Origin};

pub const REPOS_URL: &str = "https://api.github.com/orgs/standardebooks/repos";
pub const SITE_URL: &str = "https://standardebooks.org/ebooks/";
pub const PAGE_SIZE: usize = 100;

/// What is kept of a repository, and what the cache holds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Repo {
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub fork: bool,
    pub archived: bool,
}

pub fn parse(json: &[u8], site: &str) -> Result<Vec<Entry>> {
    let repos: Vec<Repo> = serde_json::from_slice(json)?;
    let mut entries: Vec<Entry> = repos.iter().filter_map(|repo| entry(repo, site)).collect();
    entries.sort_by_key(|e| e.book.title.to_lowercase());
    Ok(entries)
}

fn entry(repo: &Repo, site: &str) -> Option<Entry> {
    if repo.fork || repo.archived || !repo.full_name.starts_with("standardebooks/") {
        return None;
    }
    let name = repo.name.trim();
    let parts: Vec<&str> = name.split('_').collect();
    if parts.len() < 2 {
        return None;
    }
    let authors: Vec<String> = parts[0]
        .split('_')
        .map(title_from_slug)
        .filter(|a| !a.is_empty())
        .collect();
    let title = title_from_slug(parts[1]);
    if title.is_empty() {
        return None;
    }
    let path = name.replace('_', "/");
    let description = repo.description.trim();
    let key = format!("{name} {title} {} {description}", authors.join(" ")).to_lowercase();
    Some(Entry {
        book: Book {
            origin: Origin::StandardEbooks,
            id: name.to_owned(),
            title,
            authors,
            languages: vec!["en".to_owned()],
            subjects: if description.is_empty() {
                Vec::new()
            } else {
                vec![description.to_owned()]
            },
            cover_url: format!("{site}{path}/downloads/cover.jpg"),
            epub_urls: vec![format!("{site}{path}/downloads/{name}.epub")],
        },
        key,
    })
}

/// `twenty-thousand-leagues` → `Twenty Thousand Leagues`, small words kept lower-case.
fn title_from_slug(slug: &str) -> String {
    const SMALL: [&str; 17] = [
        "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "nor", "of", "on", "or",
        "the", "to", "with",
    ];
    slug.replace('-', " ")
        .split(' ')
        .map(|word| {
            if SMALL.contains(&word) {
                return word.to_owned();
            }
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_become_titles() {
        assert_eq!(
            title_from_slug("pride-and-prejudice"),
            "Pride and Prejudice"
        );
        assert_eq!(title_from_slug("jane-austen"), "Jane Austen");
        assert_eq!(title_from_slug(""), "");
    }
}
