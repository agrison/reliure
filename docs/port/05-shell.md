# 05 — État de l'app, barre latérale, barre d'outils

Taille L · Dépend de 04 · Svelte : `App.svelte`, `lib/Sidebar.svelte` · captures `home.png`, `currently_reading.png`

## Objectif

La coquille complète : navigation, recherche, filtres, notifications. La zone centrale peut rester une liste de titres jusqu'à la fiche 06.

## `app_state.rs`

Modèle : Paraige. Contenu : 00-architecture §4. Ajouter le canal d'évènements :

```rust
pub enum AppEvent {
    LibraryChanged,
    ImportProgress(ImportProgress), ImportDone(Summary),
    Device(DeviceStatus), SendProgress(SendProgress), StatsUpdated,
    Error(String),
}
```

Le récepteur est lu dans un `cx.spawn` au démarrage (exemple dans [`snippets/virtual_grid.rs`](snippets/virtual_grid.rs)). Les variantes s'ajoutent avec leur fiche. Regrouper les `LibraryChanged` rapprochés (≥ 250 ms) pendant un import.

## `nav.rs`

```rust
pub enum Route {
    Books(Filter), Groups(GroupKind), Dashboard, QuickEdit, Settings, Discover,
    Annotations, Shelves, ContentOccurrences { query: String, scope: Scope, title: String },
}
pub enum Filter { All, Author(i64), Series(i64), Tag(i64), Status(ReadingStatus), Shelf(i64) }
```

Route de départ : `Books(All)`, ou `RELIURE_START_PAGE`. Retour visible quand on vient d'un groupe ; le Svelte montre précisément quand.

## Barre latérale (244 px)

```
[logo] Reliure
  Tableau de bord
  Tous les livres            128
  ● En cours                   3     (seulement si > 0 ; pastille accent)
  ● Terminés                  41     (vert)
  ● Abandonnés                 2     (gris)
  Édition rapide
  Étagères                     4     (si featureSmartShelves)
     À lire bientôt           12
  Découvrir                          (si featureDiscover)
  Annotations                 57     (si > 0)
  ▾ Auteurs                          (ouvert par défaut)
  ▸ Séries
  ▸ Tags
──────────────
  ● OPDS  192.168.…:8088             (si activé)
  ● Liseuse connectée / en attente   (si activé)
  Réglages
```

- Des centaines d'auteurs : la liste doit être virtualisée. Aplatir toute la barre en `Vec<SidebarRow>` et la dessiner avec **une seule** `uniform_list` à lignes de même hauteur ; pied de page fixe à part.
- Une entrée sans page prête ouvre un état vide « à venir » jusqu'à sa fiche.

## Barre d'outils

Retour · titre · nombre · recherche · mode (livres, auteurs, séries, tags) · tri (titre, auteur, ajout) · grille/liste · filtre liseuse (fiche 19) · **Importer** (fiche 10).

- Recherche : délai de 200 ms, en arrière-plan, la dernière demande gagne. Limitée à la vue courante (`Scope`). En mode groupes, filtre les noms localement.
- Résultats dans l'ordre de pertinence tant que la recherche n'est pas vide.
- Effacer la recherche rend la vue précédente. Changer de vue : voir dans `App.svelte` ce qui est remis à zéro.
- Si la vue de lecture active devient vide : retour à « Tous ».

## Autres

- Notifications : `window.push_notification`, délai standard de 5 s de GPUI Kit.
- États vides (bibliothèque vide, recherche sans résultat) : textes existants dans `app.yml`.
- Focus : le `Shell` garde un `focus_handle`, sinon les raccourcis sont ignorés. Échap ferme le panneau ouvert, puis vide la sélection.

## Tests

Fonctions pures : `sidebar_rows(library, settings, open_groups)`, `visible_books(library, filter, sort, search_ids)`.

## Checklist

- [x] Compteurs des entrées vérifiés sur la base de test et dans les tests de navigation. Un seul élément actif à la fois.
- [x] Défilement et sélection vérifiés avec 2 000 auteurs.
- [x] Remplacer rapidement une requête affiche le résultat de la dernière saisie.
- [x] Cmd+F, Cmd+`,`, Cmd+`[`, Échap.
- [x] À la taille minimale, rien ne se chevauche en clair ou en sombre.
