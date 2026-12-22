# 00 — Architecture et conventions

À lire au début de chaque session. Les fiches ne répètent pas ce qui est ici.

## 1. Vue d'ensemble

```
                         ┌──────────────── crate reliure (GPUI) ───────────────┐
  actions utilisateur ──▶│ pages/, ui/  ── lisent ──▶ AppData.library (Arc)    │
                         │      │                         ▲                    │
                         │      └─ run_write(job) ──┐     │ reload()           │
                         └──────────────────────────┼─────┼────────────────────┘
                                                    ▼     │
  threads (OPDS, Calibre, import, surveillance) ── AppEvent (async-channel)
                                                    │     │
                         ┌──────────────── crate reliure-core ─────────────────┐
                         │ catalog, library, device_sync… ──▶ Db (SQLite)      │
                         └─────────────────────────────────────────────────────┘
```

Une seule boucle à retenir : **une écriture passe par la base, puis on recharge toute la `Library`, puis l'UI se redessine.** Pas de cache à invalider livre par livre.

## 2. Pile

| Besoin | Crate | Remarques (vérifié le 2026-12-21 sauf mention) |
|---|---|---|
| UI | `gpui-kit = "~1.0"` | Rust **1.100.1** par `rust-toolchain.toml`, édition 2024 |
| Erreurs, logs | `anyhow` 1, `log` 0.4, `env_logger` 0.11 | |
| Base | `rusqlite` 0.43, `bundled` | FTS5 inclus ; SQLite 3.54.1 |
| JSON | `serde`, `serde_json` 1 | |
| Dates | `jiff` 1 | comme Paraige |
| ZIP | `zip` 9, `default-features = false`, `deflate` | `raw_copy_file` recopie une entrée sans la recompresser |
| XML | `quick-xml` 0.43, `escape-html` | `escape::unescape` connaît `&eacute;` |
| Images | `image` 0.25, `jpeg png gif webp` | |
| SHA-256 | `sha2` 0.11 | pas de `{:x}` : formater octet par octet |
| Lua | `mlua` 0.12, `luau send` | fiche 20 |
| HTTP client | `ureq` 3 | `read_to_vec` s'arrête à 10 Mo par défaut : fixer la limite (non testé ici) |
| HTTP serveur | `tiny_http` 0.12 | fiche 17 |
| Évènements | `async-channel` 2 | `send_blocking` depuis un thread, `recv().await` côté UI |
| Traductions | `rust-i18n` 4 | |
| Divers | `unicode-normalization`, `percent-encoding`, `csv`, `if-addrs` 0.16, `dirs`, `tempfile` | `csv` : fiche 23 ; `if-addrs` : fiche 17 |

Toute autre dépendance se justifie au journal. Pas de `tokio`, `walkdir` (une fonction récursive suffit), ni `trash` (annoncé non maintenu ; on garde les commandes système du Go).

## 3. Arborescence

```
rust/
├── Cargo.toml  Cargo.lock  rust-toolchain.toml  .gitignore (/target)
├── crates/
│   ├── core/                      # reliure-core : aucun import de gpui
│   │   ├── migrations/*.sql       # copie exacte de internal/core/migrations
│   │   ├── src/…
│   │   └── tests/                 # tests d'intégration, fabriques d'EPUB et de PDF
│   └── app/                       # binaire reliure
│       ├── locales/app.yml
│       ├── assets/
│       └── src/{main,app_state,nav,shell,i18n,themes,assets,logging}.rs, ui/, pages/
├── docs/port/                     # ces fiches
└── tools/
```

`core` ne dépend jamais de `app`. Dans `core`, les modules s'appellent directement, comme des packages Go.

### Correspondance des fichiers

