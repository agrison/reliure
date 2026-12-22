# 11 — Opérations sur les livres

Taille L · Dépend de 04, 09 · Go : `cmd/app/{catalog,metadata_service,trash}.go`, `library_service_test.go`, `reading_service_test.go`

## Objectif

Toute la logique d'édition, dans `core` et testée, avant les écrans. **La fiche la plus risquée pour les fichiers de l'utilisateur** : tests d'abord.

## `catalog/edit.rs`

```rust
pub fn update_book(ctx: &Catalog, update: &BookUpdate) -> Result<()>;
pub fn remove_book(ctx: &Catalog, id: i64) -> Result<RemoveResult>;
pub fn batch_set_series(ctx: &Catalog, ids: &[i64], series: &str, start: f64) -> Result<()>;
pub fn regenerate_covers(ctx: &Catalog, on_progress: …) -> Result<CoverResult>;
pub fn set_reading_state(…); pub fn set_rating(…); pub fn set_title_sort(…); pub fn set_author_sort(…);
pub struct Catalog { pub db: Arc<Db>, pub settings: Settings, pub covers_dir: PathBuf }
```

### `update_book`, dans cet ordre

1. Charger le livre d'origine.
2. Valider : titre obligatoire, index de série numérique (virgule acceptée), auteurs et tags nettoyés et dédoublonnés sans tenir compte de la casse.
3. Auteurs déjà liés : garder leur rôle ; nouveaux : `aut`.
4. Enregistrer en base.
5. Déplacer les fichiers **gérés** seulement, c'est-à-dire situés sous `library_dir`. Un fichier référencé ailleurs ne bouge jamais.
6. Mettre à jour les chemins en base, puis supprimer les dossiers parents devenus vides (jamais `library_dir`).
7. Échec en 5 ou 6 : remettre les fichiers à leur place **et** l'ancien livre en base. Si le retour échoue aussi, le dire dans l'erreur.
8. Si `write_metadata_to_file` : réécrire les EPUB. Un échec est un avertissement, pas une annulation.

« Sous `library_dir` » se teste par composants (`Path::starts_with`), pas par préfixe de texte : `/Livres2` n'est pas dans `/Livres`.
Changement de casse seulement (`dune` → `Dune`) sur un disque insensible à la casse : la cible « existe déjà », mais c'est le même fichier. À tester.

### `remove_book`

Fichiers gérés → corbeille ; fichiers externes conservés. Si la corbeille échoue, **le livre reste en base**. Ensuite seulement : base, puis couverture. Le résultat dit combien de fichiers ont été jetés et gardés.

`trash.rs` : mêmes commandes que le Go. `osascript` (Finder), PowerShell, `gio trash` / `kioclient5` / `kioclient`. Chemin passé en **argument** ou échappé comme dans `trash.go`, jamais collé tel quel dans un script. Une variable d'injection pour les tests : champ `trash: fn(&Path) -> Result<()>` dans `Catalog`.

### État de lecture

`{ status, percent, page, total_pages, clear }` : `clear` efface ; page et total donnent le pourcentage ; `complete` → 100 % ; statut vide et progression > 0 → `reading`. Date du jour en UTC. La note est conservée.

### Couvertures

`regenerate_covers` : seulement les livres sans couverture. Signaler à l'UI les images à retirer du cache.

## Tests

Porter `TestManagedPath`, `TestRemoveBook*`, `TestUpdateBookMoves…`, `TestBatchSetSeries…`, `TestSetReadingStateManual`. Ajouter :

- déplacement impossible (dossier cible en lecture seule) → base et fichiers comme avant ;
- cible déjà occupée → ` (2)` ;
- changement de casse seul ;
- rôle `trl` ou `ctb` conservé après modification du titre ;
- livre à deux fichiers, l'un géré et l'autre externe.
