# 16 — Étagères intelligentes

Taille M · Dépend de 06 · Go : `cmd/app/smart_shelves.go`, `smart_shelves_test.go` · Svelte : `lib/SmartShelves.svelte` · capture `dynamic_shelf.png`

## Évaluation (`shelves.rs`)

```rust
pub fn matches(rule: &Rule, book: &Book, library: &Library, device: Option<&HashMap<i64, Presence>>, now: Timestamp) -> bool;
pub fn books_of(shelf: &SmartShelf, library: &Library, device: Option<&HashMap<i64, Presence>>, now: Timestamp) -> Vec<i64>;
```

| Champ | Remarque |
|---|---|
| `title author series tag language format` | texte, sans tenir compte de la casse, **accents compris** (`é` ≠ `e`), comme en Go |
| `reading_status` | `unread` si aucun état |
| `on_device` | `present`, `absent` ou `unknown` ; sans liseuse connectée, vrai seulement si la valeur est `unknown`, quel que soit l'opérateur |
| `added_within_days` | nombre de jours calendaires, opérateur ignoré ; valeur non numérique ou négative = faux |

Opérateurs : `is`, `is_not`, `contains`, `not_contains`, `exists`, `not_exists` ; vide = `is`. Aucune règle = tous les livres. `all` / `any`. Champ inconnu = aucune valeur : seuls `is_not`, `not_contains` et `not_exists` sont vrais. Opérateur inconnu = faux.

Pour un champ à plusieurs valeurs (auteurs, tags), `is_not` et `not_contains` exigent qu'**aucune** valeur ne corresponde ; `is` et `contains`, qu'**une** corresponde. `contains` avec une valeur vide est faux, `not_contains` est vrai.

Les nombres de la barre latérale se calculent une fois par version de `Library` ou changement d'état de la liseuse, jamais dans `render`. Normaliser les valeurs des règles une fois par étagère, pas une fois par livre.
La fiche 19 fournira les états de présence à l'évaluation de la bibliothèque. Jusque-là, l'app évalue les règles comme lorsque la liseuse est déconnectée.

## UI

Page à deux colonnes : liste des étagères ; éditeur (nom, toutes / au moins une, règles, aperçu du nombre). Champ, opérateur, valeur, retirer ; ajouter une règle. Valeurs guidées pour les statuts, formats et la liseuse. Supprimer demande confirmation.

## Tests

Porter `smart_shelves_test.go`, plus un test par opérateur et le cas « liseuse absente ».

## Checklist

- [x] Étagères existantes : les dix étagères du même jeu de données comptent chacune 1 000 livres en Go et en Rust.
- [x] 10 étagères sur 10 000 livres : ouverture successive des dix vues, avec le résultat attendu à chaque changement.
