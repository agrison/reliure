# 20 — Progression KOReader et annotations

Taille L · Dépend de 12, 19 · Go : `internal/koreader/koreader.go`, `cmd/app/{koreader_service,calibre_service}.go`, `koreader_test.go`, `koreader_service_test.go` · Svelte : `lib/Annotations.svelte`

**Reliure lit, et n'écrit jamais l'état de lecture dans KOReader.**

## `koreader.rs`

Les fichiers `metadata.<ext>.lua` contiennent `return { … }`. Les évaluer avec Luau, sans bibliothèque et avec un délai de 5 s : [`snippets/sort_key_and_sidecar.rs`](snippets/sort_key_and_sidecar.rs).

- **Une `Table` ne doit pas survivre à sa machine `Lua`** : `mlua` panique. C'est pourquoi `eval_sidecar` prend une fermeture et ne renvoie que des données Rust.
- `ChunkMode::Text` refuse le bytecode. Garder ce mode : le fichier vient d'un appareil externe.
- Textes : lire en `mlua::String` puis `to_string_lossy`. KOReader peut écrire un texte coupé au milieu d'un caractère, et un `String` ferait échouer tout le fichier.
- Champs, statuts et repli `highlight` + `bookmarks` des anciennes versions : voir `koreader.go`. Une annotation illisible est ignorée, pas le fichier.

## `koreader_sync.rs`

**Depuis un dossier** (`sync_folder`) : parcours, puis rapprochement par titre + premier auteur → nom de fichier → titre s'il est unique (minuscules, espaces réduits). Plusieurs sidecars d'un même livre sont regroupés **avant** la fusion : progression et pages maximales, meilleur statut, date la plus récente, dernière note > 0, toutes les annotations.

**Depuis la liseuse** (`sync_device`) : pour chaque entrée de l'inventaire, essayer `stem.sdr/metadata.<fmt>.lua`, puis `fichier.ext.sdr/…`. Absent = « non rapproché », pas une erreur.

Dans les deux cas : `reading::merge` (fiche 04), puis `replace_annotations`. Lire tous les fichiers d'abord, écrire ensuite en une transaction.

Ne remplacer les annotations que si le sidecar a été lu correctement. Un sidecar lu mais sans annotation **efface** celles du livre, comme en Go : elles ont été supprimées sur la liseuse.

## UI

- Réglages : synchroniser depuis la liseuse (si connectée) ou un dossier ; dossier mémorisé ; bilan (lus, rapprochés, mis à jour, annotations).
- Fiche du livre : dernière lecture, annotations (chapitre, passage, ✎ note, date).
- Page **Annotations** : livres triés par titre, couverture, nombre, cartes. Peut être longue : `list()` de GPUI, à hauteurs variables. Textes chargés en arrière-plan, pas dans la `Library`.

## Tests

Porter `koreader_test.go`, `koreader_service_test.go`, dont `TestSidecarLpaths` et `TestSandboxNoOS`. Ajouter : octets non UTF-8 ; boucle infinie arrêtée ; 20 000 annotations (déjà vérifié dans le prototype).

## Checklist

- [ ] Note et statut posés à la main : une synchronisation ne les écrase pas.
- [ ] Synchroniser deux fois : aucun doublon d'annotation.
- [ ] *(liseuse réelle)* progression et surlignages récupérés par WiFi.
