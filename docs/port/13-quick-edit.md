# 13 — Édition par lot et édition rapide

Taille L · Dépend de 11, 12 · Go : `catalog.go` (`QuickEditRows`, `SaveQuickEdits`) · Svelte : `App.svelte` (bandeau), `lib/QuickEditTable.svelte`

## Bandeau de sélection

Visible dès qu'un livre est sélectionné : « 5 sélectionnés », série, index de départ, **Assigner**, « Envoyer vers {liseuse} » (fiche 19), Annuler. Les ids partent **dans l'ordre affiché**, pas dans celui des clics : les index de série en dépendent.

## `catalog/quick_edit.rs`

```rust
pub struct QuickRow { pub id: i64, pub updated_at: String, pub title: String, /* … colonnes en texte */ }
pub fn rows(library: &Library) -> Vec<QuickRow>;
pub fn save(ctx: &Catalog, rows: &[QuickRow]) -> QuickSaveResult; // { updated, failed, errors, rows }
```

- Chaque ligne est indépendante : une erreur n'annule pas les autres.
- Conflit si `updated_at` (à la seconde) a changé : « livre modifié depuis le chargement ».
- Le résultat rend les nouvelles dates, pour pouvoir enregistrer une seconde fois.
- Listes séparées par `,`, `;` ou retour à la ligne (`splitQuickList`).

## Tableau

`DataTable` avec `cell_selectable`. Colonnes : ID (figée), titre, titre de tri, auteurs, série, index, tags, langue, date, ISBN, chemin KOReader (case + texte).

- **Un seul `InputState`**, déplacé dans la cellule en cours d'édition. Surtout pas un champ par cellule.
- Entrée ou double-clic : éditer. Entrée : valider et descendre. Tab / Maj+Tab : valider et passer à la cellule voisine. Échap : annuler la cellule. Flèches : se déplacer.
- Modifications dans `HashMap<i64, QuickRow>` ; cellule modifiée teintée, ligne en erreur en rouge avec le message en infobulle.
- En haut : filtre, nombre de lignes, « 7 modifiés », Recharger (confirmation si modifications), Enregistrer. Cmd+S.
- Quitter la page avec des modifications : confirmation.
- Une nouvelle version de la `Library` ne touche pas aux lignes modifiées.

Copier/coller de plages et recopie vers le bas : **hors port** (absents du Svelte).

## Tests

Porter `TestQuickEditRowsAndSave`, `TestSaveQuickEditsReportsConflictsPerRow`. Ajouter `next_cell(position, touche, lignes, colonnes)` en fonction pure.

## Checklist

- [ ] 10 000 lignes : défilement et saisie immédiats.
- [ ] Modifier 20 livres au clavier seul, enregistrer, vérifier.
- [ ] Une ligne à l'index invalide échoue, les autres passent.