| Go | Rust (`crates/core/src/`) | Fiche |
|---|---|---|
| `internal/core/{db,migrate,config}.go` | `db.rs`, `paths.rs` | 02 |
| `internal/settings/` | `settings.rs` | 02 |
| `internal/core/{models,book_repo,author_repo,series_repo,tag_repo,search}.go` | `models.rs`, `books.rs`, `search.rs` | 03 |
| `internal/core/{reading_repo,smart_shelf,counts,stats}.go` | `reading.rs`, `shelves.rs`, `snapshot.rs` | 04 |
| `internal/formats/epub/` | `formats/epub/{mod,opf,write}.rs` | 07 |
| `internal/formats/pdf/`, `formats/thumbnail.go` | `formats/pdf/{mod,cover}.rs`, `formats/thumbnail.rs` | 08 |
| `internal/library/` | `library/{mod,import,organize,cover,remote_path,scan}.rs` | 09 |
| `cmd/app/{catalog,metadata_service,trash}.go` | `catalog/{mod,edit,quick_edit}.rs`, `trash.rs` | 11, 13 |
| `internal/content/`, `internal/core/content_repo.go` | `content/{extract,index,search}.rs` | 15 |
| `cmd/app/smart_shelves.go` | `shelves.rs` | 16 |
| `internal/opds/` | `opds/{mod,feed,server}.rs` | 17 |
| `internal/calibre/` | `calibre/{protocol,session,server,metadata}.rs` | 18 |
| `internal/device/`, `cmd/app/calibre_service.go` | `device.rs`, `device_sync.rs` | 19 |
| `internal/koreader/`, `cmd/app/koreader_service.go` | `koreader.rs`, `koreader_sync.rs` | 20 |
| `internal/koreaderstats/`, `cmd/app/stats_service.go` | `koreader_stats.rs`, `dashboard.rs` | 21 |
| `internal/metadata/` | `metadata/{mod,google,openlibrary,bnf}.rs` | 22 |
| `internal/{gutenberg,standardebooks}/`, `cmd/app/gutenberg_service.go` | `discover/{mod,gutenberg,standard_ebooks}.rs` | 23 |
| `cmd/app/watch_folder_service.go` | `watch_folder.rs` | 24 |

## 4. Données

### Fichiers partagés avec la version Go (format à ne pas changer)

Dossier de configuration : `~/Library/Application Support/reliure`, `%AppData%\reliure`, `~/.config/reliure`.

| Fichier | Contenu |
|---|---|
| `library.db` | SQLite, WAL, version dans `schema_version` |
| ~~`settings.json`~~ | remplacé par la table `setting` (migration 0009) ; lu une fois pour l'import |
| `covers/<id>.jpg` | vignettes de 400 px |
| `devices/<nom>.json` | inventaire par liseuse (schéma v1) |
| `reading_stats.json` | statistiques de lecture en cache |
| `gutenberg/pg_catalog.csv`, `standardebooks/repos.json` | catalogues |
| `Library/` | livres copiés (dossier par défaut) |

Conséquence : **aucune migration nouvelle avant la fiche 27.** Un schéma changé côté Rust casserait le retour au Go.

### La `Library`

```rust
/// Everything the UI shows about the books, loaded in one go and never modified.
pub struct Library {
    pub books: Vec<Book>,                       // sorted by title key
    pub by_id: HashMap<i64, usize>,
    pub reading: HashMap<i64, ReadingState>,
    pub annotation_counts: HashMap<i64, usize>,
    pub authors: Vec<Group>,                    // sorted by displayed name
    pub series: Vec<Group>,
    pub tags: Vec<Group>,
    pub shelves: Vec<SmartShelf>,
}
pub struct Group { pub id: i64, pub name: String, pub key: String, pub count: usize }
```

Les vues travaillent sur des `Vec<i64>` ou des indices, jamais sur des copies de `Book`.
Ce qui n'est **pas** dedans : le texte des livres (`content_fts`), le texte des annotations, les statistiques KOReader.

### État de l'app

`AppData` est un global GPUI, sur le modèle de `paraige-rs/crates/app/src/app_state.rs` :

