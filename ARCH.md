# Architecture

Reliure est une application de bureau (Rust + GPUI, via `gpui-kit`) qui gère une bibliothèque d'EPUB et de PDF et l'envoie vers une liseuse KOReader. Ce document décrit ce qui existe ; l'historique des décisions est dans [RUST.md](RUST.md) et [docs/port/](docs/port/), le schéma de la base dans [DB.md](DB.md).

## Principes

- **Le métier ne connaît pas l'interface.** Tout vit dans la crate `reliure-core`, qui n'importe pas GPUI et se teste seule. La crate `reliure` (le binaire) ne fait que dessiner et câbler.
- **Du Rust « à la Go ».** Fonctions et structures simples, modules qui s'appellent directement, `anyhow::Result` avec `.context(…)`. Pas de trait ni de générique sans deuxième utilisateur, pas de `unsafe`, pas de macro maison, pas de `Rc<RefCell>`.
- **Rapide.** Toute la bibliothèque est en mémoire (`Library`) : tri, filtre et recherche de titres ne touchent jamais le disque. Mesures sur 10 000 livres : première grille en ~140 ms, ~142 Mo de mémoire, chargement de la bibliothèque 25 ms.
- **La base est la source de vérité**, y compris les réglages. Les fichiers (EPUB, PDF) ne sont modifiés que sur demande.

## Vue d'ensemble

```
                         ┌─────────────── crate reliure (GPUI) ────────────────┐
  actions utilisateur ──▶│ shell + pages  ── lisent ──▶ AppData.library (Arc)  │
                         │      │                          ▲                   │
                         │      └─ tâche en arrière-plan ──┘ reload()          │
                         └──────────────────────────────────────────────────────┘
                                   ▲  AppEvent (async-channel)
  threads : OPDS, Calibre sans fil, import, surveillance, indexation
                                   │
                         ┌─────────────── crate reliure-core ──────────────────┐
                         │ catalog, library, device_sync…  ──▶  Db (SQLite)    │
                         └──────────────────────────────────────────────────────┘
```

Une seule boucle à retenir : **une écriture passe par la base, puis on recharge toute la `Library`, puis l'interface se redessine.** Pas de cache à invalider livre par livre.

## Les deux crates

### `reliure-core` (`crates/core/src/`)

