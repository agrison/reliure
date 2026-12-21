//! Searching the text of books. SQLite finds the fragments; this module finds the words in
//! them, without case or accents, and cuts a readable excerpt around each one.

use std::ops::Range;

use anyhow::Result;
use rusqlite::{Connection, params_from_iter, types::Value};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::collate::{fold_into, sort_key};
use crate::search::{Scope, fts_query, scope_filter};

/// How much text surrounds a word in an excerpt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Context {
    /// Nine words on each side.
    #[default]
    Minimal,
    /// The sentence.
    Phrase,
    /// About 500 characters.
    Paragraph,
}

impl Context {
    pub fn from_code(code: &str) -> Context {
        match code {
            "phrase" => Context::Phrase,
            "paragraph" => Context::Paragraph,
            _ => Context::Minimal,
        }
    }
}

/// A piece of a book with the places to highlight, as byte ranges of `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub text: String,
    pub highlights: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub book_id: i64,
    pub title: String,
    pub authors: String,
    pub series: String,
    pub series_index: f64,
    pub cover: String,
    pub page: i64,
    pub ordinal: i64,
    pub excerpt: Excerpt,
    /// Occurrences in this book that are not shown (`snippets` only).
    pub more: usize,
}

#[derive(Debug, Clone, Default)]
pub struct HitPage {
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
    pub hits: Vec<Hit>,
}

/// What is known about a book in the results, without its excerpt.
struct BookRow {
    id: i64,
    title: String,
    authors: String,
    series: String,
    series_index: f64,
    cover: String,
}

/// Same order everywhere: series, index in the series, title.
const ORDER: &str = "ORDER BY COALESCE(NULLIF(s.sort_name, ''), s.name,
        (CASE WHEN b.title_sort = '' THEN b.title ELSE b.title_sort END)) COLLATE NOCASE,
    b.series_index IS NULL, b.series_index,
    (CASE WHEN b.title_sort = '' THEN b.title ELSE b.title_sort END) COLLATE NOCASE, b.id";

const BOOK_COLUMNS: &str = "b.id, b.title,
    COALESCE((SELECT group_concat(name, ', ') FROM
        (SELECT a.name FROM book_author ba JOIN author a ON a.id = ba.author_id
         WHERE ba.book_id = b.id ORDER BY ba.position)), ''),
    COALESCE(s.name, ''), COALESCE(b.series_index, 0), b.cover_path";

fn book_row(row: &rusqlite::Row) -> rusqlite::Result<BookRow> {
    Ok(BookRow {
        id: row.get(0)?,
        title: row.get(1)?,
        authors: row.get(2)?,
        series: row.get(3)?,
        series_index: row.get(4)?,
        cover: row.get(5)?,
    })
}

fn hit(book: &BookRow, page: i64, ordinal: i64, excerpt: Excerpt, more: usize) -> Hit {
    Hit {
        book_id: book.id,
        title: book.title.clone(),
        authors: book.authors.clone(),
        series: book.series.clone(),
        series_index: book.series_index,
        cover: book.cover.clone(),
        page,
        ordinal,
        excerpt,
        more,
    }
}

/// The words of a query: punctuation trimmed, folded (no case, no accents), longest first.
fn terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for word in query.split_whitespace() {
        let word = word.trim_matches(|c: char| "\"'“”‘’.,;:!?()[]{}<>".contains(c));
        let key = sort_key(word);
        if !key.is_empty() && !terms.contains(&key) {
            terms.push(key);
        }
    }
    terms.sort_by_key(|term| std::cmp::Reverse(term.len()));
    terms
}

/// Books whose text matches, in series order.
pub fn books(conn: &Connection, query: &str, scope: Scope, limit: usize) -> Result<Vec<i64>> {
    Ok(book_rows(conn, query, scope, limit)?
        .into_iter()
        .map(|book| book.id)
        .collect())
}

