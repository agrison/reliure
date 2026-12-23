# 30 — Livres stockés dans la base

Taille L · Dépend de 09, 11, 29 · Pas d'équivalent Go (ajout, demande de l'utilisateur)

Option : garder le fichier d'un livre **dans** `library.db`, pour une bibliothèque d'un seul fichier, facile à copier ou sauvegarder.

## Stockage

- Octets bruts en `BLOB` (pas de base64 : un tiers plus gros, et du travail pour rien), dans une table à part pour que la lecture de la bibliothèque ne les charge jamais (migration `0013_file_data.sql`) :
  `file_data (file_id INTEGER PRIMARY KEY REFERENCES file(id) ON DELETE CASCADE, data BLOB NOT NULL)`.
- `file.path` d'un fichier stocké : `reliure-db:<id du fichier>/<nom du fichier>`. Reste unique (contrainte `UNIQUE (path)`), garde le nom d'origine (affichage, correspondance avec les fichiers de KOReader) et ne ressemble à aucun chemin du disque. `BookFile::is_embedded()` le reconnaît.
- Lecture et écriture **en flux** (`blob_open` de rusqlite, morceaux de 1 Mo) : jamais tout le livre en mémoire.

## Accès

Tout ce qui lit le fichier d'un livre (liseuse, envoi à KOReader, OPDS, couverture, plein texte, écriture des métadonnées) passe par `embedded::local_path(db, file)` : le chemin lui-même pour un fichier sur disque ; pour un fichier stocké, une copie extraite au besoin dans `<config>/cache/embedded/<id>-<empreinte>.<format>` (réutilisée si sa taille est la bonne ; l'empreinte dans le nom évite de resservir une copie d'anciens octets). Le cache est vidé au démarrage. Écrire les métadonnées dans un fichier stocké : écrire dans la copie, puis la remettre dans la base (`store_back`, empreinte et taille relues).

## Opérations

- `embed(db, file, Some(library_dir))` : copie le fichier dans la base (empreinte relue au passage), puis supprime la copie gérée par Reliure (mode copie) ; un fichier de l'utilisateur (mode référence) n'est jamais supprimé.
- `extract(db, file, book, library_dir)` : remet le fichier sur le disque à la place que lui donnerait le mode copie, retire les octets de la base.
- Mode d'import **« Dans la base »** (troisième mode à côté de copie et référence) : le livre importé est stocké directement.
- Tout stocker / tout remettre sur le disque : depuis les Réglages, en arrière-plan avec progression ; après une remise sur disque, `VACUUM` pour rendre la place.

## UI

- Fiche du livre, carte du fichier : « Stocké dans la base » au lieu du chemin ; boutons « Stocker dans la base » / « Remettre sur le disque ».
- Réglages, onglet Bibliothèque : le troisième mode d'import ; « Tout stocker dans la base » / « Tout remettre sur le disque » ; taille de la base.

## Tests

Aller-retour disque → base → disque à l'identique (empreinte) ; copie gérée supprimée, fichier de l'utilisateur gardé ; `local_path` extrait puis réutilise ; écriture des métadonnées dans un fichier stocké (empreinte mise à jour) ; suppression du livre → octets supprimés (cascade) ; import en mode base ; un livre de plusieurs Mo passe sans être tout en mémoire (taille lue en flux).
