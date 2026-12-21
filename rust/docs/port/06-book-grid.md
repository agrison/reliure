# 06 — Grille, liste, groupes, couvertures

Taille L · Dépend de 05 · Svelte : `lib/BookGrid.svelte`, `lib/GroupGrid.svelte` · captures `home.png`, `home_list.png`

## Objectif

L'écran principal, fluide avec 10 000 livres. **C'est la fiche où la performance se joue.**

## Grille

Partir de [`snippets/virtual_grid.rs`](snippets/virtual_grid.rs) : une `uniform_list` dont chaque ligne contient N couvertures.

```
┌──────────┐
│ ○      ★4│  rond de sélection (haut gauche) · note (haut droite, or)
│ couvert. │
│ ✎ 3    ▣ │  notes (bas gauche) · présence liseuse (bas droite)
│▓▓▓▓░░░░░░│  progression, 5 px ; verte si terminé
└──────────┘
Titre          (une ligne, coupée)
Auteurs        (une ligne, atténués)
```

- Cellule de 148 px au moins, couverture 2:3, N = largeur utile / (148 + espace). Répartir le reste pour remplir la largeur.
- **Largeur utile** : le prototype la déduit de la fenêtre moins 244 px. C'est suffisant ; sinon mesurer le conteneur.
- Hauteur de ligne constante, exigée par `uniform_list` : titre et auteurs toujours sur une ligne.
- Changer N garde visible le premier livre affiché (`scroll_to_item`).
- `render` ne fabrique que les lignes demandées et n'alloue pas de texte : préparer un `CardView` par livre (`SharedString`, initiales, teinte, badges) dans le modèle de la page.

**Couverture absente** : dégradé et initiales des deux premiers mots. Teinte : `h = (h * 31 + code) % 360` sur les unités UTF-16 du titre (`encode_utf16`), pour garder les couleurs actuelles. `hsl(h, 45 %, 42 %)` → `hsl(h + 40, 45 %, 26 %)`, à 145°.

## Cache de couvertures

[`snippets/cover_cache.rs`](snippets/cover_cache.rs) : garde les N dernières images. Commencer à 300. Une couverture de 267×400 décodée pèse ~0,4 Mo.

- Capacité toujours supérieure au nombre de couvertures visibles, sinon elles clignotent.
- Ajouter `remove(path)` pour une couverture remplacée (fiches 11 et 22).
- Le parcours linéaire pour trouver la plus ancienne suffit à cette taille.

## Liste

Même `uniform_list`, une ligne par livre : case, vignette 40×58, titre et auteurs, série « Cycle #2 », note, « Lu » ou « 42 % », « Sur la liseuse », formats.

## Sélection

Reprendre le comportement du Svelte pour le clic sur la couverture (ouvrir) et sur le rond (sélectionner). Maj+clic et Cmd+clic avec `next_selection` de Paraige : petit plus gratuit. La sélection est un `HashSet<i64>` gardé par la page, vidé au changement de vue.

## Groupes

Tuiles de 220 px au moins : pastille à initiales, genre, nom, nombre. Cliquer ouvre les livres du groupe, avec retour. Même grille virtualisée.

## Tests

`columns_for(width)`, `initials`, `cover_hue` (valeurs comparées à celles du Svelte), `row_range`.

## Checklist

- [ ] 10 000 livres, en release : défilement rapide jusqu'en bas sans à-coup ni couverture fausse.
- [ ] Mémoire stable après plusieurs allers-retours.
- [ ] Redimensionner : la grille se réorganise, la position reste.
- [ ] Badges lisibles sur couvertures claires et foncées.
- [ ] Livre sans couverture, sans auteur, au titre très long.
