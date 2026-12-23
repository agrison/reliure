# Port de Reliure en Rust + GPUI Kit

Point d'entrée du port. **Toute session commence ici**, que ce soit avec Claude, GPT ou un modèle plus petit.
Les fiches détaillées sont dans [`docs/port/`](docs/port/) ; le programme est à la racine du dépôt . L'ancien programme Go (Wails + Svelte) a été supprimé du dépôt ; il reste dans l'historique git (commit `2b03068` et avant).

## 1. Objectif

Réécrire Reliure (Go + Wails v3 + Svelte) en une application native **Rust + GPUI + GPUI Kit**, sans HTML, CSS ni npm.

- **Mêmes fonctionnalités** qu'aujourd'hui, ni plus ni moins (§4). Le code Go est la spécification.
- **Mêmes données** : la version Rust ouvre la base, les couvertures et les inventaires existants ; les réglages de `settings.json` sont importés une fois. **Décision (2026-12-21) : tous les réglages vivent dans la base** (table `setting`, migration 0009), aucun fichier JSON accessoire. Conséquence : une base passée par la version Rust n'est plus ouvrable par le Go (schéma plus récent).
- **Rapide** (budgets dans [00-architecture](docs/port/00-architecture.md) §9) et **lisible** : du « Rust à la Go ».
- Fait : `rust/` est remonté à la racine ; `go_old/` supprimé le 2026-12-23 (fiche 27).

## 2. Décisions

| Sujet | Décision | Pourquoi |
|---|---|---|
| UI | `gpui-kit` 1.0 (GPUI 0.3 + gpui-component 1.0) | Même pile que Paraige, déjà éprouvée |
| Organisation | 2 crates : `reliure-core` (métier, sans UI) et `reliure` (app) | Tests rapides ; un mode headless reste possible |
| Données en mémoire | Toute la bibliothèque est chargée dans un `Library` immuable (`Arc`) | Tri, filtres, étagères et compteurs instantanés, sans SQL. Mesuré : ~6 ms pour lire 10 000 livres (prototype, base en mémoire, release) |
| Base | `rusqlite` `bundled`, **mêmes fichiers de migration SQL** que le Go | Base compatible dans les deux sens |
| Serveurs (OPDS, Calibre) | Threads `std` + `tiny_http` ; pas de tokio | Peu de connexions, code linéaire comme en Go |
| Concurrence → UI | Un `enum AppEvent` envoyé dans un canal `async-channel` | Remplace les events Wails |
| Traductions | `rust-i18n`, un seul `app.yml` généré depuis les `.ts` | Script déjà écrit et testé : `tools/port-i18n.py` |
| Emplacement des fiches | `docs/port/`, pas `RUST/` | macOS ne distingue pas `RUST/` de `rust/` |

Une décision se change en modifiant ce tableau **et** le journal (§8), jamais en silence.

## 3. Protocole de session

**Au début**

