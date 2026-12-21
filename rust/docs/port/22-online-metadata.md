# 22 — Métadonnées en ligne

Taille L · Dépend de 12 · Go : `internal/metadata/*`, `cmd/app/metadata_service.go`, `metadata_test.go` · Svelte : `lib/MetadataMatch.svelte`

## `metadata/`

```rust
pub enum Source { GoogleBooks, OpenLibrary, Bnf }
pub fn search(client: &Client, query: &Query) -> Result<Vec<Candidate>>;
```

- Les trois sources en parallèle avec `std::thread::scope`, 12 s chacune. Erreur seulement si **toutes** échouent ; sinon indiquer celles qui manquent.
- `Client { agent: ureq::Agent, google_url, openlibrary_url, bnf_url }` : adresses remplaçables par un serveur local dans les tests, comme en Go.
- Requêtes, analyse et nettoyage HTML : suivre `googlebooks.go`, `openlibrary.go`, `bnf.go`, `lang.go`. BnF : XML SRU / Dublin Core avec `quick-xml`.
- Fusion par ISBN-13, ou titre + auteur + langue. Score : langue 100, couverture 20, description 15, ISBN 8, série 5, tags 3 ; **tri stable** (`sort_by` l'est, `sort_unstable_by` non).
- Couverture : 12 Mio au plus. `ureq` limite `read_to_vec` à 10 Mo par défaut : fixer la limite.
- `User-Agent` : celui du Go, sans rien de personnel.

`apply_online_metadata` = `update_book` (fiche 11), puis couverture facultative. Un échec de couverture est un avertissement. Retirer l'ancienne image du cache.

## UI

Boîte de dialogue large (`open_dialog`) :

```
[Titre] [Auteurs ; …] [ISBN] [Langue] [Chercher]
┌ Résultats ───────────┐┌ Fusion ──────────────────────────────┐
│ ▣ Titre  · Google    ││ ☑ Titre      [valeur]     actuel : … │
│   Auteur · 2019 · fr ││ ☑ Auteurs    [valeur] ⇄   actuel : … │
│ ▣ …                  ││ ☐ Tags …                             │
└──────────────────────┘│ ☑ Couverture  avant → après          │
                        └──────────────────────── [Appliquer] ─┘
```

- Recherche lancée à l'ouverture. Une réponse arrivée après fermeture ou nouvelle recherche est ignorée.
- Case cochée par défaut si la valeur est non vide et différente. `⇄` inverse « Nom, Prénom ». Ici les auteurs se séparent par `;` **uniquement**.
- Vignettes distantes : les télécharger avec `ureq` en arrière-plan et les passer en `Arc<Image>`. GPUI n'a pas de client HTTP configuré par défaut.
- L'utilisateur choisit toujours : rien n'est appliqué automatiquement.

## Tests

Porter `metadata_test.go` avec un serveur `tiny_http` local. Aucun test n'appelle Internet.

## Checklist

- [ ] Livre français avec et sans ISBN ; livre introuvable ; réseau coupé.
- [ ] Appliquer change seulement les champs cochés.
