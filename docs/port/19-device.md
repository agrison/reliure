# 19 — Liseuse : inventaire et envoi

Taille L · Dépend de 06, 14, 18 · Go : `internal/device/inventory.go`, `cmd/app/calibre_service.go`, `inventory_test.go`, `calibre_cache_test.go`

## `device.rs`

Inventaire JSON, schéma v1 inchangé : `schema_version`, `generated_at`, `device_name`, `entries[]` (`book_id file_id remote_path format size sha256 sent_at title authors`). Un fichier par liseuse, nom nettoyé comme en Go.

- `upsert` : par `file_id`, sinon par chemin en minuscules.
- Fichier absent → inventaire vide ; JSON corrompu → erreur, sans l'écraser.
- **Aucun chemin local** dans ce fichier : il part sur la liseuse.

## `device_sync.rs`

`send_books(ctx, session, ids, on_progress) -> SendResult` :

1. fichier à envoyer : EPUB d'abord (`sendableFile`) ;
2. chemin distant : celui du livre s'il est personnalisé, sinon le modèle ; extension ajoutée ;
3. envoi ; garder le chemin **renvoyé** par la liseuse ;
4. une erreur sur un livre n'arrête pas les suivants, sauf si la connexion est perdue ;
5. à la fin : inventaire local, puis fichier `.reliure` envoyé à la liseuse. Écrire aussi l'inventaire si l'envoi s'arrête au milieu.

Un seul travail de liseuse à la fois (envoi, synchronisation, statistiques).

`book_states(library, inventory)` : `present`, `absent`, `unknown`. **Hors connexion, utiliser l'inventaire de `lastDeviceName`** : c'est une demande de l'utilisateur, la présence reste visible liseuse éteinte.

## UI

- Barre latérale : « connectée » avec le nom, ou « en attente » avec l'adresse.
- Réglages : activer, adresse `ip:port`, dernière liseuse.
- Grille et liste : badge de présence.
- Filtre tous / sur la liseuse / absents : visible si une liseuse est connectée ou déjà connue. Remis à « tous » au changement de vue.
- Bandeau : « Envoyer vers {liseuse} » si connectée ; progression « 3/12 · Titre » ; bilan final.
- Livres déjà présents dans la sélection : même comportement que le Go.

## Tests

Porter `inventory_test.go`, `calibre_cache_test.go`. Ajouter : envoi de trois livres dont un échoue ; chemin réécrit par la liseuse ; coupure au deuxième livre → le premier est dans l'inventaire.

## Checklist *(liseuse réelle, avec l'utilisateur)*

- [ ] Connexion, nom affiché, déconnexion depuis KOReader puis en coupant le WiFi.
- [ ] Envoi de 1 puis 20 livres, au bon endroit, avec sous-dossiers et accents.
- [ ] Relancer l'app sans liseuse : les badges sont là.
