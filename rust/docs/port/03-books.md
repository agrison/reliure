# 03 — Livres : écriture et recherche

Taille M · Dépend de 02 · Go : `internal/core/{models,book_repo,author_repo,series_repo,tag_repo,search}.go` et `core_test.go`, `sort_test.go`

## Objectif

Créer, modifier, supprimer et chercher des livres, avec les règles exactes du Go.

## Modèles (`models.rs`)

Traduire `models.go` : `Book`, `Author`, `Contribution { author, role, position }`, `Series`, `Tag`, `BookFile`. `Option` pour la série et son index, `jiff::Timestamp` pour `added_at` et `updated_at`.

Format des dates : RFC 3339 en UTC. Le Go retire les zéros finaux des fractions : **ne pas comparer les textes**, toujours analyser. Une date illisible ne bloque pas le chargement (epoch).

## Fonctions (`books.rs`)

Fonctions libres recevant une connexion ou une transaction, pas de « repository » :

```rust
pub fn create(tx: &Transaction, book: &Book) -> Result<i64>;
pub fn update(tx: &Transaction, book: &Book) -> Result<()>;
pub fn delete(tx: &Transaction, id: i64) -> Result<()>;
pub fn load(conn: &Connection, id: i64) -> Result<Option<Book>>;
pub fn add_file(tx: &Transaction, book_id: i64, file: &BookFile) -> Result<i64>;
pub fn update_file_path(tx: &Transaction, file_id: i64, path: &str) -> Result<()>;
pub fn find_by_sha(conn: &Connection, sha: &str) -> Result<Option<i64>>;
pub fn find_by_title_author(conn: &Connection, title: &str, author: &str) -> Result<Option<i64>>;
pub fn set_title_sort(…); pub fn set_author_sort(…); pub fn set_cover(…);
```

Règles à garder :

- titre vide refusé ;
- auteurs, séries et tags créés au besoin par nom exact ;
- le nom de tri d'un auteur est **dérivé** (`deriveSortName`, « Nom, Prénom »), celui des métadonnées est ignoré ;
- `update` remplace les liens vers auteurs et tags, mais **ne touche pas aux fichiers** ; livre inconnu = erreur ;
- `find_by_title_author` : `NOCASE` ; auteur vide = livres sans auteur ;
- chaque écriture met à jour `book_fts` (`syncFTS`) dans la **même transaction**. `rowid` = id du livre ;
- `delete` efface aussi `content_fts` par **`book_id`** (bug du Go, RUST.md §9).

Les listes du Go (`Browse`, `ListByAuthor`, `ListWithout*`…) **ne se portent pas** : la `Library` les remplace (fiche 04).

## Recherche (`search.rs`)

- `fts_query(text)` : découper sur les espaces, retirer les `"`, entourer chaque terme de guillemets suivis de `*`. `le petit` → `"le"* "petit"*`. Vide → aucun résultat.
- `search(conn, text, scope, limit) -> Vec<i64>` par `rank`, limite 200 pour l'UI.
- `Scope` : `enum { All, Author(i64), Series(i64), Tag(i64), Book(i64) }`. L'id 0 signifie « sans auteur / série / tag ». Porter les jointures de `search.go`.

## Tests

Porter tout `core_test.go` et `sort_test.go`, sauf la pagination et `ListBySeries` (fiche 04). Ajouter : supprimer un livre indexé ne laisse aucune ligne dans `content_fts` ; une recherche contenant `"`, `*`, `-`, `(`, `AND` ne provoque pas d'erreur SQL.

## Pièges

- `UNIQUE(path)` sur `file` : l'échec doit annuler toute la création.
- Auteurs, séries et tags devenus orphelins : reproduire le comportement du Go, sans nettoyage supplémentaire.