| Module | Rôle |
|---|---|
| `db`, `paths`, `settings` | Connexion SQLite unique, migrations embarquées, dossiers de l'application, réglages (table `setting`) |
| `models`, `books`, `relations`, `search`, `collate` | Livres, auteurs, séries, tags ; écriture et recherche FTS5 ; tri insensible à la casse et aux accents |
| `snapshot` | `Library` : tout ce que l'interface affiche, chargé en une fois (voir plus bas) |
| `reading`, `shelves` | Progression, notes, annotations ; étagères intelligentes (règles évaluées en mémoire) |
| `formats` | EPUB (lecture et réécriture de l'OPF), PDF (métadonnées, couverture), vignettes |
| `library` | Import (copie, référence ou dans la base), organisation des dossiers, couvertures, chemin distant (gabarit) |
| `embedded` | Livres stockés dans la base (`file_data`) : stocker, remettre sur le disque, `local_path` (copie extraite au besoin pour ce qui lit le fichier : liseuse, envoi, OPDS, couverture, plein texte, écriture des métadonnées) |
| `catalog` | Opérations qui changent les livres : édition, lot, édition rapide, suppression, métadonnées en ligne, nouvel emplacement d'un fichier déplacé (`relocate`, `find_moved`) |
| `content` | Extraction du texte, index FTS5 du contenu, recherche dans les livres |
| `opds` | Serveur de catalogue OPDS (`tiny_http`) |
| `calibre` | Protocole « smart device » de Calibre : découverte UDP, session TCP, `SEND_BOOK`, lecture de fichiers |
| `device`, `device_sync` | Inventaire `.reliure` par liseuse, présence des livres, envoi |
| `koreader`, `koreader_sync`, `koreader_stats` | Lecture des fichiers `.sdr` (Lua), fusion de la progression et des annotations, statistiques de `statistics.sqlite3` |
| `dashboard` | Agrégats du tableau de bord |
| `metadata`, `discover` | Google Books, Open Library, BnF ; catalogues Gutenberg et Standard Ebooks |
| `watch_folder` | Dossier surveillé |
| `viewer` | Liseuse intégrée : ouvrir un EPUB pour le lire (`Book` : spine, table des matières, ressources gardées dans l'archive), XHTML → blocs à plat (`document`), sous-ensemble CSS de l'éditeur (`style`), recherche dans le livre (`search`), position et signets (`position`), annotations KOReader retrouvées par leur texte (`annotations`) |

Les modules d'un même dossier (`catalog/`, `calibre/`…) se découpent par sujet, pas par couche. Les tests d'intégration sont dans `crates/core/tests/` avec des EPUB et PDF fabriqués : jamais de vrais livres.

### `reliure` (`crates/app/src/`)

| Fichier ou dossier | Rôle |
|---|---|
| `main.rs`, `startup_error.rs`, `logging.rs` | Démarrage, fenêtre, erreur affichée si la base ne s'ouvre pas |
| `app_state.rs` | Global `AppData` (voir plus bas), évènements, notifications |
| `desktop/` | Reliure dans le système : ligne de commande (`add`, `viewer`), une seule instance par bibliothèque (port local tiré du dossier de configuration + secret, `instance.rs`), entrées « Ajouter à Reliure » / « Lire dans Reliure » : services du Finder (`macos.rs`, `packaging/macos/Info.plist` et `*.lproj`), verbes de l'Explorateur dans `HKCU` (`windows.rs`), fichiers `.desktop` « Ouvrir avec » (`linux.rs`) |
| `shell.rs`, `shell/` | Fenêtre principale : barre latérale, barre d'outils, grille, liste, groupes, import, actions par lot |
| `nav.rs` | Routes, filtres, lignes de la barre latérale, tris : pure logique, testée |
| `book_detail/`, `quick_edit/`, `settings_page/`, `dashboard_page/`, `discover_page/`, `shelf_page/`, `annotations_page.rs` | Les pages |
| `cards.rs`, `cover_cache.rs` | Cartes de livres ; cache LRU de couvertures décodées |
| `reader.rs`, `koreader.rs`, `opds.rs`, `watch.rs`, `indexing.rs` | Câblage des services du cœur à l'interface (liseuse, synchro, OPDS, dossier surveillé, indexation) |
| `viewer/` | Fenêtre de lecture (une par livre) : mesure des blocs et découpe en pages (`page`, `paginate`, pur et testé ; `layout` décide quand mesurer), texte des lignes pour les passages et les lecteurs d'écran (`spoken`), dessin et barre (`render`), panneau de gauche (`side` : table des matières, signets, recherche, annotations), surlignages KOReader (`annotations`), réglages « Aa » (`settings_panel`), reprise (`resume`) |
| `i18n.rs`, `themes.rs`, `assets.rs` | Traductions (`locales/app.yml`, 5 langues), thèmes de couleurs, icônes et images embarquées |

Les couleurs viennent toujours du thème (`cx.theme()`), les textes de `tr()` / `tr_args()`. Un test vérifie que chaque clé utilisée existe dans les cinq langues.

## L'état partagé

### `Library`

```rust
pub struct Library {
    pub books: Vec<Book>,                  // triés par clé de titre
    pub reading: HashMap<i64, ReadingState>,
    pub annotation_counts: HashMap<i64, usize>,
    pub authors: Vec<Group>,               // triés par nom affiché
    pub series: Vec<Group>,
    pub tags: Vec<Group>,
    pub shelves: Vec<SmartShelf>,
    // index par id et clés de tri précalculées (auteur, série)
}
```

Un `Library` est **immuable** une fois publié (`Arc`). Les vues travaillent sur des `Vec<i64>` ou des indices, jamais sur des copies de `Book`. Les tris (`Sorting { by, descending }`) et les filtres sont des fonctions de `Library` : quelques millisecondes sur 10 000 livres. Ne sont pas dedans : le texte des livres, le texte des annotations, les statistiques KOReader (chargés à la demande).

### `AppData` et les évènements

`AppData` est un global GPUI : la base, la `Library` courante, les réglages, un compteur `version`, les notifications. Le dessin ne lit que cela.

- `reload(cx)` charge une nouvelle `Library` sur l'exécuteur d'arrière-plan et ne publie que **la dernière demande** (un numéro de séquence écarte les résultats périmés). Ne jamais toucher au global quand rien ne change : les observateurs se relanceraient en boucle.
- Les threads (OPDS, Calibre, import, surveillance, indexation) parlent à l'interface par un canal `async-channel` : `AppEvent` (`LibraryChanged`, `ImportProgress`, `ReaderConnection`, `Error`…). Plusieurs `LibraryChanged` d'affilée font un seul rechargement.

### Base

`Db { path, conn: Mutex<Connection> }` avec `read(|conn| …)` et `write(|tx| …)` : une seule connexion, WAL, écritures en transaction annulée si la fermeture échoue. Garder le verrou **court** : pas de lecture de fichier, de réseau ni d'image sous le verrou. Les migrations (`crates/core/migrations/`, 0001 à 0010) sont embarquées ; on n'en modifie jamais une déjà appliquée, on en ajoute une.

## Fichiers sur le disque

Dossier de configuration : `~/Library/Application Support/reliure`, `%AppData%\reliure` ou `~/.config/reliure`. La variable `RELIURE_CONFIG_DIR` le remplace (tests, copies de travail).

| Élément | Contenu |
|---|---|
| `library.db` | SQLite : livres, relations, lecture, étagères, index du contenu, statistiques, réglages |
| `covers/<id>.jpg` | Vignettes de 400 px |
| `devices/<nom>.json` | Inventaire local par liseuse (schéma v1), copie de `.reliure` |
| `gutenberg/`, `standardebooks/` | Catalogues téléchargés |
| `Library/` | Livres copiés, rangés par auteur et titre (dossier par défaut ; mode « référence » possible) |

Un `settings.json` d'une ancienne version est lu une seule fois, puis ignoré.

## Flux principaux

### Import
Choix de fichiers, dossier ou glisser-déposer (ou dossier surveillé) → détection du format → métadonnées → déduplication (SHA-256, puis titre et auteur) → copie ou référence → insertion → vignette. Des threads en parallèle, progression par `AppEvent::ImportProgress`, un seul rechargement à la fin ; l'indexation du contenu se fait ensuite en tâche de fond.

### Édition
Le formulaire (une fiche ou un lot, ou le tableau d'édition rapide) appelle `catalog::update_book` : la base d'abord, puis le déplacement des dossiers, avec retour en arrière en cas d'échec. La réécriture de l'OPF dans l'EPUB est une option, désactivée par défaut.

### OPDS (la liseuse tire)
`opds::server` écoute sur un port configurable, sert le catalogue (récents, auteurs, séries, recherche OpenSearch), les fichiers et les vignettes. Chaque requête lit une `Library` à jour.

### Calibre sans fil (le poste pousse)
La liseuse diffuse en UDP ; Reliure répond avec son port TCP ; la session échange des messages JSON préfixés par leur longueur. Seuls les codes nécessaires sont implémentés : informations d'initialisation et de l'appareil, `NOOP`, `SEND_BOOK`, lecture de segments de fichier.

```
Liseuse (KOReader)                  Reliure
  UDP : « je suis là »  ─────────▶  découverte → réponse avec le port TCP
  connexion TCP         ─────────▶  session (thread dédié)
  ◀───────────────────  GET_INITIALIZATION_INFO, GET_DEVICE_INFORMATION, NOOP
  ◀───────────────────  SEND_BOOK (un fichier à la fois) puis `.reliure`
  ◀───────────────────  GET_BOOK_FILE_SEGMENT : `.sdr/metadata.<ext>.lua`, statistics.sqlite3
```

- Le chemin distant de chaque livre vient d'un gabarit global (ou d'un chemin propre au livre) évalué avant l'envoi.
- `.reliure` est un fichier JSON versionné qui relie chaque chemin distant aux ids locaux ; il sert de mémoire de ce qui est sur la liseuse. Il ne contient aucun chemin de la machine.
- La lecture est à sens unique : Reliure lit les fichiers `.sdr` (Lua analysé comme données, jamais exécuté) et fusionne la progression, la note et les annotations vers la base ; elle n'écrit jamais l'état de lecture dans KOReader.
- À la connexion, si les options sont cochées, la synchro de lecture et la récupération des statistiques partent seules.

### Liseuse intégrée
`viewer::open` ouvre une fenêtre par livre (la deuxième demande ramène la première au premier plan). En arrière-plan : `Book::open`, puis `Book::load` du chapitre noté dans `viewer_position` (XHTML analysé en blocs, styles de l'éditeur appliqués, images lues dans l'archive avec leurs dimensions). Sur le fil de l'interface : chaque bloc est mesuré avec `shape_text` de GPUI à la largeur de colonne, `paginate` coupe en pages entre deux lignes, une page dessine des tranches de blocs (boîte rognée, bloc décalé). Mesure et dessin partagent la même description du bloc (`Spec`), donc la hauteur mesurée est la hauteur dessinée. Nouvelle découpe quand la taille de fenêtre, le style ou le chapitre change, en gardant le (bloc, ligne) du haut de page. Un chapitre de plus de 100 Ko de texte : seules les pages autour de la place lue sont mesurées sur le moment, le reste en arrière-plan. Les réglages de lecture sont dans `Settings::viewer` (une clé de la table `setting`) ; la position et les signets dans `viewer_position` et `viewer_bookmark`. La liseuse ne touche jamais `reading_state` (KOReader). Le contenu d'un EPUB est traité comme non fiable : chemins gardés dans l'archive, lectures bornées, liens externes ouverts seulement après confirmation, pas de script ni de réseau. Plan et journal : `VIEWER.md`.

## Tests et vérifications

- `cargo test --workspace` : tests unitaires dans les modules, tests d'intégration du cœur avec des bases en mémoire et des fichiers fabriqués ; serveurs OPDS et Calibre testés sur des sockets locaux.
- `cargo clippy --workspace --all-targets -- -D warnings` et `cargo fmt --all` doivent passer.
- Les essais à l'écran se font sur un dossier jetable (`RELIURE_CONFIG_DIR`), jamais sur la vraie bibliothèque. Variables de développement : `RELIURE_START_PAGE`, `RELIURE_OPEN_BOOK`, `RELIURE_IMPORT`, `RELIURE_START_VIEW`. `RELIURE_EPUB_CORPUS=<dossier>` fait tourner le test ignoré `a_real_corpus_opens_and_reads` (liseuse) sur un corpus choisi par l'utilisateur. L'exemple `make_library` fabrique une bibliothèque synthétique.

## Construire et distribuer

`./build.sh [mac] [linux] [windows]` produit dans `dist/` un `.dmg`, un `.tar.gz`, un `.zip` et `SHA256SUMS` (macOS : `cargo-packager` ; Linux et Windows : `cargo-zigbuild`, avec un correctif du moteur de rendu Direct3D dans `vendor/`). `./release.sh` publie sur GitHub avec `gh`. Il n'y a pas d'intégration continue : on construit en local. Détails dans [docs/port/26-packaging.md](docs/port/26-packaging.md).
