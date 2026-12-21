# 23 — Découvrir

Taille M · Dépend de 10 · Go : `internal/{gutenberg,standardebooks}/*`, `cmd/app/gutenberg_service.go` et leurs tests · Svelte : `lib/Discover.svelte` · capture `discover.png`

## `discover/`

- **Gutenberg** : catalogue CSV officiel, en cache dans `<config>/gutenberg/`, renouvelé après 30 jours, ancien utilisé en cas d'échec. Lignes `Type == "Text"`. Recherche en mémoire par termes, 36 par page. EPUB : `.epub3.images` → `.epub.images` → `.epub.noimages`. Ne pas passer à Gutendex : essayé, trop lent.
- **Standard Ebooks** : liste des dépôts par l'API GitHub, en cache 7 jours, 100 par page. Adresses déduites du nom `auteur_titre[_traducteur]`.
- `enum Source { All, Gutenberg, StandardEbooks }`, `match`, pas de trait.

Le CSV compte des dizaines de milliers de lignes : l'analyser une seule fois, en arrière-plan, et garder pour chaque livre son texte de recherche déjà normalisé. Le libérer en quittant la page si la mémoire dépasse le budget. Téléchargement vers un fichier temporaire puis renommage, sinon un cache tronqué reste 30 jours.

**Import** : téléchargement (100 Mio au plus, lire avec `into_reader`/`as_reader` borné) dans un dossier temporaire, puis `library::import` en **mode copie forcé** : le fichier temporaire va disparaître.

## UI

Recherche à Entrée, langue (`fr` par défaut ; passer à Standard Ebooks avec `fr` bascule sur `en`), source, pagination, message d'attente après 4 s. Cartes avec source et langue ; bouton ajouter → en cours → ajouté / doublon / échec, **par carte**. L'état des cartes survit au changement de page.

## Tests

Porter `gutenberg_test.go`, `standardebooks_test.go`. Ajouter : téléchargement interrompu → ancien cache intact ; fichier trop gros refusé.

## Checklist

- [ ] Premier lancement sans cache, puis avec, puis réseau coupé.
- [ ] Ajouter un livre de chaque source ; l'ajouter deux fois.
