# 24 — Dossier surveillé

Taille S · Dépend de 10, 14 · Go : `cmd/app/watch_folder_service.go`

## `watch_folder.rs`

Un thread qui passe toutes les 2 s. Pas de crate de notification de fichiers : le passage régulier fonctionne aussi sur les disques réseau.

```rust
/// Decides which files are ready, without touching the disk.
pub fn ready(seen: &mut HashMap<PathBuf, Seen>, files: &[FileInfo], delay: Duration, now: Instant) -> Vec<PathBuf>;
```

- Prêt = même taille et même date depuis `delay` secondes. Ensuite marqué comme traité ; retraité s'il change.
- Relire les réglages **à chaque passage** (corrige le bug du Go).
- Mode copie : ignorer ce qui est sous `library_dir`, sinon l'app s'importe elle-même.
- Suppression de la source : seulement en mode copie, option active, et import de ce fichier **réussi**. Avant de supprimer, vérifier que la copie existe et a la bonne taille. Un doublon compte comme réussi : sa source est supprimée aussi, puisque le même contenu est déjà dans la bibliothèque.
- Dossier absent ou débranché : état d'erreur, nouvelle tentative au passage suivant.
- Passer par la même file que l'import manuel (fiche 10).

## UI

Section des réglages : activer, dossier, effacer, délai, supprimer la source (désactivé en mode référence, avec explication), état et dernière erreur.

## Tests

`ready` : fichier stable, qui grossit, déjà traité, modifié ensuite. Avec un dossier temporaire : la source reste si l'import échoue ; un fichier sous `library_dir` est ignoré.

## Checklist

- [ ] Copier lentement un gros fichier : importé une seule fois, complet.
- [ ] Changer d'option pendant que la surveillance tourne.
