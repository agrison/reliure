//! Search inside the text of books: extraction (`extract`), the index (`index`) and the
//! queries (`search`). The tables are `content_index` (one row per book) and `content_fts`
//! (one row per fragment); see `DB.md`.

pub mod extract;
pub mod index;
pub mod search;

pub use extract::Fragment;
pub use index::{
    IndexOutcome, ReindexSummary, Stats, clear, index_book, reindex_all, stats, unindexed_ids,
};
pub use search::{Context, Excerpt, Hit, HitPage, find, occurrences, snippets};
