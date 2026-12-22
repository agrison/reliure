# 09 — Import

Taille M · Dépend de 03, 08 · Go : `internal/library/*` et ses tests

## Objectif

Le pipeline complet, sans UI : analyser en parallèle, enregistrer sur un seul fil.

```rust
pub struct ImportConfig { pub mode: ImportMode, pub library_dir: PathBuf, pub covers_dir: PathBuf,
                          pub thumbnail_max: u32, pub workers: usize, pub merge: bool }
pub enum Outcome { Imported, Attached, Duplicate, Failed }
pub fn import(db: &Db, config: &ImportConfig, paths: Vec<PathBuf>,
              cancel: &AtomicBool, on_progress: impl FnMut(Progress)) -> Summary;
pub fn scan(root: &Path) -> Result<Vec<PathBuf>>;
```

## Déroulement

```
fil appelant            workers (std::thread::scope)         fil appelant
chemins ── file ──▶ métadonnées, SHA-256, couverture ── mpsc borné ──▶ commit ──▶ on_progress
```

- Distribution : un `AtomicUsize` sur `&paths` suffit. Résultats dans `mpsc::sync_channel(workers)` pour borner la mémoire. L'annulation est testée avant chaque fichier.
- **Amélioration permise** : réduire la vignette dans le worker et non au commit, comme en Go. C'est le plus coûteux de l'import.
- Ordre du commit : même SHA → `Duplicate` ; même titre et auteur (si `merge`) → `Attached` ; sinon nouveau livre.
- Mode copie : `LibraryDir/Auteur/Titre/Titre.ext`, suffixe ` (2)` si le nom est pris. Mode référence : le chemin d'origine, **sans rien copier**.
- Si la base échoue, supprimer la copie que l'on vient de créer, **jamais l'original** de l'utilisateur.
- Copier hors du verrou de la base, puis une transaction courte par livre.
- Une couverture illisible n'est pas une erreur d'import.

`organize.rs` : `sanitize` (caractères réservés → `_`, espaces et points retirés aux extrémités, 150 caractères), « Unknown Author », « Untitled ». Garder ces noms anglais : ce sont des dossiers déjà créés.
`remote_path.rs` : modèle de chemin distant, variables `title authors author series series_index tags language` ; segments vides retirés.
`scan` : récursif, dossiers cachés ignorés, trié, extensions `.epub` et `.pdf`.

## Tests

Porter `library_test.go` (dont annulation et concurrence), `remote_path_test.go`, `metadata_write_test.go`. Ajouter : deux fichiers identiques dans le **même** import donnent un importé et un doublon ; en mode référence, l'original reste après un échec de base.

## Pièges

- Windows : `sanitize` doit aussi traiter les noms réservés si le Go le fait ; sinon le noter au §9 de RUST.md.
- Copier puis renommer dans le même dossier : pas de fichier à moitié écrit au nom final.
