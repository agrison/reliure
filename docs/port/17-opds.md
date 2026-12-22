# 17 — Serveur OPDS

Taille M · Dépend de 04, 14 · Go : `internal/opds/*`, `cmd/app/opds_service.go`, `handler_test.go`

## Organisation

```rust
// opds/feed.rs : fabrique le document Atom ou OpenSearch sans dépendre de HTTP.
pub struct Document { pub content_type: &'static str, pub body: Vec<u8> }
// opds/server.rs : tiny_http
pub struct OpdsServer { … }
impl OpdsServer { pub fn start(db: Arc<Db>, covers: PathBuf, port: u16) -> Result<OpdsServer>; pub fn stop(self); }
```

`catalog.rs` relit la `Library` pour chaque flux de livres et libère SQLite avant d'écrire le XML. Les groupes, la racine, la description OpenSearch et les fichiers évitent de charger la bibliothèque entière.

## Routes et contenu

`/`, `/recent` (100), `/authors`, `/authors/{id}`, `/series`, `/series/{id}`, `/search?q=` (100), `/opensearch.xml`, `/books/{id}/files/{fileId}`, `/covers/{nom}`.

- Types MIME, relations, `id`, titres et liens : **identiques** à `handler.go` et `xml.go`. KOReader est difficile, ne rien « améliorer ».
- Seuls les livres ayant un EPUB apparaissent. `Content-Disposition` avec le titre : échapper guillemets et sauts de ligne, ajouter `filename*` pour les accents.
- XML écrit avec `quick_xml::Writer`, qui échappe. `q` encodé dans le lien `self`.
- `/covers/{nom}` : refuser `/`, `\` et `..`.
- `base_url` : en-tête `Host`, `X-Forwarded-Proto` s'il existe.

## `tiny_http`

- Écoute sur `0.0.0.0`, quatre threads qui appellent `recv_timeout()`. Arrêt : signaler les threads, fermer l'écouteur, puis attendre jusqu'à 2 s les requêtes déjà prises en charge. Un client lent peut garder son transfert après ce délai.
- Le port peut rester occupé brièvement après l'arrêt. Au redémarrage, réessayer l'ouverture pendant 2 s avant d'annoncer une erreur.
- `Range` est à écrire : `bytes=a-b`, `a-`, `-n` → 206 avec `Content-Range` ; plage impossible → 416. Répondre à `HEAD`.
- Pas de délai de lecture d'en-tête réglable, contrairement au Go : à noter, acceptable sur un réseau local.
- Une requête en erreur ne doit pas tuer son thread.

## UI

Section OPDS des réglages et ligne de la barre latérale. Adresse avec la première IPv4 locale (`if-addrs`, hors boucle locale), copiable. Port occupé : erreur visible, interrupteur remis à « non ». Démarrage automatique si le réglage est actif.

## Tests

Porter `handler_test.go`. Ajouter : titre contenant `&`, `<`, `"` et accents ; plages ; arrêt puis redémarrage sur le même port ; tentative de sortie de dossier.

## Checklist

- [x] `curl -i http://localhost:8088/` et `curl -r 0-99 …`. Vérification de `HEAD` et du contenu exact des 100 premiers octets.
- [ ] KOReader : ajouter le catalogue, parcourir, chercher, télécharger. *(par l'utilisateur)*
- [x] Comparer avec le Go : huit flux identiques après retrait des dates et normalisation du XML.