fn book_rows(conn: &Connection, query: &str, scope: Scope, limit: usize) -> Result<Vec<BookRow>> {
    let match_query = fts_query(query);
    if match_query.is_empty() {
        return Ok(Vec::new());
    }
    let limit = if limit == 0 { 200 } else { limit };
    let mut params = vec![Value::Text(match_query)];
    let filter = scope_filter(scope, &mut params);
    let sql = format!(
        "SELECT {BOOK_COLUMNS}
         FROM (SELECT DISTINCT CAST(book_id AS INTEGER) AS book_id
               FROM content_fts WHERE content_fts MATCH ?1) m
         JOIN book b ON b.id = m.book_id
         LEFT JOIN series s ON s.id = b.series_id
         WHERE 1 = 1{filter} {ORDER} LIMIT {limit}"
    );
    let rows = conn
        .prepare(&sql)?
        .query_map(params_from_iter(params), book_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Books in the short list of passages, and passages per book.
const SNIPPET_BOOKS: usize = 20;
const SNIPPETS_PER_BOOK: usize = 4;

/// What a search finds in the text: the books, in series order, and the first passages of the
/// first ones.
pub fn find(
    conn: &Connection,
    query: &str,
    scope: Scope,
    limit: usize,
    context: Context,
) -> Result<(Vec<i64>, Vec<Hit>)> {
    let books = books(conn, query, scope, limit)?;
    let hits = snippets(
        conn,
        query,
        scope,
        SNIPPET_BOOKS,
        SNIPPETS_PER_BOOK,
        context,
    )?;
    Ok((books, hits))
}

/// The first excerpts of each of the first `books_limit` books (20 when 0), `per_book` each
/// (3 when 0), with the number of occurrences left out.
pub fn snippets(
    conn: &Connection,
    query: &str,
    scope: Scope,
    books_limit: usize,
    per_book: usize,
    context: Context,
) -> Result<Vec<Hit>> {
    let terms = terms(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let books_limit = if books_limit == 0 { 20 } else { books_limit };
    let per_book = if per_book == 0 { 3 } else { per_book };
    let match_query = fts_query(query);
    let mut hits = Vec::new();
    for book in book_rows(conn, query, scope, books_limit)? {
        let fragments = fragments_of(conn, &match_query, book.id)?;
        let total: usize = fragments
            .iter()
            .map(|(_, _, body)| positions(body, &terms).len())
            .sum();
        let mut shown = 0;
        'fragments: for (page, ordinal, body) in &fragments {
            for excerpt in excerpts(body, &terms, context) {
                shown += 1;
                hits.push(hit(
                    &book,
                    *page,
                    *ordinal,
                    excerpt,
                    total.saturating_sub(shown),
                ));
                if shown >= per_book {
                    break 'fragments;
                }
            }
        }
    }
    Ok(hits)
}

/// Fragments of one book that match, in reading order.
fn fragments_of(
    conn: &Connection,
    match_query: &str,
    book_id: i64,
) -> Result<Vec<(i64, i64, String)>> {
    let rows = conn
        .prepare_cached(
            "SELECT CAST(page AS INTEGER), CAST(ordinal AS INTEGER), body FROM content_fts
             WHERE content_fts MATCH ?1 AND CAST(book_id AS INTEGER) = ?2
             ORDER BY CAST(page AS INTEGER), CAST(ordinal AS INTEGER)",
        )?
        .query_map((match_query, book_id), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// One page of every occurrence in every book (several in one fragment count several times),
/// in series order. `page` starts at 1; `per_page` is 20 when 0 and at most 100.
pub fn occurrences(
    conn: &Connection,
    query: &str,
    scope: Scope,
    page: usize,
    per_page: usize,
    context: Context,
) -> Result<HitPage> {
    let per_page = if per_page == 0 { 20 } else { per_page.min(100) };
    let page = page.max(1);
    let mut result = HitPage {
        page,
        per_page,
        ..HitPage::default()
    };
    let terms = terms(query);
    let match_query = fts_query(query);
    if terms.is_empty() || match_query.is_empty() {
        return Ok(result);
    }
    let mut params = vec![Value::Text(match_query)];
    let filter = scope_filter(scope, &mut params);
    let sql = format!(
        "SELECT {BOOK_COLUMNS}, CAST(cf.page AS INTEGER), CAST(cf.ordinal AS INTEGER), cf.body
         FROM content_fts cf
         JOIN book b ON b.id = CAST(cf.book_id AS INTEGER)
         LEFT JOIN series s ON s.id = b.series_id
         WHERE content_fts MATCH ?1{filter}
         {ORDER}, CAST(cf.page AS INTEGER), CAST(cf.ordinal AS INTEGER)"
    );
    let mut statement = conn.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(params))?;
    let offset = (page - 1) * per_page;
    while let Some(row) = rows.next()? {
        let book = book_row(row)?;
        let (fragment_page, ordinal, body): (i64, i64, String) =
            (row.get(6)?, row.get(7)?, row.get(8)?);
        let found = positions(&body, &terms);
        // Excerpts are cut only for the occurrences of the page asked.
        let first = offset.saturating_sub(result.total).min(found.len());
        let wanted = per_page - result.hits.len();
        if first < found.len() && wanted > 0 {
            for excerpt in excerpts_of(
                &body,
                &found,
                first..found.len().min(first + wanted),
                context,
            ) {
                result
                    .hits
                    .push(hit(&book, fragment_page, ordinal, excerpt, 0));
            }
        }
        result.total += found.len();
    }
    Ok(result)
}

// ----- Finding words -----

/// Where the terms are in `text`, as byte ranges of `text`, in order, without overlap. A term
/// is a whole word: a letter, a digit, `_` or `-` next to it means it is not.
fn positions(text: &str, terms: &[String]) -> Vec<Range<usize>> {
    let (folded, map) = fold_with_map(text);
    let mut found: Vec<Range<usize>> = Vec::new();
    for term in terms {
        for (start, _) in folded.match_indices(term.as_str()) {
            let end = start + term.len();
            let before = folded[..start].chars().next_back();
            let after = folded[end..].chars().next();
            if before.is_none_or(|c| !is_word_char(c)) && after.is_none_or(|c| !is_word_char(c)) {
                found.push(map[start].0..map[end - 1].1);
            }
        }
    }
    found.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
    let mut kept: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for range in found {
        if kept.last().is_none_or(|last| range.start >= last.end) {
            kept.push(range);
        }
    }
    kept
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// `text` folded like `sort_key` does, with for each byte of the result the byte range of the
/// original character it comes from: so a place found in the folded text is shown in the
/// original one.
fn fold_with_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::with_capacity(text.len());
    let mut map: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (start, original) in text.char_indices() {
        let end = start + original.len_utf8();
        for c in original.nfd() {
            if is_combining_mark(c) {
                // A separate accent belongs to the letter before it.
                if let Some(last) = map.last().map(|&(s, _)| s) {
                    for entry in map.iter_mut().rev().take_while(|e| e.0 == last) {
                        entry.1 = end;
                    }
                }
                continue;
            }
            fold_into(c, &mut |c| {
                folded.push(c);
                map.extend(std::iter::repeat_n((start, end), c.len_utf8()));
            });
        }
    }
    (folded, map)
}

// ----- Excerpts -----

fn excerpts(text: &str, terms: &[String], context: Context) -> Vec<Excerpt> {
    let found = positions(text, terms);
    excerpts_of(text, &found, 0..found.len(), context)
}

/// An excerpt for each occurrence of `found[which]`, highlighting every occurrence it holds.
fn excerpts_of(
    text: &str,
    found: &[Range<usize>],
    which: Range<usize>,
    context: Context,
) -> Vec<Excerpt> {
    found[which]
        .iter()
        .map(|occurrence| {
            let bounds = context_bounds(text, occurrence, context);
            let slice = &text[bounds.clone()];
            let trimmed = slice.trim();
            let start = bounds.start + (slice.len() - slice.trim_start().len());
            let highlights = found
                .iter()
                .filter(|r| r.start >= start && r.end <= start + trimmed.len())
                .map(|r| r.start - start..r.end - start)
                .collect();
            Excerpt {
                text: trimmed.to_string(),
                highlights,
            }
        })
        .collect()
}

fn context_bounds(text: &str, at: &Range<usize>, context: Context) -> Range<usize> {
    match context {
        Context::Phrase => sentence_bounds(text, at),
        Context::Paragraph => window_bounds(text, at, 520),
        Context::Minimal => word_bounds(text, at, 9),
    }
}

const SENTENCE_END: [char; 6] = ['.', '!', '?', ';', ':', '\n'];

fn sentence_bounds(text: &str, at: &Range<usize>) -> Range<usize> {
    let start = text[..at.start].rfind(SENTENCE_END).map_or(0, |i| i + 1);
    let end = text[at.end..]
        .find(SENTENCE_END)
        .map_or(text.len(), |i| at.end + i + 1);
    if end - start > 520 {
        window_bounds(text, at, 300)
    } else {
        start..end
    }
}

fn word_bounds(text: &str, at: &Range<usize>, words: usize) -> Range<usize> {
    let mut start = at.start;
    for _ in 0..words {
        let head = text[..start].trim_end();
        start = head.trim_end_matches(|c: char| !c.is_whitespace()).len();
        if start == 0 {
            break;
        }
    }
    let mut end = at.end;
    for _ in 0..words {
        let tail = &text[end..];
        let word_start = tail.len() - tail.trim_start().len();
        let word_len = tail[word_start..]
            .find(char::is_whitespace)
            .unwrap_or(tail.len() - word_start);
        end += word_start + word_len;
        if end >= text.len() {
            break;
        }
    }
    start..end
}

/// `radius` bytes on each side, widened to whole words.
fn window_bounds(text: &str, at: &Range<usize>, radius: usize) -> Range<usize> {
    let start = text.floor_char_boundary(at.start.saturating_sub(radius));
    let end = text.ceil_char_boundary((at.end + radius).min(text.len()));
    let start = text[..start].rfind(' ').map_or(0, |i| i + 1);
    let end = text[end..].find(' ').map_or(text.len(), |i| end + i);
    start..end
}