```rust
pub struct AppData {
    pub db: Arc<Db>,
    pub library: Arc<Library>,
    pub settings: Settings,
    pub version: u64,          // +1 à chaque Library publiée
    pub device: DeviceStatus,  // fiche 19
    pub opds: OpdsStatus,      // fiche 17
    pub import: Option<ImportProgress>,
    notices: Vec<Notice>,
}
```

- `run_write(cx, job)` : exécute `job(&Db)` dans `cx.background_executor()`, puis recharge la `Library` ; une erreur devient une notification.
- `reload(cx)` : seule la dernière demande est publiée.
- Ne jamais toucher au global quand rien ne change : les observateurs se relanceraient en boucle.

### Base

`Db { path, conn: Mutex<Connection> }` avec `read(|conn| …)` et `write(|tx| …)`. Une seule connexion. Garder le verrou **court** : pas de lecture de fichier, de réseau ni d'image sous le verrou.

## 5. Conventions Rust

Le code doit se lire comme du Go typé.

| Go | Rust ici |
|---|---|
| `struct` + méthodes | pareil, champs `pub` |
| `if err != nil { return err }` | `?`, avec `.context("…")` si le message aide |
| `error` | `anyhow::Result<T>` ; un `enum` seulement si l'appelant distingue les cas |
| « introuvable » (`found bool`) | `Option<T>` |
| interface avec un seul usage | fonction ou struct concrète |
| interface à plusieurs implémentations fixes (formats, sources) | `enum` + `match` |
| interface créée pour les tests | données en paramètre, ou `rusqlite` en mémoire |
| goroutine de serveur | `std::thread` |
| goroutine lancée par l'UI | `cx.background_executor().spawn` |
| `sync.WaitGroup` + workers | `std::thread::scope` |
| `chan` | `std::sync::mpsc`, ou `async_channel` si l'UI écoute |
| `context.Context` | `Arc<AtomicBool>` d'annulation, ou un délai |
| `defer` | `Drop` des types existants, ou bloc explicite |
| `nil` slice, `map[K]V` | `Vec::new()`, `HashMap<K, V>` |
| `time.Time` | `jiff::Timestamp` |

**Règles**

- Les structs possèdent leurs données : **pas de durée de vie dans une struct**. Paramètres empruntés (`&str`, `&Path`, `&[T]`), retours possédés. Cloner ou partager avec `Arc` plutôt que compliquer.
- Un trait seulement avec au moins deux implémentations réelles **et** si un `match` ne suffit pas.
- Interdits sans justification au journal : `unsafe`, macros maison, `Rc<RefCell<…>>`, `async` hors de la frontière GPUI, `unwrap()` hors tests, `panic!` prévisible, fichier de plus de ~600 lignes.
- Itérateurs quand c'est plus clair ; une boucle `for` est très bien.
- Code et commentaires en **anglais**, fiches en français, textes affichés par `tr("…")`. Un commentaire dit *pourquoi*.
- Chemins : `Path`/`PathBuf`, jamais de `/` en dur, sauf les chemins **distants** de la liseuse, toujours en `/`.

Exemple de style attendu :

```rust
/// Clears the reading state of a book, or replaces it.
pub fn set_reading_state(db: &Db, book_id: i64, update: &ReadingUpdate) -> Result<()> {
    if update.clear {
        return db.write(|tx| reading::delete_state(tx, book_id));
    }
    let previous = db.read(|conn| reading::state(conn, book_id))?.unwrap_or_default();
    let next = apply_update(previous, update);
    db.write(|tx| reading::upsert_state(tx, book_id, &next))
}
```

## 6. Conventions d'UI

