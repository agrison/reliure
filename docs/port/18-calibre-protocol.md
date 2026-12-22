# 18 — Protocole Calibre sans fil

Taille L · Dépend de 02 · Go : `internal/calibre/*` et ses tests

## Objectif

Le serveur auquel KOReader se connecte (« Calibre → Connect »), sans UI. Protocole non documenté : **traduire le Go ligne à ligne**, ne rien réinventer.

## Déroulement

```
KOReader ── UDP « hello » ──▶ ports 54982 48123 39001 44044 59678
         ◀── "calibre wireless device client (on <hôte>);,<port TCP>"
KOReader ── connexion TCP (9090, sinon port libre)
Reliure  ── GET_INITIALIZATION_INFO ─▶ ◀─ OK { … }
Reliure  ── GET_DEVICE_INFORMATION  ─▶ ◀─ OK { nom… }
Reliure  ── SET_CALIBRE_DEVICE_INFO ─▶ ◀─ OK
         … NOOP toutes les 10 s, SEND_BOOK, GET_BOOK_FILE_SEGMENT …
```

**C'est Reliure, côté serveur, qui pose les questions.**

## `protocol.rs`

- Trame : longueur en ASCII, puis `[opcode, {…}]`. La longueur compte des **octets**. Codes : `protocol.go`.
- `read_message` garde les octets déjà lus dans le tampon pour la prochaine trame ou le contenu brut. Rust limite le préfixe à huit chiffres et la trame JSON à 16 Mio.
- `serde_json::Value` pour les données : KOReader envoie des champs variables.
- `serde_json` écrit l'UTF-8 tel quel, Go échappe `<`, `>` et `&` en `\u003c`… : les deux sont du JSON valide.

## `session.rs`

La session tient un verrou pendant **un échange complet**, de la première trame au dernier octet. La capacité d'acquitter un envoi est fixée à la négociation.

- `send_file(path, lpath, metadata, this_book, total) -> Result<String>` : si `can_send_ok`, attendre l'accord, qui peut **changer le chemin** ; puis les octets bruts, exactement `length`, par blocs de 64 Kio. Renvoie le chemin réel.
- Si le fichier change de taille pendant l'envoi, le flux est désynchronisé : fermer la session.
- `get_file(lpath) -> Result<Option<Vec<u8>>>` lit un chemin relatif dans la boîte de réception Calibre. `OK { fileLength }` précède les octets bruts, `NOOP` indique l'absence. Une réponse au-delà de 16 Mio est écartée. Si elle dépasse 64 Mio ou si la vidange ne se termine pas dans le délai d'E/S, la session est fermée.
- `close()` envoie un NOOP `{ ejecting: true }` à une liseuse inactive. Quand un échange est déjà en cours, il ferme la connexion pour l'interrompre sans y insérer de trame.
- Métadonnées envoyées : `metadata.go`. UUID : ISBN, sinon `reliure-<id>`.

## `server.rs`

- Un thread par socket UDP, un pour `accept` et un pour la négociation et les NOOP. Une seconde connexion est fermée dès la négociation de la première.
- Un port UDP déjà pris n'empêche pas les autres.
- **Arrêt** : `accept` et `recv_from` bloquent. Drapeau `AtomicBool`, `set_read_timeout(500 ms)` sur l'UDP, `set_nonblocking` avec courte pause pour `accept`. Puis `join`.
- **Délais, absents du Go** : 30 s en lecture et en écriture. Expiration = déconnexion propre, sauf pendant l'attente du NOOP où le verrou est libre. À confirmer avec une vraie liseuse : KOReader peut être lent à répondre après un gros fichier.
- Évènements `Connected(nom)` / `Disconnected` par une fermeture `Fn(DeviceEvent) + Send + Sync`.

## Tests

Porter `protocol_test.go`, `session_test.go`, `server_test.go` : fausse liseuse avec `TcpListener` et un thread. Ajouter : titre accentué (longueur en octets) ; déconnexion au milieu d'un envoi ; liseuse muette → délai dépassé (délai réduit dans le test) ; NOOP concurrent d'un envoi ; démarrer et arrêter dix fois.

## Checklist

- [x] Tramage, découverte, négociation, transfert, coupure et redémarrage vérifiés sur TCP et UDP locaux.
- [ ] Découverte et transfert sur une vraie liseuse KOReader, après le raccordement de la fiche 19.

## Pièges

- macOS peut demander l'autorisation d'accéder au réseau local, et le pare-feu celle d'accepter des connexions.
- Tester avec la version Go fermée : mêmes ports.
