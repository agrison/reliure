# 25 — Parité et performances

Taille M · Dépend de 01 à 24

## 1. Fonctions

- Parcourir la table de parité (RUST.md §5) et chaque composant Svelte, contrôle par contrôle. Cocher, ou ouvrir une ligne ci-dessous.
- `grep -rn "port: fiche" crates/` : ne doit plus rien donner.
- Clés d'`app.yml` inutilisées : les lister. Chacune est soit un oubli, soit à supprimer.
- Chaque test Go a son équivalent ou une raison. Liste : `grep -rhn "^func Test" ../internal ../cmd`.
- Bugs du §9 : un test par ligne.

| Manque | Gravité | Décision |
|---|---|---|
| | | |

## 2. Compatibilité

Sur une copie : ouvrir avec Rust, modifier, rouvrir avec le Go, modifier, revenir. Rien ne se perd (base, réglages, inventaire, statistiques).

## 3. Performances

Écrire `crates/core/examples/make_library.rs` : bibliothèque synthétique déterministe (N livres, 2 000 auteurs, 300 séries, couvertures variées, états, annotations). Mesurer en **release** les budgets de 00-architecture §9 et remplir :

| Mesure | Budget | Résultat | Machine, date |
|---|---|---|---|
| Lancement → grille | 500 ms | 135 à 147 ms | release, 10 000 livres, 2026-12-22 |
| `Library::load` | 50 ms | 25 ms | idem |
| Tri, filtre | 16 ms | 0,07 à 2,1 ms | idem |
| Recherche | 30 ms | 0,8 à 1,6 ms | idem |
| Mémoire | 300 Mo | 141 à 143 Mo (grille affichée) | idem |
| Import de 500 EPUB | ≤ version Go | non mesuré | |

Mesurer avant d'optimiser. Ordre des suspects : allocations dans `render`, décodage des couvertures, verrou de la base gardé trop longtemps, `Library` rechargée trop souvent.

## 4. Robustesse et aspect

- Couper le WiFi pendant un envoi, débrancher le disque de la bibliothèque, disque plein, base verrouillée par une autre instance.
- Deux instances lancées en même temps : au minimum, ni perte ni blocage.
- Les cinq langues à la taille minimale : l'allemand déborde souvent.
- Clair et sombre sur toutes les pages.
- Navigation au clavier dans les formulaires et dialogues.

## Terminé quand

L'utilisateur a utilisé la version Rust quelques jours sur sa vraie bibliothèque, **après une sauvegarde**, et donne son accord.