- **Une page = une struct** qui garde un modèle d'affichage déjà calculé. `render()` ne trie, ne filtre et ne lit rien : il dessine.
- La page s'abonne avec `cx.observe_global::<AppData>` et ne recalcule que si `version`, la langue ou ses filtres ont changé.
- Travail de plus de quelques millisecondes : en arrière-plan. Garder la `Task` dans un champ ; la remplacer annule la précédente (recherche avec délai de 200 ms).
- Couleurs : `cx.theme()` uniquement. Les teintes propres à Reliure (or des étoiles `#f5b301`, statuts, dégradés des couvertures vides) sont dans `ui/palette.rs`.
- Les fonctions d'aide qui prennent `cx` renvoient un type concret (`Div`, `AnyElement`), pas `impl IntoElement` : l'édition 2024 garderait l'emprunt.
- Un `id` unique par élément interactif et par tableau, dérivé de l'id du livre.
- Listes longues : toujours virtualisées (`uniform_list`, `DataTable`).
- Navigation : `enum Route` dans `nav.rs`, historique dans `shell.rs`.
- Dessin d'origine : les `<style>` des composants Svelte (tailles, espacements) et `screenshots/`. On vise la même disposition, pas le pixel près. `1rem` = 16 px.

### Traductions

`tr("clé")` renvoie un `SharedString` ; `tr_args("clé", &[("count", &n)])` remplace les `{count}`. On garde les clés et les `{param}` du Svelte. `{s}` vaut `""` si le nombre est 1, sinon `"s"`.
Un test vérifie que chaque clé existe dans les cinq langues et que chaque `tr("…")` du code existe dans `app.yml`.

## 7. GPUI Kit : où regarder

Le source fait foi :

```bash
R=$(ls -d ~/.cargo/registry/src/index*)
ls $R/gpui-component-1*/src $R/gpui-0.3.0/src $R/gpui-0.3.0/examples
grep -rn "pub fn " $R/gpui-component-1*/src/select.rs
```

Le prototype du 2026-12-21 a résolu `gpui-kit` 1.0.0 et `gpui-component` 1.1.0 ; `Cargo.lock` dit laquelle est utilisée. Paraige (`/Users/alex/dev/agrison/paraige/paraige-rs`) est la meilleure source d'exemples qui marchent :

| Besoin | Fichier de `paraige-rs/crates/app/src/` |
|---|---|
| démarrage, menus, raccourcis | `main.rs` |
| état global, écritures, notifications | `app_state.rs` |
| routes, historique, coquille | `nav.rs`, `shell.rs` |
| thèmes | `themes.rs`, `themes/paraige.json` |
| icônes supplémentaires | `assets.rs` |
| traductions et leurs tests | `i18n.rs` |
| formulaires, listes déroulantes | `ui/forms.rs` |
| confirmations, états vides, notifications | `ui/feedback.rs` |
| sélection au clic, Maj, Cmd | `ui/selection.rs` |
| recherche avec délai, `DataTable` | `pages/transactions.rs` |
| sélecteur de dossier | `pages/import.rs` |
| panneau latéral | `pages/admin_forms.rs` (`open_sheet`) |
| journal, rotation | `logging.rs` |

### API vérifiées

| Besoin | API |
|---|---|
| Fenêtre | `gpui_kit::open_window(options, cx, \|window, cx\| cx.new(…))` renvoie une `Task` |
| Dépôt de fichiers | `.on_drop(cx.listener(\|this, paths: &ExternalPaths, window, cx\| …))`, `.drag_over::<ExternalPaths>(…)`, `paths.paths()` |
| Sélecteur | `cx.prompt_for_paths(PathPromptOptions { files, directories, multiple, prompt })` ; pas de filtre d'extension : filtrer après |
| Mélange fichiers/dossiers | `cx.can_select_mixed_files_and_dirs()` : vrai sur macOS seulement |
| Grille | `uniform_list(id, rows, \|range, window, cx\| …).track_scroll(&handle)` |
| Images | `img(path).image_cache(&entity).object_fit(…).with_fallback(…)` |
| Champ | `InputState::new(window, cx).placeholder(…)`, `InputEvent::{Change, PressEnter { .. }}`, `cx.subscribe_in` |
| Panneau, boîte | `window.open_sheet(cx, …)`, `open_dialog`, `open_alert_dialog`, `push_notification` |
| Étoiles | `Rating::new(id).value(n).max(5).color(…).on_click(…)` |
| Tableau éditable | `TableState::new(delegate, window, cx)` avec `cell_selectable`, `TableEvent::DoubleClickedCell` |

