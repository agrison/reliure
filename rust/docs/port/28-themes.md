# 28 — Thèmes de couleurs supplémentaires (comme Paraige)

Taille S · Dépend de 01, 14 · Pas d'équivalent Go (ajout, demande de l'utilisateur) · Référence : `/Users/alex/dev/agrison/paraige/paraige-rs/crates/app/{src/themes.rs,themes/paraige.json,src/pages/settings_themes.rs}`

Reliure n'a aujourd'hui que « Reliure Light » et « Reliure Dark » (`themes/reliure.json`). Cette fiche ajoute les thèmes colorés de Paraige : **Premium** (sombre, or et argent), **Océan** (sombre, bleu profond), **Sable** (clair, bronze chaud). Elle peut se faire à tout moment après la 14 ; la faire avant la 25 (parité).

## Réglage

`ThemePreference` (`app/src/themes.rs`) passe de 3 à 6 valeurs : `System`, `Light`, `Dark`, `Premium`, `Ocean`, `Sand`. Codes stockés dans le réglage `theme` : `system`, `light`, `dark`, `premium`, `ocean`, `sand`. **Un code inconnu retombe sur `system`** (déjà le cas). Aucune migration : les anciennes valeurs restent valides.

Comme dans Paraige, un thème coloré est soit clair soit sombre :

| Préférence | Thème clair | Thème sombre | Mode imposé |
|---|---|---|---|
| System | Reliure Light | Reliure Dark | suit l'OS |
| Light / Dark | Reliure Light | Reliure Dark | clair / sombre |
| Premium | Reliure Light | Premium | sombre |
| Ocean | Reliure Light | Océan | sombre |
| Sand | Sable | Reliure Dark | clair |

## Fichier de thèmes

Copier de Paraige dans `rust/crates/app/themes/reliure.json` les thèmes **Premium**, **Océan** et **Sable** (53 à 59 couleurs chacun, format gpui-component), sans toucher à « Reliure Light/Dark » ni à leurs couleurs actuelles.

À adapter : les trois thèmes de Paraige viennent d'une application de comptes. Garder leurs couleurs de fond, de texte, de bordure, de barre latérale, de boutons et de saisie ; **ne pas reprendre** les clés propres à Paraige (en-tête de tableau, vert/rouge gains et pertes) si elles n'existent pas dans Reliure. Les couleurs des statuts de lecture et des étoiles (fiche 06, 12, 21) viennent de `cx.theme()` : vérifier qu'elles restent lisibles dans les trois thèmes (en particulier `success`, `warning`, `primary`).

## Code

- Constantes `PREMIUM`, `OCEAN`, `SAND` ; table `configs(preference, cx)` et `mode(preference)` comme ci-dessus ; `apply` les utilise. `ThemePreference::ALL`, `code`, `from_code`, `i18n_key`.
- Paraige lit le JSON dans un `thread_local` : à reprendre si `all_configs()` reparse à chaque appel (ici il parse à chaque `config`, ce qui est sans importance : 5 appels au changement de thème).
- `preview(preference, dark, cx) -> Preview` pour dessiner les miniatures (fond, barre latérale, texte, primaire…).

## UI

Réglages, onglet **Apparence** : remplacer les trois boutons par une grille de tuiles (6), chacune avec une miniature (sur `System` : moitié claire, moitié sombre), le nom, le choix courant entouré. Voir `settings_themes.rs` de Paraige. Le changement est immédiat et enregistré.

Textes (`app.yml`, 5 langues) : `settings.theme.system`, `.light`, `.dark`, `.premium`, `.ocean`, `.sand` (existent déjà pour les trois premiers ; garder leurs clés actuelles). Noms propres identiques dans toutes les langues : « Premium », « Océan » / « Ocean », « Sable » / « Sand » traduits.

## Tests

- tous les thèmes du JSON se chargent et fusionnent avec le thème par défaut (test de Paraige `every_theme_loads`, noms attendus mis à jour) ;
- `from_code` ↔ `code` pour les six valeurs ; code inconnu → `System` ;
- `configs` / `mode` : tableau ci-dessus.

## Checklist

- [ ] Les six thèmes s'appliquent d'un clic, sans redémarrage, et sont conservés après relance.
- [ ] Pour chacun : barre latérale, grille de couvertures, fiche du livre, Réglages, Édition rapide, tableau de bord : aucun texte illisible, aucun fond resté de l'autre thème.
- [ ] Étoiles, barre de progression, pastilles de statut et calendrier (fiche 21) lisibles.
- [ ] `System` suit toujours le thème de l'OS en direct.
