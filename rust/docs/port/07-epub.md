# 07 — EPUB : lecture et écriture

Taille L · Dépend de 01 · Go : `internal/formats/{format.go,epub/*}` et tous ses tests

## Objectif

Métadonnées, couverture et réécriture d'un EPUB, **sans jamais bloquer** sur un fichier mal formé.

## `formats/mod.rs`

L'interface `FormatHandler` et son registre deviennent :

```rust
pub enum Format { Epub, Pdf }
pub fn detect(path: &Path) -> Option<Format>;                   // par extension, comme en Go
pub fn metadata(format: Format, path: &Path) -> Metadata;       // repli : nom du fichier
pub fn cover(format: Format, path: &Path) -> Result<Option<Vec<u8>>>;
pub fn write_metadata(format: Format, path: &Path, metadata: &Metadata) -> Result<bool>; // false : non géré
```

`Metadata` = `BookMetadata` du Go, plus `degraded: Option<String>` pour garder l'erreur sans perdre le livre. Suffixes acceptés : `.epub .epub.images .epub.noimages .epub3 .epub3.images .kepub .kepub.epub`.

## Lecture

1. `META-INF/container.xml` → OPF. Repli : premier `*.opf` de l'archive.
2. Entrées ZIP : nom exact, puis sans tenir compte de la casse ; `href` décodé (`%20`) et relatif à l'OPF.
3. XML : comparer les **noms locaux** (`local_name()`), sans regarder les espaces de noms.
4. Ordre de priorité et cas particuliers : suivre `opf.go`. À ne pas oublier :
   - EPUB 3 `refines` : `role`, `file-as`, `belongs-to-collection` avec `collection-type` et `group-position` ;
   - EPUB 2 / Calibre : `calibre:series`, `calibre:series_index` (virgule acceptée), `calibre:title_sort` ;
   - rôles `aut` et `ctb` gardés, `bkp` et les noms contenant « calibre » ignorés ;
   - ISBN depuis `urn:isbn:`, `isbn:`, l'attribut `scheme` ou la forme du nombre.
5. Couverture : `<meta name="cover">` → propriété `cover-image` → id ou href contenant « cover » → première image. 32 Mio au plus.

## Écriture (`write.rs`)

Remplace l'intérieur de `<metadata>` et rien d'autre dans l'OPF. ISBN en premier, identifiant unique et meta de couverture gardés. `mimetype` en premier et non compressé ; toutes les autres entrées par `raw_copy_file` (vérifié avec `zip` 9). Fichier temporaire dans le même dossier, puis renommage : une erreur laisse l'original intact.

## Tests

Porter `epub_test.go` et `write_test.go` en entier. Garder une fabrique d'EPUB partagée dans `crates/core/tests/common/` : les fiches 09, 15 et 17 s'en servent. `TestCorpusRealEPUBs` lit un corpus local optionnel : même principe, ignoré s'il est absent.
Ajouter : une entité HTML (`&nbsp;`) dans l'OPF ; un OPF en UTF-16 ou avec BOM ; une archive tronquée.

## Pièges

- `quick-xml` est plus strict que le mode tolérant de Go : désactiver la vérification des balises fermantes et garder ce qui a été lu avant l'erreur.
- Ne jamais allouer d'après la taille annoncée par le ZIP : lire avec `take(limite)`.
- Dans l'écriture, ne pas passer l'OPF entier dans un modèle d'objets : on perdrait des éléments inconnus. Découper le texte, comme en Go.
