# 04 — Lecture, étagères et `Library` en mémoire

Taille M · Dépend de 03 · Go : `internal/core/{reading_repo,smart_shelf,counts}.go`, `cmd/app/catalog.go` (groupes, tri français), `reading_test.go`, `browse_test.go`, `smart_shelf_test.go`

## Objectif

Le chargement complet de la `Library` (00-architecture §4), et les écritures d'état de lecture, d'annotations et d'étagères.

## `reading.rs`

Traduire `reading_repo.go`, **version non commitée comprise** :

- `ReadingState { book_id, percent, status, device, last_read_at, page, pages, rating, rating_manual, synced_at }` : noms et colonnes exacts dans les migrations 0003, 0004, 0008. `synced_at` est en RFC 3339 sans fraction.
- `merge_device_state(tx, incoming) -> MergeOutcome` : fonction centrale. En faire une fonction **pure** `merge(local: Option<&ReadingState>, incoming) -> (ReadingState, MergeOutcome)` plus une petite fonction qui écrit.

| Champ | Règle quand un état local existe |
|---|---|
| progression | prise seulement si la progression effective (`complete` = 1) est supérieure |
| statut | pris seulement si le rang est supérieur : `complete` 4, `abandoned` 3, `reading` 2, `new` 1 |
| pages | prises seulement si inconnues localement |
| note | recopiée, **sauf** si la note locale est manuelle |

Sans état local : tout est pris, `rating_manual = false`. **Une saisie manuelle n'est jamais écrasée par la liseuse.**

- `set_rating` : bornée à 0–5, manuelle si et seulement si > 0.
- `replace_annotations` : clé = 16 premiers octets en hexadécimal du SHA-256 de `texte\0note\0chapitre\0date`. À garder identique, sinon doublons en alternant avec le Go.
- `annotations(conn, book_id)` : `created_at DESC, id DESC`.

## `shelves.rs`

`SmartShelf { id, name, match_all, rules: Vec<Rule>, position }`, `Rule { field, operator, value }`. `field` et `operator` restent des `String` dans le JSON : une règle inconnue doit survivre à un enregistrement. CRUD ici, évaluation en fiche 16.

## `snapshot.rs`

`Library::load(conn) -> Result<Library>` : une requête par table, assemblage par `HashMap<i64, usize>`, **aucune requête par livre, aucune liste `IN (…)`**. Descriptions comprises.

- `sort_key(name)` : [`snippets/sort_key_and_sidecar.rs`](snippets/sort_key_and_sidecar.rs), testé. Remplace `collate.Loose`. Clés calculées une seule fois, au chargement.
- Groupes triés par **nom affiché** (préférence explicite de l'utilisateur), pas par nom de tri.
- « Sans auteur / série / tag » : un `Group` d'id 0 quand le compte est > 0 ; sa place est celle du Go. Le nom traduit est posé par l'UI, pas par `core`.
- Méthodes : `book(id)`, `by_author(id)`, `by_series(id)` (par index), `by_tag(id)`, `by_status(status)`, `sorted(ids, SortBy)` avec `Title`, `Author`, `Added` (plus récent d'abord ; voir `Browse` pour les départages).
- Statut « non lu » : livre sans ligne dans `reading_state`. Porter `StatusCounts` tel quel.

## Tests

Porter `reading_test.go`, `browse_test.go`, `smart_shelf_test.go`, `TestBestStatus`, `TestListBySeriesOrdered`. Pour `merge` : un test par ligne du tableau. Un test `#[ignore]` charge 10 000 livres et affiche la durée en release.

## Checklist

- [ ] Sur une copie de la vraie bibliothèque, nombres de livres, auteurs, séries, tags et statuts identiques à la version Go (à comparer par l'utilisateur, ou avec son accord).
