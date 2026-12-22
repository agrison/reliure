# 01 — Démarrage : workspace, fenêtre, thème, traductions

Taille M · Dépend de : rien · Go : `cmd/app/main.go`, `frontend/public/style.css`, `frontend/src/lib/i18n/`

## Objectif

Une fenêtre Reliure native, vide mais à la bonne taille, aux bonnes couleurs en clair et sombre, avec des textes traduits.

## Étapes

1. **Workspace** `rust/` comme en 00-architecture §3. Partir de `paraige-rs/Cargo.toml`, `rust-toolchain.toml`, `.gitignore`. Ne prendre que les dépendances utiles à cette fiche ; chaque fiche ajoutera les siennes. Ne pas copier les correctifs `vendor/` de Paraige (celui de Windows arrive en fiche 26). Versionner `Cargo.lock`.
2. **`main.rs`** : modèle `paraige-rs/crates/app/src/main.rs`, sans verrouillage ni mise à jour.
   - fenêtre 1180×760, minimum 880×560, titre « Reliure », base `TitleBar::window_options()` ;
   - actions `Quit`, `OpenSettings`, `Import`, `Find`, `GoBack` ; raccourcis avec `primary!` : Q, `,`, O, F, `[` ;
   - l'app se termine quand la dernière fenêtre se ferme, comme le Go ;
   - si l'ouverture échoue : log d'erreur puis `cx.quit()`.
3. **`logging.rs`** : copier celui de Paraige, fichier `reliure.log` dans `<config>/logs/`.
4. **Traductions**
   ```bash
   cd rust && python3 tools/port-i18n.py ../frontend/src/lib/i18n crates/app/locales/app.yml
   ```
   Résultat attendu : `413 keys`, aucune ligne `missing`. Puis `i18n.rs` avec `tr` et `tr_args` (00-architecture §6). À partir de là, `app.yml` se modifie à la main : ne pas relancer le script.
5. **Thème** `themes.rs` + `themes/reliure.json`, format et fusion de Paraige.
6. **`assets.rs`** : icônes Lucide supplémentaires par `icon_assets!`. Compilées dans le prototype : `LayoutDashboard, LibraryBig, Zap, Rows3, Compass, StickyNote, LayoutGrid, List, Tablet, X, Trash, RefreshCw, ArrowLeftRight, Download, Settings, Pencil`. Embarquer aussi `frontend/public/reliure-logo.png`.
7. **`shell.rs`** minimal : `TitleBar`, barre latérale vide de 244 px, zone principale avec un texte traduit et un bouton clair/sombre provisoire.

## Couleurs

Les transparences du CSS sont précalculées sur le fond `bg-0`.

| Rôle CSS | Clair | Sombre | Clés du thème |
|---|---|---|---|
| bg-0 | `#F5F6F8` | `#0E0F13` | `background`, `title_bar.background` |
| bg-1 | `#FFFFFF` | `#16171D` | `sidebar.background`, `popover.background` |
| panel | `#FFFFFF` | `#14151A` | `group_box.background`, `table.background`, `list.background` |
| surface | `#ECEDEF` | `#16171B` | `secondary.background`, `muted.background`, `button.secondary.background` |
| surface-hi | `#E4E5E7` | `#1F2024` | `secondary.hover.background`, `list.hover.background`, `accent.background`, `sidebar.accent.background` |
| border | `#DADBDD` | `#242528` | `border`, `input.border`, `sidebar.border`, `title_bar.border` |
| border-hi | `#C4C5C6` | `#353539` | bordure au focus et au survol |
| text | `#1A1D24` | `#F3F5FA` | `foreground` et les `*.foreground` |
| muted | `#59616E` | `#98A1B4` | `muted.foreground` |
| faint | `#8B93A1` | `#6B7488` | `palette.rs` |
| accent | `#4F6EF2` | `#7C9CFF` | `primary.background`, `ring`, `link`, `progress.bar.background` |
| accent-ink | `#FFFFFF` | `#0B1020` | `primary.foreground` |
| ok | `#16A34A` | `#4ADE80` | `success.background` |
| danger | `#DC2626` | `#F87171` | `danger.background` |

`radius` : 9, `radius.lg` : 12. La liste complète des clés est dans `gpui-component/src/theme/schema.rs`. `--inset` (fond des barres de progression et du calendrier) : noir à 5 % en clair, à 26 % en sombre ; dans `palette.rs`.

## Tests

- Chaque clé d'`app.yml` a les cinq langues ; chaque `tr("…")`/`tr_args("…")` du code existe.
- `tr_args` remplace tous les paramètres, et un `{…}` contenu dans une valeur n'est pas remplacé à son tour.
- Les deux thèmes se chargent.

## Checklist

- [ ] La fenêtre s'ouvre à la bonne taille et refuse de passer sous le minimum.
- [ ] Clair, sombre et « système » (changement de macOS suivi en direct).
- [ ] Cmd+Q quitte ; fermer la fenêtre aussi.
- [ ] Les accents s'affichent ; une autre langue s'applique sans relancer.

## Pièges

- Premier build long (toute la pile GPUI) ; ensuite incrémental.
- Sur macOS, réserver la place des trois boutons de fenêtre : `TitleBar` le fait.