1. Lire ce fichier, puis [00-architecture](docs/port/00-architecture.md) en entier.
2. Prendre la première fiche ⬜ du §7 dont les dépendances sont ✅. S'il y a une fiche 🟨, la finir d'abord : son état est dans le journal.
3. Lire les fichiers Go que la fiche cite, **et leurs tests**. En cas de désaccord entre la fiche et le Go, **le Go a raison**, sauf pour les points du §9.
4. Pour l'UI : le skill `/gpui-kit:gpui-kit` s'il est installé (il ne l'est pas sur ce Mac au 2026-12-21 ; `/plugin marketplace add longbridge/gpui-kit` puis `/plugin install gpui-kit@gpui-kit`). Sans lui, ou avec GPT : lire le source des crates (00-architecture §7).

**Pendant**

- Une fiche = une session. Ne pas commencer la suivante « tant qu'on y est ».
- Les extraits GPUI des fiches sont indicatifs ; le source du crate fait foi.
- Si la fiche est fausse ou incomplète : prendre la solution la plus simple, **corriger la fiche**, le noter au journal.
- Ne pas modifier le programme Go. Un bug trouvé côté Go va au §9.
- Travailler sur une **copie** de la bibliothèque (`RELIURE_CONFIG_DIR`, voir 00-architecture §8), jamais sur la vraie.

**Avant de dire « terminé »** (depuis `rust/`)

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"   # le Rust de Homebrew est trop vieux
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Puis lancer l'app et suivre la checklist de la fiche, en thème **clair et sombre**. Ce qui n'a pas pu être vérifié est écrit tel quel au journal.

**À la fin**

1. Mettre à jour le statut et la date au §7, et cocher les lignes concernées du §5.
2. Ajouter une entrée en haut du journal (§8).
3. Proposer un message de commit. **Ne commiter que si l'utilisateur le demande.**

**Si la session s'arrête en cours de route** : statut 🟨, et au journal ce qui est fait, ce qui reste et la prochaine action précise. L'autre modèle n'a que ces fichiers pour reprendre.

## 4. Périmètre

**Dans le port** : tout ce que fait l'application Go aujourd'hui, y compris les changements non commités du 2026-12-21 (`internal/core/reading_repo.go`, `cmd/app/koreader_service.go`, `cmd/app/calibre_service.go` : `MergeOutcome`, `StatusRank`, `BestStatus`).

**Hors du port**, parce que le Go ne le fait pas non plus, même si `AGENTS.md` en parle :
hooks de scripting (session 10), annonce mDNS, QR code, icône système, remplacement de couverture par fichier ou presse-papiers, autocomplétion des auteurs, copier/coller multi-cellules dans l'édition rapide.
À discuter après la fiche 27, pas pendant.

**Abandonné** : `Ping`, `ProbeReadingStats` (exploratoire, inutilisé par l'UI), Wails, Svelte, npm.

## 5. Table de parité

Chaque méthode appelée par l'UI Go, et la fiche qui la porte. À cocher au fil de l'eau ; la fiche 25 vérifie que tout est coché.

| ✓ | Service Go | Méthodes | Fiche |
|---|---|---|---|
| ✅ | Library | `Books`, `BooksByAuthor`, `BooksBySeries`, `BooksByTag`, `BooksByReadingStatus`, `BooksWithout*`, `Authors`, `SeriesList`, `Tags`, `*Groups`, `Stats` | 04, 05, 06 |
| ✅ | Library | `Search`, `SearchScoped` (métadonnées) | 03, 05 |
| ✅ | Library | `Search`, `SearchScoped` (avec recherche dans le contenu) | 15 |
| ✅ | Library | `ChooseAndImport`, `ImportPaths` | 09, 10 |
| ✅ | Library | `Book`, `UpdateBook`, `RemoveBook`, `SetTitleSort`, `SetAuthorSort` | 11, 12 |
| ✅ | Library | `SetReadingState`, `SetReadingRating` | 11, 12 |
| ✅ | Library | `BatchSetSeries`, `QuickEditRows`, `SaveQuickEdits` | 11, 13 |
| ✅ | Library | `RegenerateCovers` | 11, 14 |
| ✅ | Library | `ContentSnippets`, `ContentOccurrences`, `ReindexContent` | 15 |
| ✅ | Library | `SmartShelves`, `SmartShelf`, `SaveSmartShelf`, `DeleteSmartShelf`, `BooksBySmartShelf` | 16 |
| ✅ | Library | `SearchOnlineMetadata`, `ApplyOnlineMetadata` | 22 |
| ✅ | Library | `SearchDiscover`, `SearchGutenberg`, `ImportDiscoverBook`, `ImportGutenbergBook` | 23 |
| ✅ | Settings | `Get`, `ChooseLibraryFolder`, tous les `Set*` | 02, 14 |
| ✅ | OPDS | `Status`, `SetEnabled`, `SetPort` | 17 |
| ✅ | Calibre | `Status`, `SetEnabled`, `BookStates`, `SendBooks` | 18, 19 |
| ✅ | Calibre | `SyncReadingFromDevice` | 20 |
| ✅ | Calibre | `FetchReadingStats` | 21 |
| ✅ | KOReader | `ChooseFolderAndSync`, `Sync`, `ReadingStates`, `StatusCounts`, `AnnotatedBooks` | 20 |
| ✅ | Stats | `Dashboard` | 21 |
| ✅ | WatchFolder | `Status`, `ChooseFolder`, `ClearFolder`, `SetEnabled`, `SetDelaySeconds`, `SetDeleteSource` | 24 |

## 6. Jalons

| Jalon | Fiches | On peut… |
|---|---|---|
| M0 Fondations | 01–02 | ouvrir une fenêtre traduite, à thème, branchée sur la base |
| M1 Consultation | 03–06 | parcourir et chercher dans sa bibliothèque existante |
| M2 Gestion | 07–14 | importer, éditer, noter, régler : utilisable au quotidien sans liseuse |
| M3 Liseuse | 15–21 | étagères, contenu, OPDS, envoi, progression, statistiques |
| M4 En ligne | 22–24 | métadonnées, Découvrir, dossier surveillé |
| M5 Bascule | 25–27 | livrer, puis supprimer le Go |

## 7. Statut

⬜ à faire · 🟨 en cours · ✅ fait · ⏸️ bloqué (raison au journal). Taille : S, M, L (relative).

| # | Fiche | Taille | Dépend de | Statut | Date |
|---|---|---|---|---|---|
| 00 | [Architecture et conventions](docs/port/00-architecture.md) | – | – | 📘 à lire | 2026-12-21 |
| 01 | [Démarrage : workspace, fenêtre, thème, traductions](docs/port/01-bootstrap.md) | M | – | ✅ | 2026-12-21 |
| 02 | [Base, migrations, réglages](docs/port/02-database-settings.md) | M | 01 | ✅ | 2026-12-21 |
| 03 | [Livres : écriture et recherche](docs/port/03-books.md) | M | 02 | ✅ | 2026-12-21 |
| 04 | [Lecture, étagères et `Library` en mémoire](docs/port/04-library-snapshot.md) | M | 03 | ✅ | 2026-12-21 |
| 05 | [État de l'app, barre latérale, barre d'outils](docs/port/05-shell.md) | L | 04 | ✅ | 2026-12-21 |
| 06 | [Grille, liste, groupes, couvertures](docs/port/06-book-grid.md) | L | 05 | ✅ | 2026-12-21 |
| 07 | [EPUB : lecture et écriture](docs/port/07-epub.md) | L | 01 | ✅ | 2026-12-21 |
| 08 | [PDF et vignettes](docs/port/08-pdf-thumbnails.md) | M | 07 | ✅ | 2026-12-21 |
| 09 | [Import](docs/port/09-import.md) | M | 03, 08 | ✅ | 2026-12-21 |
| 10 | [Import dans l'UI](docs/port/10-import-ui.md) | S | 06, 09 | ✅ | 2026-12-21 |
| 11 | [Opérations sur les livres](docs/port/11-catalog.md) | L | 04, 09 | ✅ | 2026-12-21 |
| 12 | [Fiche du livre](docs/port/12-book-detail.md) | L | 06, 11 | ✅ | 2026-12-21 |
| 13 | [Édition par lot et édition rapide](docs/port/13-quick-edit.md) | L | 11, 12 | ✅ | 2026-12-21 |
| 14 | [Page Réglages](docs/port/14-settings-page.md) | M | 05, 11 | ✅ | 2026-12-21 |
| 15 | [Recherche dans le contenu](docs/port/15-content-search.md) | L | 08, 12, 14 | ✅ | 2026-12-21 |
| 16 | [Étagères intelligentes](docs/port/16-smart-shelves.md) | M | 06 | ✅ | 2026-12-21 |
| 17 | [Serveur OPDS](docs/port/17-opds.md) | M | 04, 14 | ✅ | 2026-12-21 |
| 18 | [Protocole Calibre sans fil](docs/port/18-calibre-protocol.md) | L | 02 | ✅ | 2026-12-21 |
| 19 | [Liseuse : inventaire et envoi](docs/port/19-device.md) | L | 06, 14, 18 | ✅ | 2026-12-22 |
| 20 | [Progression KOReader et annotations](docs/port/20-koreader-sync.md) | L | 12, 19 | ✅ | 2026-12-22 |
| 21 | [Statistiques et tableau de bord](docs/port/21-dashboard.md) | L | 19, 20 | ✅ | 2026-12-22 |
| 22 | [Métadonnées en ligne](docs/port/22-online-metadata.md) | L | 12 | ✅ | 2026-12-22 |
| 23 | [Découvrir](docs/port/23-discover.md) | M | 10 | ✅ | 2026-12-22 |
| 24 | [Dossier surveillé](docs/port/24-watch-folder.md) | S | 10, 14 | ✅ | 2026-12-22 |
| 25 | [Parité et performances](docs/port/25-parity.md) | M | 01–24, 28 | 🟨 | 2026-12-22 |
| 26 | [Paquets macOS, Windows, Linux](docs/port/26-packaging.md) | M | 25 | 🟨 | 2026-12-22 |
| 27 | [Bascule : `rust/` à la racine, fin du Go](docs/port/27-switchover.md) | M | 26 | 🟨 | 2026-12-22 |
| 28 | [Thèmes de couleurs supplémentaires (comme Paraige)](docs/port/28-themes.md) | S | 01, 14 | ✅ | 2026-12-22 |
| 29 | [Changer l'emplacement d'un fichier](docs/port/29-relocate.md) | S | 11, 12, 14 | 🟨 | 2026-12-23 |
| 30 | [Livres stockés dans la base](docs/port/30-embedded.md) | L | 09, 11, 29 | 🟨 | 2026-12-23 |

Les fiches 07, 08 et 18 n'ont pas besoin de l'UI : elles conviennent bien à un petit modèle ou à une fin de quota.

## 8. Journal

Une entrée par session, la plus récente en haut.

```
### AAAA-MM-JJ — Fiche NN — (Claude | GPT | …)
- Fait :
- Écarts par rapport à la fiche :
- Non vérifié :
- Prochaine étape :
```

### 2026-12-23 — Menus du gestionnaire de fichiers et instance unique — Claude (Opus 5.5)
- Demandé par l'utilisateur : « Ajouter à Reliure » et « Lire dans Reliure » depuis le Finder, traduits, et sur Windows / Linux si possible. Module `crates/app/src/desktop/`.
- Ligne de commande : `reliure add <fichier>…` (en plus de `viewer`). Une seule Reliure par bibliothèque : la première prend un port local tiré du dossier de configuration (une bibliothèque jetable a le sien) et écrit un secret `instance-secret` (0600) ; un lancement suivant lui passe ses fichiers (ou la fait passer devant) puis s'arrête. Le port pris par un autre programme : on continue seul. Nouveaux `AppEvent` : `ImportFiles`, `ReadFile`, `Activate`.
- macOS : `NSServices` dans `packaging/macos/Info.plist`, noms dans `packaging/macos/<langue>.lproj/ServicesMenu.strings` (copiés dans le paquet par `build.sh` ; un test vérifie qu'ils disent ce que dit `app.yml`), fournisseur Objective-C dans `desktop/macos.rs` (objc2, déjà utilisé par GPUI). Windows : verbes dans `HKCU\Software\Classes\SystemFileAssociations\.epub|.pdf\shell` (crate `windows-registry`, déjà dans le Cargo.lock), réécrits à chaque démarrage dans la langue de l'interface. Linux : `reliure-add.desktop` et `reliure-read.desktop` dans `~/.local/share/applications`, noms dans les 5 langues.
- Vérifié : tests (argument, passage à l'instance avec le bon secret seulement, ports, traductions). Sur une bibliothèque jetable : `reliure add` avec Reliure ouvert rend la main en 0,01 s et le livre est importé ; à froid, Reliure s'ouvre et importe ; `reliure` relancé passe la première devant.
- Non vérifié : les services du Finder (il faut le paquet installé, qui ouvrirait la vraie bibliothèque), le menu de l'Explorateur et « Ouvrir avec » sous Linux (pas de machine). Si « Lire dans Reliure » lance Reliure à froid, la fenêtre de la bibliothèque s'ouvre aussi.

### 2026-12-23 — Fiches 29 et 30 : emplacement des fichiers, livres dans la base (🟨) — Claude (Opus 5.5)
- Demandées par l'utilisateur. Fait ce que disent les deux fiches.
- 29 : `catalog::relocate` (même format, chemin libre, empreinte relue, `changed` si le contenu diffère), `missing`, `find_moved` (même nom et taille, l'empreinte départage, rien d'écrit) et `apply_moved` (une transaction). Fiche du livre : carte de fichier dans `book_detail/files.rs` (sortie de `sections.rs`), bordure et message rouges si introuvable, « Changer l'emplacement… ». Réglages, Bibliothèque : carte « Emplacement des fichiers » (`settings_page/storage.rs`), « Retrouver des fichiers déplacés… ». `books::file`, `file_at`, `update_file`.
- 30 : migration `0013_file_data.sql`, module `embedded` (BLOB brut, lecture et écriture par morceaux de 1 Mo avec `blob_open`, fonctionnalité `blob` de rusqlite ; chemin `reliure-db:<id>/<nom>` ; `local_path` avec cache `<config>/cache/embedded/<id>-<empreinte>.<format>` vidé au démarrage ; `embed`, `extract`, `store_back`, `embed_all`, `extract_all` + `VACUUM`). Branché partout où le fichier est lu : liseuse (copie résolue en arrière-plan), envoi KOReader (`send_books` prend la base), OPDS, couverture, plein texte, écriture des métadonnées (écrite dans la copie puis remise dans la base), dossier surveillé. Supprimer un livre stocké envoie une copie (sous son nom) à la corbeille, comme les autres. Mode d'import `Embed` (« Dans la base ») : l'original de l'utilisateur n'est jamais supprimé, même s'il est dans le dossier de la bibliothèque. Fiche du livre : « Stocker dans la base » / « Remettre sur le disque » ; Réglages : troisième mode, « Tout stocker dans la base » / « Tout remettre sur le disque » avec progression, nombre et taille des livres stockés.
- Tests : `tests/relocate.rs` (3), `tests/embedded.rs` (6 : aller-retour de 3,5 Mo à l'identique, dossiers vides retirés, copie réutilisée, fichier de l'utilisateur gardé, métadonnées dans un fichier stocké, corbeille et cascade, import en mode base, tout stocker / tout remettre). Les tests ont trouvé un vrai défaut, corrigé : la copie extraite était reconnue à son numéro et sa taille seulement (une copie périmée pouvait resservir) ; elle porte maintenant l'empreinte, et s'écrit par un fichier temporaire à elle. fmt, clippy, 362 tests OK.
- Écarts : base64 écarté (un tiers plus gros, sans intérêt dans SQLite). Le mode « Dans la base » garde le dossier de la bibliothèque, qui sert à « Remettre sur le disque ». « Découvrir » importe toujours en mode copie (inchangé).
- Non vérifié à l'écran : toute l'interface des deux fiches (l'utilisateur se servait de la machine). À regarder : carte de fichier (introuvable, boutons), sélecteurs de fichier et de dossier, carte des Réglages et sa progression, mode d'import, un livre stocké ouvert dans la liseuse et envoyé à KOReader.
- Prochaine étape : vérification à l'écran ; copier une bibliothèque `library.db` en mode WAL demande de fermer Reliure avant (à dire dans l'aide si l'utilisateur veut).

### 2026-12-22 — Fiche 27 : bascule à la racine (🟨) — Claude (Sonnet 5.5)
- Sur demande explicite de l'utilisateur (« déplace le Go dans `go_old`, mets le Rust à la racine ») : tout le contenu de `rust/` est maintenant à la racine ; le Go (`cmd/`, `internal/`, `frontend/`, `go.mod`, `go.sum`, `Taskfile.yml`, `build-all.sh`, `build/`, `bin/`, `.task`, ainsi que l'ancien `README.md`, `ARCH.md`, `AGENTS.md` et `.gitignore`) est dans `go_old/`, **rien n'est supprimé**. `.gitignore` : celui du Rust + les règles Go préfixées par `go_old/`. Liens `rust/docs/port/…` → `docs/port/…` dans `RUST.md`, les fiches, `build.sh`, `release.sh`, `Cargo.toml`.
- Laissés en place : `DB.md` (le schéma n'a pas changé), `screenshots/` (à refaire), fichiers personnels (`app`, `out*.md`, `rewrite*.py`, `test.py`, `run.sh`, PDF, `__pycache__`).
- `ARCH.md` réécrit pour le Rust (l'ancien est dans `go_old/ARCH.md`) : principes, les deux crates module par module, `Library` / `AppData`, fichiers sur disque, flux (import, édition, OPDS, Calibre sans fil), tests, construction.
- Captures d'écran ajoutées dans `screenshots/` (library-grid, library-by-author, fulltext-search, dashboard-overview, dashboard-reading) et incluses dans `README.md` ; la mention « annoncé par Bonjour » est retirée du README (aucune annonce mDNS dans le code Rust).
- Reste à faire : (captures faites) d'écran, vérification en clone neuf (`cargo test --workspace`, `./build.sh`), commentaires du code qui citent des fichiers Go, suppression finale de `go_old/` quand l'utilisateur le décidera.
- 2026-12-23, sur demande de l'utilisateur : `go_old/` supprimé (il reste dans l'historique git), règles `go_old/` retirées de `.gitignore` et de `AGENTS.md` ; anciennes captures de la version Go retirées de `screenshots/` (seules restent celles du README) ; commentaires et noms de tests qui citaient le Go, Svelte ou des fichiers `*_test.go` réécrits pour dire la contrainte elle-même (clé des annotations qui ne doit pas changer, inventaire sur la liseuse…). Reste : vérification en clone neuf.

### 2026-12-22 — Fiche livre : fenêtre déplaçable et boutons en icônes — Claude (Sonnet 5.5)
- Bug : avec la fiche d'un livre ouverte (panneau de droite, `open_sheet`), impossible de déplacer la fenêtre. Cause : le voile du panneau couvre la barre de titre, et sa zone de déplacement (`WindowControlArea::Drag`) ne fait rien sous macOS (l'application gère elle-même le déplacement : `app_owns_titlebar_drag`). Correctif dans `shell.rs` (`sheet_drag_strip`) : écouteur souris de toute la fenêtre qui appelle `start_window_move` quand on glisse la bande de 34 px alors qu'un panneau est ouvert. Vérifié à l'écran : la fenêtre suit un glisser de (−300, −150) avec le panneau ouvert. Un simple clic sur la bande ferme toujours le panneau (comportement du voile).
- Tableau de bord : les onglets Lecture et Calendrier sont fusionnés en un seul onglet « Lecture » (qui garde le nom de l'ancien). Disposition : tuiles ; à gauche « Par jour de la semaine » avec l'activité de lecture (calendrier) dessous, à droite « Par heure de la journée » ; tout en bas, sur une ligne, « Livres les plus lus » et « Livres lus par mois ». Clé de traduction `dashboard.tab.calendar` supprimée. Vérifié à l'écran avec des statistiques fictives (fabriquées dans un dossier jetable).
- Tri des livres choisissable, dans les deux sens : « Tous les livres » (Titre, Auteur, Série, Ajout récent) et les statuts En cours / Terminés / Abandonnés (les mêmes + Dernière lecture, qui reste l'ordre par défaut). Cliquer sur la clé en cours inverse le sens (flèche ↑ / ↓ sur le bouton) ; une autre clé repart dans son sens habituel (noms A→Z, dates récentes d'abord). Valable en grille comme en liste. Le choix est remis à zéro quand on change de vue. Côté cœur : `Sorting { by, descending }`, `Library::all_by` / `sorted_by`, clé `Series` (livres sans série toujours à la fin) et `LastRead`. Test `every_key_can_be_reversed`. Vérifié à l'écran en liste (Série, puis Série décroissant).
- Tuiles des auteurs, séries et tags : plus de marge intérieure (`px_4`, `py_2`, hauteur 90 au lieu de 76) ; le texte ne touche plus les bords. Vérifié à l'écran sur les séries.
- Boutons de l'en-tête de la fiche (« Chercher dans le livre », « Métadonnées en ligne », « Modifier ») : icônes avec info-bulle (loupe, globe, crayon) au lieu de libellés coupés ; en édition, « Annuler » reste en texte. Note : la fiche garde un second bouton « Métadonnées en ligne » (texte) sous la couverture.

### 2026-12-22 — Fiches 25 et 26 : mesures à l'écran, plus de CI GitHub — Claude (Sonnet 5.5)
- Décision de l'utilisateur : **pas de CI GitHub**. Comme Paraige, `./build.sh` en local puis `./release.sh` pour pousser la release. `.github/workflows/rust.yml` supprimé. L'utilisateur a vérifié sur sa liseuse la synchro automatique et la récupération des statistiques (OK).
- Mesures, release, cette machine, 2026-12-22, 10 000 livres synthétiques, fenêtre affichée : **lancement → premier rendu de la grille 135 à 147 ms** (budget 500 ; mesuré par un chronomètre temporaire retiré ensuite) ; **mémoire 141 à 143 Mo** (budget 300) ; défilement : 0,36 s de CPU pour 60 coups de molette sur 14 s, donc très loin de saturer un cœur (le nombre d'images par seconde n'est pas mesuré directement).
- Robustesse : deux instances lancées sur le même dossier de configuration démarrent toutes les deux, sans erreur ni blocage (un test plus poussé, écritures concurrentes, n'a pas été fait). Allemand à la taille minimale de la fenêtre (880 × 560) : barre latérale, onglets des Réglages et barre d'outils de la bibliothèque ne débordent pas.
- Toujours non fait : import de 500 EPUB comparé au Go, WiFi coupé pendant un envoi, disque plein ou débranché, navigation au clavier, clair/sombre sur toutes les pages, aspect des six thèmes, essai de quelques jours sur la vraie bibliothèque après sauvegarde, `.app` en double-clic, Windows et Linux, `release.sh` (jamais lancé).
- Prochaine étape : vérifications manuelles de l'utilisateur ; fiche 27 seulement sur son accord.

### 2026-12-22 — Synchro KOReader à la connexion, un seul bloc de réglages, onglets du tableau de bord — Claude (Sonnet 5.5)
- Réglages : un seul bloc « Lecture (KOReader) » avec deux cases : « À la connexion de la liseuse, synchroniser la progression et les annotations » (nouveau réglage `koreader_sync_on_connect`, désactivé par défaut) et « …récupérer les statistiques de lecture » (`reading_stats_enabled`, déjà là), les boutons « Synchroniser depuis … » et « Récupérer les statistiques » côte à côte, le dossier de sidecars, le dernier résumé. L'ancien bloc « Statistiques de lecture » est supprimé.
- Connexion : 2 s après la connexion (`reader.rs`), `koreader::on_connect` lit les sidecars si la case est cochée, puis récupère les statistiques si l'autre l'est (en chaîne : une seule tâche à la fois sur la connexion). Silencieux quand aucun livre envoyé n'a de sidecar ; une erreur est toujours signalée. **Vérifié par l'utilisateur sur sa liseuse (PaperWhite 6)** : synchro automatique à la connexion et récupération des statistiques OK.
- Tableau de bord : quatre onglets : Vue d'ensemble (chiffres, lecture, notes, ajouts récents), Collection (contenu indexé, formats, langues, auteurs, tags, ajouts par mois), Lecture et Calendrier (statistiques KOReader, visibles seulement si elles ont été récupérées ; retour à la vue d'ensemble si elles disparaissent). Vérifié à l'écran avec des statistiques fabriquées. Clés de traduction `dashboard.tab.*` (5 langues).
- Réglages : nouvel onglet « KOReader » (après Bibliothèque) qui regroupe le modèle de chemin d'envoi (carte « Chemin sur la liseuse », ex-« Chemin KOReader ») et la carte « Synchronisation » (ex-« Lecture (KOReader) »). Les cartes quittent l'onglet Bibliothèque. Vérifié à l'écran.
- Fait : fmt, clippy `-D warnings`, tests verts.

### 2026-12-22 — Statistiques sans mention « expérimental » ; fin des listes visible partout — Claude (Sonnet 5.5)
- L'utilisateur confirme que la récupération des statistiques fonctionne : titre « (expérimental) » retiré et texte d'aide réécrit (plus de « ce test vérifie… »), 5 langues ; clés `settings.stats.probe`, `probing`, `found` supprimées (inutilisées).
- Défilement : au-delà de `fill()` (Réglages, Tableau de bord, Découvrir, Annotations, Étagères, Édition rapide), les grilles de livres et de groupes (auteurs, séries, tags) finissaient collées au bas de la fenêtre, la dernière ligne de légendes coupée (légende plus haute que la hauteur fixe des lignes). `with_bottom_margin()` dans `shell/views.rs` (20 px). Vérifié à l'écran, en bas de liste : Réglages, Tableau de bord, Édition rapide, Séries, fiche livre (panneau de droite) ; grille des livres vue partiellement (fenêtre recouverte par une autre). Non revu : Découvrir, Étagères, Tags, Auteurs, liste (vue « liste »), dialogue des métadonnées en ligne.
- Remarque : la fiche livre affiche deux boutons « Métadonnées en ligne » (en-tête et sous la couverture).

### 2026-12-22 — Retours d'essai sur la vraie liseuse — Claude (Sonnet 5.5)
- Retour de l'utilisateur : Calibre (connexion Kindle/KOReader PaperWhite 6) et synchro KOReader fonctionnent avec la base réelle (déjà migrée par Rust : le retour au Go n'est plus possible). Logo : l'ancienne version (livre ouvert plat) est gardée. Freeze de Découvrir : non reproduit, reporté.
- Bug corrigé : statistiques de lecture « Introuvable (aucun des 7 chemins testés) ». Cause : `Session::get_file` refuse les segments `..` (durcissement du port) alors que les 5 chemins candidats sur 7 en contiennent ; Go ne validait rien pour cette sonde. Ajout de `Session::get_file_above_inbox` (segments `..` permis, mais ni vide, `.`, `\`, `:` ni caractère de contrôle ; lecture seule) utilisée seulement par `koreader_stats::find` ; `get_file` reste strict. Test unitaire des chemins. **Non vérifié sur la liseuse** : à retester.
- Réglages : barre de défilement verticale (`overflow_y_scrollbar` de gpui-component). Vraie cause du « je ne vois jamais la fin du contenu » : les pages (`size_full()`) étaient posées directement sous la barre d'outils du `Shell`, donc aussi hautes que toute la zone et débordant d'autant sous la fenêtre. Corrigé dans `shell.rs` (`fill()` : conteneur `flex_1 min_h_0` pour Réglages, Tableau de bord, Découvrir, Annotations, Étagères, Édition rapide). Vérifié à l'écran sur Réglages (fin du dernier encart visible avec sa marge) ; **les autres pages ne sont pas revues à l'écran**.
- Fait : fmt, clippy `-D warnings`, 316 tests verts.

### 2026-12-22 — Fiche 26 (scripts prêts, rien publié) — Claude (Sonnet 5.5)
- Fait : repris de Paraige, adaptés à Reliure (un seul binaire, pas de serveur d'assistant, pas de SQLCipher) : `rust/build.sh` (`./build.sh [mac] [linux] [windows] [--skip-checks]` : fmt + clippy + tests, puis `dist/Reliure-X.Y.Z-macos-arm64.dmg`, `…-linux-x86_64.tar.gz`, `…-windows-x86_64.zip`, `SHA256SUMS` ; licences tierces dans chaque paquet ; Linux par `cargo zigbuild` pour glibc 2.31 avec les bibliothèques X11 d'Ubuntu 20.04 vérifiées par SHA-256 ; Windows `x86_64-pc-windows-gnu`), `rust/release.sh` (publication GitHub par `gh`, **jamais lancée** ; dépôt par défaut `agrison/reliure`, tag posé sur le commit local si `rust/` est propre et poussé), `rust/about.toml`, `rust/packaging/{third-party-licenses.sh, compact_licenses.py, release-notes.md, notes/, linux/reliure.desktop, macos/Info.plist}`, `rust/vendor/gpui_renderer_d3d11` (copie patchée de Paraige, version 0.3.0 = celle du `Cargo.lock`, notes dans `RELIURE_PATCH.md`) avec son `[patch.crates-io]` et `exclude = ["vendor"]`, `rust/LICENSE` (MIT, même texte que Paraige, **à confirmer**), métadonnées `cargo-packager` complétées (description, catégorie, macOS 13+), `Info.plist` ajouté : `NSLocalNetworkUsageDescription` et `NSBonjourServices` (`_opds._tcp`), absents de l'ancien `Info.plist` du Go.
- Vérifié : **`./build.sh --skip-checks` va au bout pour les trois plateformes** sur cette machine, y compris la compilation croisée de `rusqlite` (SQLite embarqué), `mlua` (Luau, C++) et `ring`. Contenu contrôlé : `.dmg` avec `Reliure.app` et le lien Applications, `Info.plist` avec la description du réseau local, signature ad hoc ; archive Linux avec `reliure`, `.desktop`, icône, licences ; zip Windows avec `reliure.exe` (sous-système Windows), licences. Binaires nus : macOS 28 Mo, Linux 48 Mo, Windows 31 Mo (Go : 25 Mo macOS, 17 Mo Linux, 18 Mo Windows). Paquets : dmg 14 Mo, tar.gz 21 Mo, zip 13 Mo. Licences : `cargo about` accepte toutes celles du graphe (137 Ko).
- Non vérifié : **lancement du `.app`** par double-clic depuis Applications, de l'exécutable Linux (aucune machine) et de `reliure.exe` (aucune machine) ; l'icône sous Windows et Linux ; la fenêtre d'autorisation du réseau local sous macOS ; `release.sh` (seulement `bash -n`). Décision de l'utilisateur : pas de CI GitHub, build en local et `release.sh`, comme Paraige (le `rust.yml` écrit au départ est supprimé).
- Reste : essais sur Windows et Linux ; signature et notarisation si l'utilisateur fournit un certificat ; rien ne sera publié sans sa demande.

### 2026-12-22 — Fiches 25 (partielle) et 28 — Claude (Sonnet 5.5)
**Fiche 28 — thèmes (✅ côté code)**
- Fait : Premium, Océan et Sable copiés de Paraige dans `themes/reliure.json` (couleurs de « Reliure Light/Dark » inchangées ; les clés en plus, `chart.grid`, `*.foreground`, `scrollbar.*`, sont des clés standard de gpui-component). `ThemePreference` à 6 valeurs (`ALL`, `code`, `from_code` — code inconnu = `System` —, `i18n_key`, `names()` = paire clair/sombre, `mode()`), `apply` les utilise ; `preview` pour les miniatures. Réglages › Apparence : grille de 6 tuiles avec miniature (moitié claire/moitié sombre pour « Système »), choix courant entouré, effet immédiat et enregistré (`settings_page/themes.rs`). `core::settings::THEMES` : `normalize` accepte les six codes. Clés `settings.theme.{premium,ocean,sand}` en 5 langues.
- Vérifié : fmt, clippy, tests (les 5 thèmes se chargent et fusionnent ; codes aller-retour ; tableau clair/sombre ; correspondance codes ↔ réglage).
- Non vérifié : **tout l'aspect** (écran verrouillé) : les six thèmes d'un clic, lisibilité des étoiles, statuts, calendrier et barres du tableau de bord dans Premium/Océan/Sable, suivi en direct du thème de l'OS.

**Fiche 25 — parité et performances (🟨, ce qui s'automatise)**
- Fait : `grep "port: fiche"` ne donne plus rien (la dernière case désactivée, le dossier surveillé, est branchée). Clés d'`app.yml` inutilisées listées : la plupart sont dynamiques (`month.N`, `month.full.N`, `weekday.short.N`, `detail.role.*`) ; **trois oublis corrigés** (`toast.metadataSaved` à l'enregistrement d'une fiche, `toast.onlineMetadataApplied`, `metadata.online.source` dans le dialogue, placeholders `detail.authorsPlaceholder`/`tagsPlaceholder`). Restent inutilisées et sans équivalent voulu : `settings.stats.probe*` (sonde non portée), `common.apply/book/books/failure(s)/active/stopped/online/offline`, `status.*.lower`, `view.*`, `book.select/deselect/ratingChip/noteTitle`, `toast.quickSaved/bookRemoved*/removeFailed/saveFailed/applyFailed/failedSuffix`, `dashboard.unavailable/content.coverage/reading.distribution/stats.on`, `language.nl/pt/ru/ja/zh`, `content.results.books`, `content.occurrences.empty`, `shelves.rename`, `annotations.openBook`, `detail.currentPage/percentRead/pageCount/total/path/rateStars/defaultTitle/defaultName/clear*SortName`, `settings.network/library/features.description`, `settings.import.mode`, `settings.remove`, `settings.chooseFolder`, `settings.koreader.fromWifi` (restes de la version Svelte, à vérifier un par un lors des essais manuels : un message d'erreur de sauvegarde (`toast.saveFailed`) est par exemple affiché tel quel par l'erreur du catalogue).
- Tests : 150 fonctions de test Go (`calibre` 11, `content` 1, `core` 36, `device` 4, `formats` 28, `gutenberg` 7, `koreader` 5, `koreaderstats` 1, `library` 15, `metadata` 9, `opds` 3, `settings` 9, `standardebooks` 3, `cmd/app` 18) contre 315 tests Rust ; le rapprochement un par un n'a pas été refait.
- Performances : `crates/core/examples/make_library.rs` (bibliothèque synthétique déterministe : 10 000 livres, 2 000 auteurs, 300 séries, tags, états de lecture), **release, cette machine, 2026-12-22** : `Library::load` 25 ms (budget 50) ; tri titre 0,14 ms, auteur 2,1 ms, date 1,9 ms (16) ; filtre auteur 0,15 ms, statut 0,07 ms (16) ; recherche 0,8 à 1,6 ms (30). Mémoire de l'application release au repos sur ces 10 000 livres, fenêtre non affichée : **123 Mo** (budget 300) ; à remesurer grille affichée et en défilement.
- Non fait (demande l'utilisateur ou un écran) : lancement → grille (< 500 ms), 60 images/s au défilement, mémoire avec couvertures, import de 500 EPUB comparé au Go, compatibilité Rust ↔ Go sur une copie (note : depuis les migrations 0009 et 0010 le Go **ne peut plus ouvrir** une base migrée par Rust, la case « revenir au Go » de la fiche n'est donc plus possible), robustesse (WiFi coupé, disque plein, deux instances), cinq langues à la taille minimale, clavier, thèmes clair/sombre sur toutes les pages, essai de quelques jours sur la vraie bibliothèque après sauvegarde.
- Prochaine étape : les vérifications manuelles de l'utilisateur ; puis 26 (empaquetage) ; 27 seulement après son accord.

### 2026-12-22 — Fiche 24 — Claude (Sonnet 5.5)
- Fait : `core/watch_folder.rs` : `ready` (pure : même taille et même date depuis le délai, puis marqué traité, retraité s'il change, fichiers disparus oubliés), `list` (dossier absent ou non dossier = erreur ; en mode copie, ce qui est sous `library_dir` est ignoré), `import_file` (suppression de la source seulement en mode copie, option active, import **réussi** et copie vérifiée dans la base : fichier existant de même taille ; un doublon compte), `Watcher` (un thread, un passage toutes les 2 s, arrêt par `Drop` en moins de 100 ms, événements `Status` envoyés seulement quand ils changent et `Imported`). **Les réglages sont relus dans la base à chaque passage** (`Settings::read`, sans réécriture) : activer, changer le dossier, le délai ou « supprimer la source » prend effet sans rien redémarrer (corrige le bug du Go). App : `watch.rs` (état global, `AppEvent::Watch`, arrêt à la fermeture), carte des Réglages (activer, choisir/retirer le dossier, délai 1–3600 s validé, suppression de la source désactivée en mode indexé avec son explication, état et dernière erreur). Clés ajoutées : `settings.watch.{chooseFolder,clear,active,invalidDelay}`.
- Vérifié : fmt, clippy `-D warnings`, 313 tests (5 sur `ready` : stable, qui grossit, déjà traité, modifié ensuite, disparu, délai nul ; 7 d'intégration : source supprimée après copie, doublon, source conservée sans l'option ou en mode indexé, source conservée quand l'import échoue, dossier sous `library_dir` ignoré en copie seulement, dossier absent, thread de bout en bout avec réglage activé en cours de route, un seul import).
- Écarts : l'import passe directement par `library::import` (un fichier à la fois, sur le thread de surveillance), pas par la file de l'import manuel : SQLite sérialise les écritures, mais la barre de progression de l'interface ne montre pas ces imports ; le rechargement de la bibliothèque passe par `LibraryChanged` comme les autres.
- Non vérifié : **la carte des Réglages à l'écran** (écran verrouillé), copie lente d'un gros fichier, disque réseau débranché, changement d'option pendant un import.
- Prochaine étape : fiche 28 (thèmes), puis 25 (parité et performances).

### 2026-12-22 — Fiche 23 — Claude (Sonnet 5.5)
- Fait : `core/discover/` (`Discover { dir, urls, agent }`, `Source { All, Gutenberg, StandardEbooks }`, `Origin`, `Book`, `Query`, `Page`, pas de trait). Gutenberg : CSV officiel (`csv` 1, lignes `Text` seulement, ligne mal formée ignorée, dates de vie retirées des auteurs, adresses déduites du numéro, EPUB `.epub3.images` → `.epub.images` → `.epub.noimages`). Standard Ebooks : dépôts GitHub paginés par 100, titres et auteurs tirés du nom `auteur_titre[_traducteur]`, dépôts forkés, archivés ou hors `standardebooks/` ignorés. Texte de recherche normalisé une fois à la lecture. Caches dans `<config>/discover/` (30 jours / 7 jours), écriture dans un fichier temporaire du même dossier puis renommage ; un ancien cache sert si le renouvellement échoue ; erreur seulement sans cache. 36 par page ; avec « Tout », la page de chaque catalogue s'ajoute et les totaux se cumulent. `download` : fichier temporaire supprimé à la fermeture, 100 Mio au plus, vide refusé, adresse suivante en cas d'échec. `release()` libère les catalogues en mémoire.
- App : `discover_page/` (barre de recherche à Entrée, langue fr/en/es/de/it/toutes, source, passage de `fr` à `en` en choisissant Standard Ebooks, message après 4 s, cartes avec couverture téléchargée en arrière-plan, bouton Ajouter → en cours → ajouté / déjà présent / échec **par carte**, état conservé d'une page à l'autre, pagination). Ajout = téléchargement puis `library::import` en **mode copie forcé**, puis rechargement de la bibliothèque. Les catalogues en mémoire sont libérés en quittant la page. Dernière page « bientôt » supprimée de `shell.rs`. `cover_cache::image_from_bytes` partagé avec le dialogue de la fiche 22.
- Vérifié : fmt, clippy `-D warnings`, 301 tests (10 d'intégration sur un serveur local : lignes `Sound` exclues, auteurs nettoyés, mots et langue, noms Standard Ebooks, cumul « Tout », une seule requête puis cache disque, ancien cache intact et sans fichier résiduel quand le renouvellement échoue, erreur sans cache ni réseau, pagination 36, adresse suivante, fichier temporaire supprimé, vide/énorme/introuvable refusés ; 3 unitaires).
- Écarts : le Go cache le JSON Standard Ebooks tel quel (même chose ici, mais `Repo` ne garde que cinq champs) ; `SearchGutenberg` seul n'existe plus, c'est `search` avec `Source::Gutenberg`.
- Non vérifié : **la page à l'écran** (écran verrouillé), téléchargement réel du catalogue Gutenberg (~21 Mio) et de l'API GitHub, import d'un livre de chaque source, réseau coupé, interruption en pleine transmission (testée seulement par échec HTTP).
- Prochaine étape : fiche 24 (dossier surveillé) ; 28 (thèmes) avant la 25.

### 2026-12-22 — Fiche 22 — Claude (Sonnet 5.5)
- Fait : `core/metadata/` (`Client { agent, google_url, openlibrary_url, bnf_url }`, `search` : les trois sources en parallèle avec `thread::scope`, 12 s chacune, erreur seulement si toutes échouent, `Found { candidates, failed }` pour dire quelles sources manquent ; fusion par ISBN-13 ou titre + auteur + langue, score 100/20/15/8/5/3, tri stable ; `fetch_image` limité à 12 Mio ; `strip_html`, `normalize_lang`). BnF lue avec `quick-xml` (texte découpé par entité recollé). `catalog::apply_online_metadata` (`update_book`, puis couverture facultative en `<id>.jpg` ; un échec de couverture est un avertissement ; renvoie le nom à retirer du cache). Dialogue `book_detail/online/` (`open_dialog` de 1040 px, bouton « Métadonnées en ligne » dans l'en-tête de la fiche) : recherche à l'ouverture, réponse périmée ignorée (compteur de génération), résultats avec vignettes téléchargées en arrière-plan (`Arc<Image>`), fusion champ par champ (case cochée si la valeur est nouvelle, valeur modifiable, « actuel : … », `⇄` pour « Nom, Prénom »), auteurs séparés par `;` seulement. Clé de traduction ajoutée : `metadata.online.unreachable`. `ureq` 3 ajouté.
- Vérifié : fmt, clippy `-D warnings`, 288 tests (8 d'intégration sur un serveur `tiny_http` local : trois sources fusionnées et classées, ISBN → API d'édition, une source en échec, toutes en échec, requête vide sans appel réseau, couverture au-delà de 12 Mio refusée, application des champs + couverture, couverture en échec = avertissement ; unitaires : langues, HTML, fusion, tri stable, inversion des noms, formats d'image). Aucun test n'appelle Internet.
- Écarts : User-Agent `Reliure/1.0` (sans l'URL du dépôt) ; pas de `Max` dans la requête (10 par source) ; le dialogue ne montre que la couverture proposée, pas « avant → après ».
- Non vérifié : **le dialogue à l'écran** (l'écran était verrouillé pendant la session), recherche réelle sur Internet, livre français avec et sans ISBN, réseau coupé.
- Prochaine étape : fiche 23 (Découvrir), ou 28 (thèmes).

### 2026-12-22 — Fiche 21 — Claude (Sonnet 5.5) — 21a et 21b
- Fait : **21a** `core/dashboard.rs` (fonction pure sur la `Library` : compteurs, taille, 8 premiers auteurs / tags, langues 7 + « Autres », 12 derniers mois **mois vides compris**, lecture, notes de 5 à 1 avec leurs livres, 8 derniers ajouts, état de l'index) ; page `dashboard_page/` (tuiles ≥ 150 px, cartes ≥ 300 px qui passent à la ligne, barre de statuts de 14 px avec légende cliquable vers la vue, barres de 9 px d'une seule teinte, notes dépliables avec couvertures cliquables, colonnes des mois de 120 px, ajouts récents ; recalculée en arrière-plan à chaque nouvelle version de la bibliothèque). **21b** `core/koreader_stats.rs` (les sept chemins de `statistics.sqlite3`, en-tête SQLite vérifié, copie ouverte en lecture seule, table `book` absente tolérée, SQL du Go avec `'unixepoch','localtime'`, JSON aux noms du Go avec `#[serde(default)]`, message clair au-delà de 16 Mio) ; `app/koreader.rs::fetch_stats` (manuel dans les Réglages, automatique 2 s après la connexion si le réglage est actif) ; section « Statistiques de lecture » du tableau de bord : tuiles, calendrier de 26 semaines (cases de 13 px, 3 px d'écart, 4 niveaux d'accent à 28/52/76/100 %, noms de mois espacés d'au moins 3 colonnes, clic sur un jour = ses livres), jours de la semaine, heures (heures vides regroupées), livres les plus lus, livres lus par mois avec choix de l'année et mois dépliables (`dashboard_page/layout.rs` pour la disposition, testée). Clés ajoutées : `month.full.N`, `weekday.short.N`.
- **Décision à valider** : les statistiques récupérées sont gardées **dans la base** (migration `0010_reading_stats.sql`, une seule ligne), pas dans un `reading_stats.json` comme en Go, pour respecter « aucun fichier JSON accessoire ». Le Go n'avait de toute façon plus accès à cette base depuis la migration 0009.
- Vérifié : fmt, clippy `-D warnings`, 271 tests (dashboard : 2 + 2 unitaires ; stats : 5 sur une base inventée, dont base sans table `book`, fichier qui n'est pas SQLite, ordre des chemins, aller-retour en base, ancien JSON sans champ récent ; disposition : 5). À l'écran (sombre, config jetable, 2 livres, statistiques inventées) : toute la partie bibliothèque, dépliage des notes, calendrier, graphiques, livres les plus lus, mois, bascule vers la fiche d'un livre.
- Écarts : jiff 1.1 nomme `ZonedDateTime` ce que l'architecture appelle `Zoned` ; le choix de l'année est une rangée de boutons (pas de liste déroulante) ; les noms de jours et de mois longs viennent du dictionnaire (`weekday.short.N`, `month.full.N`) et non d'`Intl`.
- Non vérifié : thème clair, **récupération réelle depuis une liseuse** (WiFi, chemins de `statistics.sqlite3`), comparaison chiffre à chiffre avec la version Go sur les mêmes données, bibliothèque de 10 000 livres, fenêtre réduite à 880 px.
- Prochaine étape : fiche 22 (métadonnées en ligne) ; la fiche 28 (thèmes de Paraige) peut s'intercaler quand tu veux.

### 2026-12-22 — Fiche 20 — Claude (Sonnet 5.5)
- Fait : `core/koreader.rs` (sidecars Lua évalués par Luau sans bibliothèque ni `os`, délai de 5 s, `ChunkMode::Text`, textes lus en octets avec remplacement des caractères coupés ; format moderne `annotations` et ancien `highlight` + `bookmarks`), `core/koreader_sync.rs` (`sync_folder` : titre + premier auteur, puis nom de fichier, puis titre unique ; `sync_device` : chemins `X.sdr/metadata.<fmt>.lua` puis `X.<ext>.sdr/…` d'après l'inventaire, la lecture passe par une fermeture `fetch` donc testable sans liseuse ; sidecars d'un même livre regroupés avant `reading::merge`, tout lu puis écrit en une transaction). App : `koreader.rs` (état global, un travail liseuse à la fois : l'envoi refuse pendant une synchronisation et inversement), carte « Lecture (KOReader) » des Réglages (synchroniser depuis la liseuse, dossier mémorisé + sélecteur natif, resynchroniser, bilan), page **Annotations** (`annotations_page.rs`, `list()` GPUI à hauteurs variables, une ligne par annotation, textes chargés en arrière-plan), annotations dans la fiche du livre. Dépendance ajoutée : `mlua` 0.12 (luau, send).
- Vérifié : fmt, clippy `-D warnings`, 257 tests (dont 8 dans `koreader.rs` : moderne, ancien, pages de `stats`, sidecars invalides, bac à sable `os`/`io`/`require`/`string.dump`, boucle infinie arrêtée, octets coupés, 20 000 annotations ; 6 dans `tests/koreader.rs` : dossier, aucun doublon à la seconde synchronisation, annotations effacées si le sidecar n'en a plus, note posée dans Reliure conservée, rapprochement tolérant / nom de fichier / titre unique, chemins de sidecar, liseuse simulée avec sidecar absent ou illisible, connexion coupée sans écriture partielle). À l'écran (thème sombre, config jetable, 2 livres, 3 sidecars inventés dont un orphelin) : resynchroniser → notification « 2 livres synchronisés · 3 surlignages · 1 non rattaché », bilan dans la carte, entrées « En cours / Terminés / Annotations 3 » dans la barre latérale, page Annotations (couvertures, titres, notes, dates), ouverture de la fiche depuis la page, note 4 étoiles, 42 %, page 88/210 et annotations dans la fiche.
- Écarts : l'ordre des surlignages de l'ancien format suit le numéro de page ; chaque annotation de la page est une ligne de la liste (pas une carte par livre), pour qu'un livre à des milliers de notes reste fluide ; le résumé des Réglages n'a pas d'accord singulier/pluriel (clé `settings.koreader.summary`, étiquettes « Rapprochés : n »).
- Non vérifié : thème clair, sélecteur de dossier natif, synchronisation avec une vraie liseuse (WiFi), progression et surlignages réels. Aucun test de `TestSandboxNoOS` à l'identique : l'équivalent est dans `the_sandbox_has_no_library_and_no_loop_survives`.
- Prochaine étape : fiche 21 (statistiques et tableau de bord).

### 2026-12-22 — Fiche 19 — constatée (code déjà présent, non journalé) — Claude (Sonnet 5.5)
- Constat : `core/device.rs`, `core/device_sync.rs`, `app/reader.rs`, `app/shell/reader_ui.rs` existent et sont raccordés (pied de barre latérale, filtre « sur la liseuse / absents », badges, bandeau d'envoi avec progression, réglages Liseuse, présence hors connexion via `lastDeviceName`). `clippy -D warnings` vert, tests verts dont `tests/device.rs` (envoi de trois livres dont un échoue, coupure au deuxième livre : le premier est dans l'inventaire).
- Non vérifié : tout ce qui demande la liseuse réelle (checklist de la fiche : connexion, envoi de 1 puis 20 livres, sous-dossiers accentués, badges liseuse éteinte) ; je n'ai pas relu l'UI de la fiche 19 à l'écran. Clôturée en ✅ sur la foi des tests, comme les fiches 17 et 18 : à confirmer avec la liseuse.
- Prochaine étape : checklist avec la liseuse (utilisateur).

### 2026-12-21 — Fiche 18 — GPT
- Fait : module `reliure-core::calibre` autonome. Découverte UDP sur les ports Calibre, écoute TCP sur 9090 ou port libre, négociation et nom de la liseuse, échanges sérialisés. L'envoi transmet les métadonnées et exactement la taille annoncée, puis renvoie le chemin confirmé par la liseuse. La lecture prend en charge les fichiers de la boîte de réception Calibre. Le serveur refuse une deuxième connexion dès le début de la négociation de la première et émet les événements de connexion et de déconnexion.
- Par rapport au Go : trames JSON bornées à 16 Mio, délais d'inactivité de 30 s, fermeture sur flux désynchronisé. Une réponse de fichier de plus de 16 Mio est écartée. La connexion est conservée seulement si le serveur peut vider la réponse dans la limite de 64 Mio et du délai configuré. L'arrêt éjecte une liseuse inactive ou interrompt l'échange en cours.
- Vérifié : fmt, clippy `-D warnings`, build, tests Go de référence et tests Rust du workspace. Les 14 tests Calibre utilisent des liseuses simulées et des ports locaux, dont découverte UDP, port occupé, chemin réécrit, transfert avec et sans acquittement, fichier absent ou trop gros, fichier modifié pendant l'envoi, coupure, délai dépassé, NOOP concurrent, éjection et dix cycles de redémarrage.
- Non vérifié : découverte et transfert avec une vraie liseuse KOReader. La fiche ne comporte pas d'interface.
- Prochaine étape : fiche 19, raccordement du serveur à l'application, inventaire et envoi. La ligne Calibre de la table de parité suit ce raccordement.

### 2026-12-21 — Fiche 17 — GPT
- Fait : serveur OPDS Rust, navigation, recherche OpenSearch, acquisition EPUB et vignettes. Les téléchargements répondent à `HEAD` et aux plages simples (`206` et `416`). Le nom de téléchargement gère les accents et les caractères spéciaux. La section Réseau permet d'activer le serveur, de changer le port et de copier l'adresse affichée aussi dans la barre latérale. Le réglage est remis à « non » si le démarrage échoue. Dépendances prévues par l'architecture : `tiny_http`, `if-addrs`, `percent-encoding`.
- Vérifié : fmt, clippy `-D warnings`, build, tests Rust du workspace avec accès aux ports locaux et tests Go OPDS. Les huit flux de la même base de test correspondent structurellement après retrait des dates. `curl` sur le port 8088 a vérifié la racine, `HEAD` et les 100 premiers octets de l'EPUB. À l'écran en clair et sombre : démarrage automatique, activation, port invalide, changement de port en cours de service, arrêt et retour à « non » avec erreur visible sur un port occupé.
- Écarts et limites : le lien de recherche encode les caractères réservés, comme prévu au §9. `tiny_http` ne permet pas de fixer un délai de lecture des en-têtes. L'arrêt libère l'écouteur et attend jusqu'à deux secondes les requêtes en cours. Un transfert lent peut se poursuivre après ce délai.
- Non vérifié : ajout du catalogue et téléchargement depuis une vraie liseuse KOReader.
- Prochaine étape : fiche 18 (protocole Calibre sans fil).

### 2026-12-21 — Fiche 16 — GPT
- Fait : évaluation des règles existantes, avec normalisation des valeurs une fois par étagère. Le snapshot calcule l'appartenance et les compteurs après lecture de la base, hors du verrou SQLite. La barre latérale et les listes de livres partagent ce résultat. L'éditeur en deux colonnes propose un aperçu en arrière-plan, les modes « toutes » et « au moins une », des valeurs guidées pour le format, la lecture et la liseuse, et une confirmation avant suppression.
- Vérifié : fmt, clippy `-D warnings`, build et tests du workspace. Les tests Go de référence passent aussi. Sur un même jeu synthétique de 10 000 livres et 10 étagères préexistantes, Go et Rust affichent 1 000 livres par étagère. En clair et en sombre : compteurs, navigation successive, création, modification, aperçu, ajout et retrait d'une règle, sauvegarde et annulation de la suppression. La suppression confirmée a laissé 9 étagères et 10 000 livres. L'éditeur tient à 880 × 560.
- Non vérifié : temps par image et liseuse réelle. Les règles de présence sont testées avec des états simulés et utilisent le mode sans liseuse dans l'app jusqu'à la fiche 19.
- Prochaine étape : fiche 17 (serveur OPDS).

### 2026-12-21 — Clôture de la fiche 15 — GPT
- Fait : extraction EPUB corrigée quand le texte commence par un caractère UTF-8 multioctet ou qu'une entité est suivie d'un tel caractère. La réindexation passe au livre suivant si un livre a été supprimé entre-temps. Les extraits sont calculés dans la limite de ceux affichés.
- UI : grille et extraits visibles ensemble, séparateur redimensionnable, liste complète des occurrences à 12 résultats par page et lien vers cette liste au pied d'un groupe d'extraits. La fiche du livre propose une recherche limitée à ce livre. La désactivation masque immédiatement le contenu et conserve l'index existant, comme en Go. Au démarrage et après un import, l'indexeur traite les livres qui n'ont pas encore d'entrée.
- Vérifié : fmt, clippy `-D warnings`, build et tests du workspace, dont deux nouveaux cas sur le texte UTF-8 et le livre supprimé. Sur 200 EPUB jetables, en thème clair et sombre : progression, surlignage d'« Élégance » pour `elegance`, tri des résultats avec les métadonnées en premier, passage de la page 1 à la page 2 sur 16 occurrences, recherche limitée à un auteur et à un livre, retour aux seuls résultats de métadonnées après désactivation. En clair, séparateur déplacé à la souris et lien « Voir 11 autres occurrences » vérifié. Une recherche a affiché des extraits alors que 38 à 45 livres sur 200 avaient été réindexés.
- Non vérifié : corpus réel de PDF et d'EPUB, mesure du débit d'affichage.
- Prochaine étape : fiche 16 (étagères intelligentes).

### 2026-12-21 — Clôture de la fiche 05 — GPT
- Fait : quand la saisie change, la coquille retire les anciens résultats et annule la tâche précédente. Le retour automatique à « Tous les livres » emprunte la navigation normale, qui efface la recherche. Une bibliothèque rechargée relance aussi une recherche encore en attente. L'ouverture initiale passe par la même navigation, y compris pour Réglages et Édition rapide. Échap efface la sélection et la recherche dans la coquille.
- Vérifié : fmt, clippy `-D warnings`, tests et build du workspace. Sur deux bases jetables de 2 000 livres et 2 000 auteurs, fenêtre claire et sombre sans chevauchement à 880 × 560. Compteurs et élément actif vérifiés. Défilement de la barre latérale jusqu'aux auteurs autour de 1 127, avec ouverture du livre attendu pour l'auteur sélectionné. Cmd+F, Cmd+virgule, Cmd+[ et Échap vérifiés. Après une saisie remplacée rapidement, le champ et le résultat affichent la dernière requête. Dans une vue d'auteur, une recherche sur un autre auteur ne renvoie aucun livre.
- Écart : GPUI Kit applique un délai standard de 5 s aux notifications. Les durées de 4 et 7 s ont été retirées de la fiche.
- Non vérifié : mesure de fluidité en images par seconde et fermeture du panneau de livre par Échap pendant une édition.
- Prochaine étape : reprendre la checklist de la fiche 15, encore en cours.

### 2026-12-21 — Fiche 15 — Claude (Sonnet 5.5) — première implémentation
- Fait : `core/content/` (`extract.rs` automate HTML sans regex + PDF, `index.rs` index par livre, `reindex_all` multi-threads annulable, `search.rs` extraits avec positions de surlignage sur le texte d'origine, sans casse ni accents) + 13 tests (`tests/content.rs`, tous verts). App : `indexing.rs` (état global propre, progression limitée à 150 ms, déclenché à l'activation, au bouton Réindexer et après un import), contrôles réels dans Réglages (case, contexte, réindexer), `shell/content.rs` (panneau d'extraits sous la grille, « Occurrences » paginées 12 par page), la recherche ajoute les livres trouvés par le texte après ceux des métadonnées. fmt et clippy verts à la dernière compilation ; tests de l'app non relancés après le dernier ajout.
- Non vérifié : TOUT le côté UI à l'écran (panneau, surlignage, pagination, indexation de 200 livres, désactivation) ; clés i18n `content.page`, `content.occurrences.count` ajoutées.
- Limite connue : le FTS5 ne replie pas `œ`/`ß` (« oeuvre » ne trouve pas « œuvre »), comme en Go.
- Prochaine étape : lancer l'app (config jetable, quelques EPUB, activer la recherche dans le contenu), vérifier la checklist de la fiche 15, puis fiche 16.

### 2026-12-21 — Fiche 14 — Claude (Sonnet 5.5) — validé par l'utilisateur (✅)
- **Décision de l'utilisateur** : réglages dans la base, pas de JSON. `migrations/0009_settings.sql` (`setting(key, value JSON)`) ; `Settings::load(db, ancien_fichier, dossier_défaut)` importe `settings.json` une seule fois si la table est vide et le laisse en place ; `save(db)` en une transaction ; valeur illisible = erreur sans écrasement ; clés inconnues conservées. `app_state` n'a plus de `settings_path`. Tests de `settings.rs` réécrits (8).
- Fait : `settings_page/` (4 onglets, enregistrement immédiat) : import copie/référence + dossier (sélecteur natif) + texte « ne déplace rien » (clé `settings.import.noMove`), modèle de chemin distant avec aperçu en direct (premier livre de la bibliothèque, sinon un exemple), écriture des métadonnées (+ avertissement en mode référence), régénération des vignettes, Découvrir / Étagères, thème, langue. Contrôles des fiches 15, 17, 19, 20, 21, 24 dessinés et désactivés (`// port: fiche NN`). `nav::fallback` prend les réglages : masquer Découvrir ou Étagères depuis leur page ramène à « Tous ». Le shell rafraîchit le placeholder de recherche à chaque changement de réglage (remplace les boutons provisoires de la fiche 01, supprimés).
- Vérifié (fmt, clippy, tests ; app réelle, dossier jetable avec un ancien `settings.json`) : 20 lignes importées dans `setting` ; modèle tapé → aperçu qui suit, valeur en base à la sortie du champ ; cases Découvrir/Étagères → entrées retirées de la barre latérale, valeurs en base ; anglais + thème clair appliqués aussitôt, et conservés après redémarrage (clair, anglais, modules masqués).
- Non vérifié : mode référence et avertissement ; sélecteur de dossier ; régénération des vignettes à l'écran ; case « écrire dans l'EPUB » ; retour à « Tous » quand la page masquée était ouverte (couvert par un test de `nav`) ; port invalide (pas de champ port avant la fiche 17) ; thème sombre de la page ; les autres langues.
- Écarts : l'onglet Réseau n'est qu'une maquette désactivée ; le bouton du mode choisi se distingue peu en sombre.
- Prochaine étape : valider, puis fiche 15.

### 2026-12-21 — Fiche 13 — Claude (Sonnet 5.5) — validé par l'utilisateur (✅)
- Fait : `core/catalog/quick_edit.rs` (`QuickRow`, `quick_rows`, `quick_save` ligne par ligne, conflit sur `updated_at` à la seconde, `split_quick_list`) + 4 tests. App : `quick_edit/` (`cells.rs` colonnes, validation et `next_cell` pur testé ; `grid.rs` ; `mod.rs`), `shell/batch.rs` (bandeau de sélection : série + tome de départ + Assigner/Annuler, ids dans l'ordre affiché ; question en quittant le tableau avec des modifications). Un seul `InputState` déplacé dans la cellule ; Tab, Maj+Tab, Échap, Cmd+S sont des actions liées au contexte `QuickEdit` (sinon la traversée de focus de la fenêtre prend Tab) — voir `bind_keys`. Clés i18n : `quick.isbn`, `quick.rows`, `quick.failures`, `quick.error.conflict`.
- Vérifié (fmt, clippy, 195 tests ; app lancée, config jetable, 10 002 livres, thème sombre) : défilement et affichage fluides ; Entrée → saisie → Entrée descend ; Tab commit et passe à droite ; Cmd+S enregistre 2 lignes (base à jour, notification) ; bandeau de lot : 3 livres cochés en ordre inverse reçoivent la série aux tomes 5, 6, 7 dans l'ordre affiché.
- Non vérifié : thème clair ; ligne en erreur à l'écran (rouge + message en bas) ; conflit via l'UI ; filtre ; Recharger avec confirmation ; question en quittant la page ; frappe directe sans Entrée.
- Écarts : colonne ID non figée au défilement horizontal ; le chemin KOReader est une seule colonne texte (activé dès qu'il n'est pas vide, pas de case) ; l'infobulle d'erreur est remplacée par une ligne d'état en bas ; pas de bouton « Envoyer vers » avant la fiche 19.
- Prochaine étape : valider les cases ci-dessus, puis fiche 14.

### 2026-12-21 — Fiche 12 — Claude (Sonnet 5.5) — validé par l'utilisateur (✅)
- Fait : `crates/app/src/book_detail/` (`mod.rs` page et actions, `view.rs` modèle de vue pur + tests, `form.rs` formulaire, `render.rs` et `sections.rs`). Panneau `open_sheet` de 420 px : couverture 190 px, titre, auteurs (rôle entre parenthèses), série, tags, description, faits, section TRI (titre et nom de tri par auteur, enregistrés à la sortie du champ, Entrée sort du champ, × efface), LECTURE (4 statuts, étoiles, barre, % ou page/total), KOREADER (chemin calculé ou personnalisé), FICHIERS, suppression en deux temps avec le détail gérés (corbeille) / externes (conservés). Édition : un champ par donnée, Entrée enregistre, saisie conservée si l'enregistrement échoue (erreur en notification). Une nouvelle version de la `Library` ne réécrit pas un champ qui a le focus. `Annuler` avec des changements demande confirmation. Le livre disparu ferme le panneau. Aides de développement : `RELIURE_OPEN_BOOK=<id>`. Clés ajoutées : `detail.discard*`, `detail.keepEditing`, `detail.removeTrash/Kept`, `detail.role.*`.
- **Bug trouvé et corrigé (fiche 06)** : `card_view` cherchait les couvertures dans le dossier de config au lieu de `covers/` ; les vraies couvertures n'auraient pas été affichées. Corrigé, et `cover_element` est partagé entre la grille et le panneau.
- Vérifié (fmt, clippy, tests ; fenêtre capturée par identifiant de fenêtre, clics synthétiques, config jetable, thème sombre) : ouverture par clic sur la liste ; édition du titre + Entrée → base à jour, fichier géré déplacé dans `Auteur/Titre/`, ancien dossier supprimé, grille et panneau à jour ; statut « En cours » → filtre « En cours » dans la barre latérale ; étoile 4 puis re-clic → 4 puis 0 ; livre à 12 auteurs et description de 5 000 caractères (défile) ; livre sans couverture ni série.
- Non vérifié : thème clair ; Tab entre les champs ; suppression par l'UI (la logique est testée en fiche 11) ; champs de progression (% / page) ; erreur de validation à l'écran ; confirmation d'abandon ; fermeture par Échap ou clic sur le voile pendant une édition modifiée (le panneau se ferme sans demander) ; texte accentué tapé (mon outil de saisie perd les accents).
- Écarts : le Rating de gpui-kit n'efface pas en recliquant la note courante (il renvoie n-1) : étoiles dessinées à la main. Dates affichées en UTC « AAAA-MM-JJ HH:MM », sans fuseau (le Go utilisait le fuseau local). Un seul ✕ (celui du panneau). Bouton « Métadonnées en ligne » : notification « bientôt » jusqu'à la fiche 22. « Afficher dans le Finder » non fait.
- Prochaine étape : valider les cases ci-dessus (surtout thème clair, Tab, suppression) puis fiche 13.

### 2026-12-21 — Fiche 11 — Claude (Sonnet 5.5)
- Fait : module `core/catalog/` (`Catalog { db, settings, covers_dir, trash }`) : `update_book` (valide, enregistre, déplace les fichiers gérés, chemins en base dans une seule transaction, nettoie les dossiers vides sans jamais toucher `library_dir`, annule fichiers et métadonnées si ça échoue et le dit si l'annulation échoue aussi, réécrit les EPUB si la préférence est active), `remove_book` (corbeille d'abord, livre gardé si elle échoue, fichiers externes conservés), `batch_set_series` (une transaction), `set_title_sort`, `set_author_sort`, `regenerate_covers`, `set_reading_state`, `set_rating`, `trash.rs`, `files.rs` (`is_managed` par composants, `same_file` pour le changement de casse). `library::generate_cover` ajouté ; `dest_path` prend le code du format (`&str`).
- Vérifié : fmt, clippy, tests ; 14 tests `catalog.rs` (port de `TestManagedPath`, `TestRemoveBook*`, `TestUpdateBookMoves…`, `TestBatchSetSeries…`, `TestSetReadingStateManual`, plus : dossier cible en lecture seule → fichiers et base comme avant, cible occupée → ` (2)`, changement de casse seul, rôles `trl` et `ctb` conservés, livre à fichier géré + externe, métadonnées écrites seulement si la préférence est active, index invalide/NaN/inf refusés). Corbeille macOS essayée à la main sur un fichier temporaire à moi : le fichier part bien à la corbeille.
- Écarts : le Go remettait toujours le rôle `aut` après une modification (perte de `trl`/`ctb`) ; ici le rôle est conservé. `batch_set_series` est atomique (le Go s'arrêtait au premier échec en laissant le début appliqué). Le script `osascript` reçoit le chemin en argument (pas collé dans le script). Le script PowerShell est copié du Go et n'a pas été essayé ; `-Command` avec un argument supplémentaire ne remplit peut-être pas `$args[0]` (à vérifier sous Windows, fiche 25). `update_book` ne renvoie pas l'avertissement d'écriture dans les fichiers, il le journalise. Couvertures régénérées : `CoverResult.written` liste les noms à retirer du cache de l'interface.
- Non vérifié : Windows et Linux (corbeille) ; gros volume ; disque réellement insensible à la casse testé seulement via le disque du Mac (le test accepte les deux cas).
- Prochaine étape : fiche 12 (fiche du livre).

### 2026-12-21 — Fiche 10 — Claude (Sonnet 5.5) — validé par l'utilisateur (✅)
- Fait : `shell/import.rs` (sélecteur `prompt_for_paths`, fichiers et dossiers mélangés si la plateforme le permet, sinon bouton « Dossier… » en plus ; développement des dossiers avec `scan`, fichiers inconnus ignorés ; thread d'import ; `AppEvent::ImportProgress` / `ImportDone` ; file d'attente d'un import à la fois ; barre fine « 12/80 · Titre » ; notification avec les compteurs non nuls et le premier message d'échec ; rechargement au plus toutes les 500 ms puis un dernier ; annulation levée à la sortie ; voile de dépôt `group_drag_over::<ExternalPaths>` + `on_drop`). Aide de développement : variable `RELIURE_IMPORT` (chemins séparés comme PATH) lancée au démarrage. Clés ajoutées : `view.importFolder`, `import.nothing`, `import.failures`.
- Vérifié : fmt, clippy, tests ; avec `RELIURE_IMPORT` et une config jetable : 200 EPUB générés (dossiers et sous-dossiers, plus un `.txt`) → 200 livres, 200 fichiers copiés, 200 SHA distincts ; deuxième import des mêmes fichiers → toujours 200 livres et 200 copies (que des doublons).
- Non vérifié (à faire pour passer ✅) : l'aspect de la barre et de la notification (la capture d'écran ne montrait pas la fenêtre), le sélecteur natif, le dépôt par glisser (voile visible puis disparu en quittant la fenêtre), la fluidité de l'UI pendant l'import, le mode référence dans l'UI, le thème sombre.
- Écart : « laisser finir le livre en cours » à la sortie n'est pas garanti (le thread n'est pas attendu) ; la copie passe par un `.tmp`, donc aucun fichier à moitié écrit au nom final.
- Prochaine étape : valider à l'œil les cases ci-dessus, puis fiche 11.

### 2026-12-21 — Fiche 09 — Claude (Sonnet 5.5)
- Fait : module `core/library/` : `import(db, config, paths, cancel, on_progress) -> Summary` (workers `thread::scope` + `AtomicUsize`, `sync_channel` borné, commit sur le fil appelant, vignette réduite dans le worker), `scan`, `organize.rs` (`sanitize`, `dest_path`, `place_file` atomique via `.tmp` + rename, suffixe ` (2)`, `hash_file`), `remote_path::render`, `write_file_metadata` / `book_metadata`. Mode référence : rien n'est copié ni supprimé.
- Vérifié : fmt, clippy `-D warnings`, `cargo test --workspace` ; 19 tests d'import (port de `library_test.go`, `remote_path_test.go`, `metadata_write_test.go` + deux fichiers identiques dans le même import, échec de base en mode copie et en mode référence, annulation avant et pendant).
- Écarts : `Summary` a un champ `cancelled` (le Go renvoyait `ctx.Err()`) ; `scan` échoue seulement si la racine est illisible ; les noms réservés Windows (`CON`, `NUL`…) ne sont pas traités par `sanitize`, comme en Go (à décider avant la fiche 25) ; un fichier `.epub` illisible mais présent est importé dégradé, un chemin disparu échoue.
- Non vérifié : import d'une vraie bibliothèque (laissé à l'utilisateur, avec un `RELIURE_CONFIG_DIR` jetable) ; temps sur plusieurs milliers de fichiers.
- Prochaine étape : fiche 10 (import dans l'UI).

### 2026-12-21 — Fiche 08 — Claude (Sonnet 5.5)
- Fait : `formats/pdf.rs` (balayage d'octets sans crate PDF : dictionnaire `Info` dans les 4 premiers et derniers Mio, chaînes littérales avec échappements et parenthèses imbriquées, hexadécimales, UTF-16 avec BOM, dates, mots-clés dédoublonnés ; couverture = premier flux `DCTDecode` d'au moins 200×200 ou 20 Kio dans les 48 premiers Mio) ; `formats/thumbnail.rs` (JPEG, PNG, GIF, WebP → JPEG qualité 82, Catmull-Rom, jamais agrandi, transparence posée sur du blanc, dimensions et mémoire bornées) ; `Format::Pdf` ajouté à `detect`, `metadata`, `cover`, `write_metadata` (renvoie `false`). Dépendances : `image` 0.25 (jpeg, png, gif, webp), `memchr`.
- Vérifié : fmt, clippy `-D warnings`, 25 tests (tout `pdf_test.go`, `cover_test.go`, `thumbnail_test.go`, plus PDF vide, tronqué, chaîne jamais fermée, hex invalide, clé qui commence comme une autre, gros PDF lu aux deux bouts mais pas au milieu, Latin-1, logo suivi d'une page, JPEG coupé, PNG déclarant 30 000×30 000).
- Écarts : la taille d'une vignette est arrondie vers le bas comme en Go (1200×1800 → 266×400, pas 267×400 comme dans le prototype) ; texte PDF non UTF-8 lu en Latin-1 (le Go gardait des octets invalides) ; une date `2024-03-15T10:00` donne `2024`, comme le Go.
- Non vérifié : de vrais PDF (scans, BD) ; le temps de balayage de 48 Mio en release.
- Prochaine étape : fiche 09 (import).

### 2026-12-21 — Fiche 07 — Claude (Sonnet 5.5)
- Fait : `core/formats/mod.rs` (`Format`, `detect`, `Metadata` avec `degraded`, `metadata`, `cover`, `write_metadata`), `formats/epub/{mod,opf,text,write}.rs`. Lecture tolérante : noms locaux, entités HTML (`&nbsp;`) et CDATA, BOM et UTF-16, repli sur le premier `*.opf`, entrées ZIP retrouvées sans tenir compte de la casse, `href` décodés, lecture limitée à 32 Mio par entrée, `refines` EPUB 3, collection comme série, ISBN/UUID reconnus par schéma, `urn:` ou forme. Écriture : même découpage de texte que le Go (regex), `mimetype` en premier et non compressé, autres entrées en `raw_copy_file`, fichier temporaire dans le dossier puis renommage, permissions conservées, OPF UTF-16 réécrit en UTF-8 avec sa déclaration corrigée. Fabrique d'EPUB partagée dans `tests/common/epub.rs`. Dépendances : `zip` 9, `quick-xml` 0.43, `regex`, `tempfile` (passé de dev à normale).
- Vérifié : fmt, clippy `-D warnings`, 30 nouveaux tests verts (tout `epub_test.go` et `write_test.go`, plus entité HTML, CDATA, BOM, UTF-16, archive tronquée, fichier vide ou absent, conteneur sans OPF, entrée géante de 40 Mio, permissions, `metadata` sans préfixe).
- Écarts : un OPF cassé ne fait plus tout perdre : ce qui a été lu avant l'erreur est gardé et `degraded` est rempli (le test Go attendait le nom du fichier) ; un `calibre:series_index` infini ou NaN est ignoré ; l'extension `.pdf` et `Format::Pdf` arrivent avec la fiche 09 ; la vignette (`thumbnail.go`) aussi.
- Non vérifié : un corpus réel (le test `a_real_corpus_never_fails` lit le dossier de `RELIURE_EPUB_CORPUS`, ignoré s'il n'est pas défini) ; EPUB chiffrés ou à entrées ZIP64 réelles.
- Prochaine étape : fiche 08 (PDF et vignettes).

### 2026-12-21 — Fiche 06 — Claude (Sonnet 5.5)
- Fait : `cards.rs` (`CardView` préparé à chaque chargement de la bibliothèque, `columns_for`, `cell_width`, `row_range`, `initials`, `cover_hue`, `tint`, `progress`, 6 tests dont les teintes comparées à la fonction Svelte exécutée sous Node), `cover_cache.rs` (cache LRU de 300 couvertures, `remove` prévu pour les fiches 11/22), `shell/views.rs` (grille virtualisée avec pastilles : rond de sélection, note, surlignages, barre de progression verte si terminé ; liste à colonnes fixes ; tuiles de groupes ; couverture absente = initiales sur dégradé). Barre d'outils refaite sur deux lignes (titre/recherche/Importer, puis modes/tri/grille-liste) ; compteur de sélection. Aides de développement : `RELIURE_START_PAGE`, `RELIURE_START_VIEW=list`.
- Vérifié (release, base fabriquée de 10 000 livres, 2 500 auteurs, 1 000 couvertures JPEG, thème clair) : défilement rapide de 600 crans puis aller-retours, couvertures toujours en face du bon titre ; mémoire qui monte puis se stabilise à ~420 Mo ; redimensionnement 1180→1500 px : colonnes recalculées, livre du haut conservé ; liste alignée ; tuiles d'auteurs ; livres sans couverture, sans auteur (« - ») et au titre très long (coupés) ; fmt, clippy, 80 tests verts.
- Écarts : initiales avec `split_whitespace` (le Svelte garde un premier mot vide si le titre commence par des espaces) ; pas de Maj+clic ni Cmd+clic (la sélection se fait au rond) ; le clic sur une couverture ne fait rien avant la fiche 12 ; badge « sur la liseuse » et colonne correspondante à la fiche 19 ; pas d'info-bulles (`progress_title` prête).
- Non vérifié : fluidité mesurée en images par seconde (jugée à l'œil sur captures seulement) ; thème sombre de cette page ; badges sur couvertures très claires ; fenêtre étroite avec la grille.
- Prochaine étape : fiche 07 (EPUB : lecture et écriture).

### 2026-12-21 — Clôture des fiches 01 et 02 — Claude (Sonnet 5.5)
- Vérifié à l'écran (dossiers de config jetables) : thème clair en anglais, sombre en allemand ; fenêtre refusant de passer sous 880×560 (le Svelte en fait autant) ; Cmd+Q quitte ; fenêtre d'erreur de démarrage lisible, `settings.json` corrompu laissé intact. Menu : « Quitter Reliure » traduit (clé `menu.quit`, non rafraîchi au changement de langue). Barre d'outils : passe sur deux lignes dans une fenêtre étroite au lieu de se chevaucher.
- Reste à l'utilisateur : suivi en direct du changement clair/sombre de macOS ; ouvrir une copie de sa vraie bibliothèque ; rouvrir le dossier avec la version Go.

### 2026-12-21 — Fiche 05 — Claude (Sonnet 5.5)
- Fait : `nav.rs` (routes, `sidebar_rows`, `visible_books`, `fallback`, `filter_groups`, 10 tests), `app_state.rs` (`Library` en global, `version`, `reload` en arrière-plan avec « le dernier gagne », `run_write`, `AppEvent`, notices), `shell.rs` (barre latérale en une seule `uniform_list`, barre d'outils : retour, titre, nombre, recherche 200 ms, modes, tri, Importer ; liste de livres et de groupes virtualisées ; états vides ; Cmd+F, Cmd+`,`, Cmd+`[`, Échap). Clés ajoutées à la main dans `app.yml` : `group.without*`, `page.comingSoon` (ne plus relancer `port-i18n.py` sans les reporter).
- Vérifié : fmt, clippy `-D warnings`, tests verts ; lancée en sombre sur une base fabriquée (4 000 livres, 2 000 auteurs) : barre latérale, comptes, statuts, étagère, liste ; aucune erreur au journal.
- Écarts : étagères sans compte (fiche 16) ; pas de bascule grille/liste ni de filtre liseuse (fiches 06 et 19) ; boutons thème/langue provisoires déplacés sur la page Réglages ; pas de pied de page OPDS/liseuse (fiches 17 et 19).
- Non vérifié : fluidité au défilement avec 2 000 auteurs, recherche rapide, raccourcis, thème clair, taille minimale (le titre est tronqué quand la fenêtre est étroite).
- Prochaine étape : fiche 06 (grille, liste, groupes, couvertures).

### 2026-12-21 — Fiche 04 — Claude (Sonnet 5.5)
- Fait : `core/collate.rs` (`sort_key`, sans accents ni casse), `reading.rs` (`ReadingState`, `merge` pure + `merge_device_state`, `set_rating`, `delete_state`, annotations, `status_rank`/`best_status`), `shelves.rs` (CRUD des étagères, règles en `String`), `snapshot.rs` (`Library::load` : une requête par table, `book`, `all`, `sorted`, `by_author/series/tag/status`, `rated`, `status_counts`, groupes triés par nom affiché avec groupe « sans » d'id 0 en dernier). Dépendances ajoutées : `jiff`, `sha2`, `unicode-normalization`.
- Vérifié : fmt, clippy `-D warnings`, 69 tests verts dans `core` (reading : tous les cas de `reading_test.go` plus un test par ligne du tableau de fusion ; library : `browse_test.go`, `smart_shelf_test.go`, listes de `core_test.go`). La clé de dédoublonnage des annotations est vérifiée contre `shasum -a 256` (identique au Go). Mesure en release, 10 000 livres synthétiques : `Library::load` 17,6 ms (budget 50), tri par auteur 2,2 ms, `by_author` 14 µs.
- Écarts : le tri par titre est insensible aux accents (SQLite `NOCASE` ne l'était pas) ; le tri par auteur retombe sur le nom si le nom de tri est vide (le Go plaçait ces livres en premier) ; un livre lié deux fois à un même auteur (rôles différents) compte pour 1 (le Go comptait 2) ; une étagère au JSON illisible est chargée sans règles (journal), au lieu de faire échouer tout le chargement ; `by_author(0)`, `by_series(0)`, `by_tag(0)` = livres « sans » ; pas de `status_counts` ni `ratings` en SQL : la `Library` les calcule.
- Non vérifié : chargement d'une vraie bibliothèque (comparaison des nombres avec la version Go, à faire avec l'accord de l'utilisateur) ; la lecture de `synced_at` et des dates écrites par le Go.
- Prochaine étape : fiche 05 (état de l'app, barre latérale, barre d'outils) : première fiche d'UI de la liste, avec `Library` branchée dans `AppData`.

### 2026-12-21 — Fiche 03 — Claude (Sonnet 5.5)
- Fait : `core/models.rs`, `relations.rs` (auteurs, séries, tags : get-or-create, nom de tri dérivé `derive_sort_name`, `set_author_sort`), `books.rs` (`create`, `update`, `delete`, `load`, `add_file`, `update_file_path`, `find_by_sha`, `find_by_title_author`, `set_title_sort`, `set_cover`), `search.rs` (`sync_fts`, `fts_query`, `search` avec `Scope`). Les fonctions prennent une `&Connection` : on les appelle dans `Db::write`, ce qui donne la transaction. `BOOK_SELECT` et `book_from_row` sont `pub(crate)` pour la fiche 04.
- Vérifié : fmt, clippy `-D warnings`, 44 tests verts (15 de `books.rs`, 8 de `search.rs` : tous les cas de `core_test.go` et `sort_test.go` hors listes et pagination, qui sont en fiche 04). Bug du Go corrigé et testé : `delete` vide `content_fts` par `book_id`.
- Écarts : `create` renvoie l'id sans remplir le livre (le Go remplit les ids dans la structure) ; un livre inconnu donne une erreur `anyhow`, pas un type dédié ; `fts_query` retire aussi le caractère NUL (erreur FTS5 sinon, le Go y est sujet aussi) ; la recherche renvoie des ids, la `Library` fera le reste.
- Non vérifié : lecture d'une vraie base (les dates écrites par le Go avec fractions sont lues par `jiff`, testé seulement sur des dates écrites par Rust) ; le comportement des séries/auteurs devenus orphelins n'a pas de nettoyage, comme en Go.
- Prochaine étape : fiche 04 (lecture, étagères et `Library` en mémoire).

### 2026-12-21 — Fiche 02 — Claude (Sonnet 5.5)
- Fait : `core/db.rs` (`Db` avec `read`/`write`, PRAGMA du Go, huit migrations copiées sans changement et listées en `include_str!`, `schema_version` une ligne par version, refus d'une base plus récente) ; `core/settings.rs` (mêmes clés camelCase, `normalize`, clés inconnues conservées, écriture atomique, fichier corrompu = erreur sans écrasement) ; `core/paths.rs` complété ; côté app : `app_state.rs` (global `AppData { db, settings }`, `update_settings`), fenêtre d'erreur de démarrage, langue et thème lus dans les réglages. Les boutons provisoires de la fiche 01 enregistrent maintenant dans `settings.json`.
- Vérifié : fmt, clippy `-D warnings`, 21 tests verts (15 en `core` : migrations, base arrêtée à la version 5, base trop récente, retour arrière d'une écriture, tous les cas de `settings_test.go` sauf l'écriture de `Update` qui est ici `save`). Lancement sur dossier neuf : `library.db` à la version 8, `settings.json` créé ; sur `settings.json` corrompu : erreur loguée, fichier intact.
- Écarts : pas de `Store` à verrou (le global GPUI suffit) ; `ImportMode` inconnu lu comme `copy` par un `deserialize_with` ; `AppData.db` porte un `#[allow(dead_code)]` jusqu'à la fiche 04.
- Non vérifié : la fenêtre d'erreur n'a pas été regardée à l'écran (la capture a été prise mais pas ouverte) ; l'ouverture d'une vraie bibliothèque copiée (à faire avec l'accord de l'utilisateur, 00-architecture §8) ; la réouverture par la version Go.
- Prochaine étape : fiche 03 (livres : écriture et recherche).

### 2026-12-21 — Fiche 01 — Claude (Sonnet 5.5)
- Fait : workspace `rust/` (crates `core` et `app`, Rust 1.100.1, profils comme Paraige) ; fenêtre 1180×760 (min 880×560) avec raccourcis Cmd+Q, `,`, O, F, `[` ; logs avec rotation ; `app.yml` généré (413 clés, 5 langues) ; `tr`, `tr_args`, `plural` ; thèmes clair et sombre tirés de `style.css` ; icônes et logo embarqués ; coquille minimale (barre de titre, barre latérale de 244 px, deux boutons provisoires thème et langue). `core` ne contient que `paths.rs` (dossier de config, `RELIURE_CONFIG_DIR`).
- Vérifié : `cargo fmt`, `clippy -D warnings` et `cargo test --workspace` (6 tests) verts ; l'app se lance et s'affiche en thème sombre (système), logo, texte traduit et boutons visibles.
- Écarts : les `tr_args`, `plural` et `ThemePreference::code` portent un `#[allow(dead_code)]` jusqu'à leur premier usage (fiches 02 et 05) ; le menu n'a pas de clé de traduction pour « Quitter » (texte anglais provisoire).
- Non vérifié : thème clair et mode « système » suivant macOS en direct ; changement de langue à l'écran ; taille minimale ; Windows et Linux. Les couleurs `bg`/`surface`… sont mappées sur les clés du thème mais pas comparées au pixel avec le Svelte.
- Prochaine étape : finir la checklist de la fiche 01 à l'œil (clair, langues), puis passer 01 à ✅ et commencer la fiche 02.

### 2026-12-21 — Préparation — Claude
- Fait : lecture du code Go et Svelte, de Paraige et de l'API gpui-kit 1.0 ; écriture de ce fichier et des fiches ; script de conversion des traductions, exécuté sur les 413 clés des cinq langues.
- Prototypé hors du dépôt : migrations du Go avec `rusqlite`, recherche sans accents, sidecar Lua, serveur `tiny_http`, copie de ZIP, vignettes (tests verts). Grille virtualisée et cache de couvertures : ils compilent, mais n'ont **pas été regardés à l'écran**.
- Non vérifié : chemin complet avec une vraie liseuse ; compilation croisée Windows et Linux avec ces dépendances.
- Prochaine étape : fiche 01.

## 9. Écarts voulus

**Bugs du Go à ne pas reproduire**

| Où | Problème | En Rust |
|---|---|---|
| `book_repo.go` `Delete` | `DELETE FROM content_fts WHERE rowid=?` alors que la clé est `book_id` depuis la migration 0007 : des fragments orphelins restent | `WHERE book_id = ?` |
| `content_repo.go` | Position trouvée dans le texte en minuscules puis appliquée à l'original : décalage si la minuscule n'a pas la même longueur | Travailler sur les frontières de caractères de l'original |
| `content_repo.go` | FTS ignore les accents, la mise en évidence non | Comparer avec la même clé sans accents |
| `watch_folder_service.go` | Changer « supprimer la source » ou le mode d'import ne met pas à jour la boucle en cours | Relire les réglages à chaque passage |
| `catalog.go` `UpdateBook` | Tous les auteurs repassent au rôle `aut` | Garder le rôle des auteurs déjà liés au livre |
| `opds` | Lien `self` de la recherche non échappé | Encoder `q` |
| `calibre` | Aucun délai sur les sockets : une liseuse éteinte bloque la session | Délais de lecture et d'écriture (fiche 18) |

**Différences assumées**

- Textes français codés en dur dans le Go et le Svelte (« Sans auteur », « Autres », unités `Ko`/`Mo`, dates) : ils passent par les traductions.
- Tris insensibles à la casse **et** aux accents partout, pas seulement dans la barre latérale.
- Édition rapide virtualisée (le Svelte ne l'est pas).
- Windows et Linux : le sélecteur ne sait pas mélanger fichiers et dossiers ; l'import y propose deux entrées de menu.

## 10. Vocabulaire

| À l'écran | Code | Go d'origine |
|---|---|---|
| Barre latérale | `ui/sidebar.rs` | `Sidebar.svelte` |
| Barre d'outils, bandeau de sélection | `ui/toolbar.rs`, `ui/batch_bar.rs` | `App.svelte` |
| Grille / liste | `pages/books.rs` | `BookGrid.svelte` |
| Tuiles auteurs, séries, tags | `pages/groups.rs` | `GroupGrid.svelte` |
| Fiche du livre (panneau de droite) | `pages/book_detail.rs` | `BookDetail.svelte` |
| Édition rapide | `pages/quick_edit.rs` | `QuickEditTable.svelte` |
| Étagère | `SmartShelf`, `pages/shelves.rs` | `SmartShelves.svelte` |
| Découvrir | `pages/discover.rs` | `Discover.svelte` |
| Liseuse | `calibre/`, `device.rs` | `calibre_service.go` |
| Envoyer | `device_sync::send_books` | `SendBooks` |