Extraits complets dans [`snippets/`](snippets/) : [`virtual_grid.rs`](snippets/virtual_grid.rs), [`cover_cache.rs`](snippets/cover_cache.rs), [`sort_key_and_sidecar.rs`](snippets/sort_key_and_sidecar.rs).

### Pièges connus

- `extern crate gpui_kit as gpui;` en tête de `main.rs` : les macros de dérivation cherchent `gpui`.
- Une couverture remplacée garde son nom `<id>.jpg` : retirer l'ancienne image du cache, sinon elle reste affichée.
- macOS ne dessine plus une fenêtre cachée : une capture exige une fenêtre au premier plan.
- Icônes : tous les noms Lucide n'existent pas (`Trash`, pas `Trash2`). Les ajouter avec `icon_assets!` dans `assets.rs`.

## 8. Travailler sans risque

`RELIURE_CONFIG_DIR` remplace le dossier de configuration. Préparer une copie, application Go **fermée** :

```bash
SRC="$HOME/Library/Application Support/reliure"; DST=/tmp/reliure-dev
mkdir -p "$DST" && sqlite3 "$SRC/library.db" ".backup '$DST/library.db'"
cp "$SRC/settings.json" "$DST/"; cp -R "$SRC/covers" "$SRC/devices" "$DST/" 2>/dev/null
RELIURE_CONFIG_DIR=$DST cargo run -p reliure
```

**Attention** : `file.path` contient des chemins absolus. La copie pointe donc vers les **vrais livres**. Pour tester renommage, suppression, réécriture d'EPUB ou dossier surveillé, partir d'un dossier **vide** et y importer des livres d'essai, avec `libraryDir` dans ce dossier.
Un agent n'ouvre pas la vraie bibliothèque sans que l'utilisateur l'ait demandé ; les tests automatiques n'utilisent que des données fabriquées.

Autres variables : `RELIURE_START_PAGE` (page ouverte au lancement), `RELIURE_LOG_FILE`.
Ports 8088 et 9090 : fermer la version Go avant de tester OPDS ou la liseuse.

## 9. Budgets de performance

Mesurés en release, sur une bibliothèque synthétique de 10 000 livres (générateur : fiche 25).

| Action | Budget |
|---|---|
| Lancement → grille visible | < 500 ms |
| `Library::load` | < 50 ms |
| Changer de vue, trier, filtrer | < 16 ms |
| Recherche titre/auteur, hors délai de frappe | < 30 ms |
| Défilement de la grille | 60 images/s, sans blocage |
| Mémoire avec 10 000 livres | < 300 Mo, cache de couvertures borné |

Profils Cargo : dev avec `debug = "line-tables-only"` et dépendances en `opt-level = 2` ; release avec `lto = "thin"`, `codegen-units = 1`, `strip = true`.

## 10. Tests

- Porter les tests Go de chaque package avec leurs cas ; garder des noms proches pour comparer (`TestSearchDiacriticsInsensitive` → `search_ignores_accents`).
- Base : `Db::open_in_memory()`. Fichiers : `tempfile::tempdir()`. Réseau : serveur `tiny_http` local ou `TcpListener`, jamais Internet.
- EPUB et PDF fabriqués dans le test, comme en Go.
- Logique d'affichage (filtres, clavier, dispositions) dans des fonctions pures testées sans fenêtre.

## 11. Données personnelles

Jamais de titre de livre, de chemin ni de nom de liseuse au niveau `info` des logs. Le `User-Agent` reste celui du Go, sans information sur l'utilisateur.
