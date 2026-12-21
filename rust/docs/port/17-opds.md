# 17 — Serveur OPDS

Taille M · Dépend de 04, 14 · Go : `internal/opds/*`, `cmd/app/opds_service.go`, `handler_test.go`

## Organisation

```rust
// opds/feed.rs : pur, testé sans réseau
pub enum Reply { Xml { content_type: &'static str, body: String }, File { path: PathBuf, content_type: &'static str, name: Option<String> }, NotFound }
pub fn handle(library: &Library, search: impl Fn(&str) -> Vec<i64>, base_url: &str, url: &str, covers: &Path) -> Reply;
// opds/server.rs : tiny_http
pub struct OpdsServer { … }
impl OpdsServer { pub fn start(db: Arc<Db>, covers: PathBuf, port: u16) -> Result<OpdsServer>; pub fn stop(self); }
```

La `Library` est relue par requête de flux (quelques ms) : toujours à jour, aucun partage avec l'UI. Pas de relecture complète pour servir un fichier ou une couverture.

## Routes et contenu

`/`, `/recent` (100), `/authors`, `/authors/{id}`, `/series`, `/series/{id}`, `/search?q=` (100), `/opensearch.xml`, `/books/{id}/files/{fileId}`, `/covers/{nom}`.

- Types MIME, relations, `id`, titres et liens : **identiques** à `handler.go` et `xml.go`. KOReader est difficile, ne rien « améliorer ».
- Seuls les livres ayant un EPUB apparaissent. `Content-Disposition` avec le titre : échapper guillemets et sauts de ligne, ajouter `filename*` pour les accents.
- XML écrit avec `quick_xml::Writer`, qui échappe. `q` encodé dans le lien `self`.
- `/covers/{nom}` : refuser `/`, `\` et `..`.
- `base_url` : en-tête `Host`, `X-Forwarded-Proto` s'il existe.

## `tiny_http`

- `Server::http(("0.0.0.0", port))`, 4 threads qui appellent `recv()` sur un `Arc<Server>`. Arrêt : `unblock()` une fois par thread, puis `join`.
- **Le port n'est pas libre aussitôt après l'arrêt** (25 ms mesurés). Au redémarrage, réessayer l'ouverture pendant 2 s avant d'annoncer une erreur.
- `Range` est à écrire : `bytes=a-b`, `a-`, `-n` → 206 avec `Content-Range` ; plage impossible → 416. Répondre à `HEAD`.
- Pas de délai de lecture d'en-tête réglable, contrairement au Go : à noter, acceptable sur un réseau local.
- Une requête en erreur ne doit pas tuer son thread.

## UI

Section OPDS des réglages et ligne de la barre latérale. Adresse avec la première IPv4 locale (`if-addrs`, hors boucle locale), copiable. Port occupé : erreur visible, interrupteur remis à « non ». Démarrage automatique si le réglage est actif.

## Tests

Porter `handler_test.go`. Ajouter : titre contenant `&`, `<`, `"` et accents ; plages ; arrêt puis redémarrage sur le même port ; tentative de sortie de dossier.

## Checklist

- [ ] `curl -i http://localhost:8088/` et `curl -r 0-99 …`.
- [ ] KOReader : ajouter le catalogue, parcourir, chercher, télécharger. *(par l'utilisateur)*
- [ ] Comparer avec le Go : mêmes flux, aux dates près.
