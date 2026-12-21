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
- `read_message(&mut BufReader<TcpStream>)` : longueur bornée comme en Go.
- `serde_json::Value` pour les données : KOReader envoie des champs variables.
- `serde_json` écrit l'UTF-8 tel quel, Go échappe `<`, `>` et `&` en `\u003c`… : les deux sont du JSON valide.

## `session.rs`

`Session { inner: Mutex<Inner> }`, `Inner { writer: TcpStream, reader: BufReader<TcpStream>, can_send_ok: bool }`. Le verrou couvre **un échange complet** : jamais un NOOP au milieu d'un envoi de livre.

- `send_file(path, lpath, metadata, this_book, total) -> Result<String>` : si `can_send_ok`, attendre l'accord, qui peut **changer le chemin** ; puis les octets bruts, exactement `length`, par blocs de 64 Kio. Renvoie le chemin réel.
- Si le fichier change de taille pendant l'envoi, le flux est désynchronisé : fermer la session.
- `get_file(lpath) -> Result<Option<Vec<u8>>>` : `OK { fileLength }` puis octets bruts ; `NOOP` = absent ; au-delà de 16 Mio, vider le flux et renvoyer une erreur.
- `close()` : NOOP `{ ejecting: true }`, puis fermeture.
- Métadonnées envoyées : `metadata.go`. UUID : ISBN, sinon `reliure-<id>`.

## `server.rs`

- Un thread par socket UDP, un pour `accept`, un pour le NOOP. Une seule liseuse à la fois : une seconde connexion est fermée aussitôt, la première reste.
- Un port UDP déjà pris n'empêche pas les autres.
- **Arrêt** : `accept` et `recv_from` bloquent. Drapeau `AtomicBool`, `set_read_timeout(500 ms)` sur l'UDP, `set_nonblocking` avec courte pause pour `accept`. Puis `join`.
- **Délais, absents du Go** : 30 s en lecture et en écriture. Expiration = déconnexion propre, sauf pendant l'attente du NOOP où le verrou est libre. À confirmer avec une vraie liseuse : KOReader peut être lent à répondre après un gros fichier.
- Évènements `Connected(nom)` / `Disconnected` par une fermeture `Fn(DeviceEvent) + Send + Sync`.

## Tests

Porter `protocol_test.go`, `session_test.go`, `server_test.go` : fausse liseuse avec `TcpListener` et un thread. Ajouter : titre accentué (longueur en octets) ; déconnexion au milieu d'un envoi ; liseuse muette → délai dépassé (délai réduit dans le test) ; NOOP concurrent d'un envoi ; démarrer et arrêter dix fois.

## Pièges

- macOS peut demander l'autorisation d'accéder au réseau local, et le pare-feu celle d'accepter des connexions.
- Tester avec la version Go fermée : mêmes ports.
