# 15 — Recherche dans le contenu

Taille L · Dépend de 08, 12, 14 · Go : `internal/content/*`, `internal/core/content_repo.go` et leurs tests · Svelte : `lib/ContentResults.svelte`, `lib/ContentOccurrences.svelte` · captures `fulltext*.png`

## Objectif

Indexer le texte des livres, puis afficher les passages trouvés sous la grille.

## Extraction (`content/extract.rs`)

- **EPUB** : entrées `.xhtml .html .htm` dans l'ordre de l'archive ; 2 Mio par entrée, 2 000 000 caractères au total ; `script` et `style` retirés, balises retirées, entités décodées, espaces réduits.
- **PDF** : chaînes littérales d'au moins 3 lettres, fragments d'environ 2 500 caractères. Résultat médiocre sur beaucoup de PDF : c'est aussi le cas en Go.
- Balises : un petit automate sur les caractères. Pas de regex sur 2 Mio de HTML.

## Index (`content/index.rs`)

- Un livre : meilleur fichier (EPUB, puis PDF), extraction **hors du verrou**, puis une transaction : effacer les fragments par `book_id`, insérer les nouveaux (4 000 caractères au plus), mettre à jour `content_index`.
- Échec : `mark_failed`, message coupé à 500 octets **sur une frontière de caractère**.
- `reindex_all` : en arrière-plan, extraction sur quelques threads (`available_parallelism` / 2), un seul écrivain, annulable, avec progression.
- Déclencheurs : démarrage et fin d'un import (livres sans entrée dans l'index), activation du réglage et bouton « Réindexer » (tous les livres). Désactiver conserve l'index et arrête le travail en cours.

## Recherche (`content/search.rs`)

- `snippets(conn, query, scope, books, hits)` : 20 livres, 4 extraits chacun, et le nombre restant.
- `occurrences(conn, query, scope, page)` : plusieurs mentions dans un même fragment donnent plusieurs résultats. 12 par page dans l'UI. Ordre : série, index, titre.
- Contexte : `minimal` (9 mots), `phrase`, `paragraph`.
- Frontières de mots : lettres, chiffres, `_`, `-`.

**Ne pas utiliser les marqueurs `[[[` `]]]` du Go.** Renvoyer directement les positions :

```rust
pub struct Excerpt { pub text: String, pub highlights: Vec<Range<usize>>, pub page: i64 }
```

Pour trouver les termes sans casse ni accents tout en gardant les positions de l'original : construire le texte normalisé **avec un tableau position normalisée → position d'origine**, caractère par caractère. Cela corrige les deux bugs de `content_repo.go` (RUST.md §9).

## UI

- Recherche activée : les livres trouvés par le contenu s'ajoutent après ceux trouvés par les métadonnées, sans doublon. Les extraits s'affichent sous la grille, groupés par livre, « p. 12 », termes surlignés (`StyledText` avec `HighlightStyle`).
- « Occurrences » ou « Voir … autres occurrences » ouvre la liste complète avec les boutons début, précédent, suivant et fin.
- La grille virtualisée et les extraits partagent l'écran. Le séparateur verticalement déplaçable règle la hauteur des extraits.
- Dans la fiche d'un livre, « Rechercher dans ce livre » ouvre la recherche et la limite à ce livre.
- Fiche du livre et tableau de bord affichent l'état de l'index (fiche 21).

## Tests

Porter `extract_test.go`, `content_repo_test.go`. Ajouter : « élégance » trouvé et surligné en tapant « elegance » ; texte contenant `İ` et des emoji ; livre supprimé absent des résultats.

## Checklist

- [x] Réindexer 200 livres : navigation et recherche fonctionnent pendant l'indexation.
- [x] Désactiver le réglage retire les extraits.
- [x] Recherche limitée à un auteur, à un livre.
