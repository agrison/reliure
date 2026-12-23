# 29 — Changer l'emplacement d'un fichier

Taille S · Dépend de 11, 12, 14 · Pas d'équivalent Go (ajout, demande de l'utilisateur)

Un livre en mode « référence » pointe vers le fichier de l'utilisateur. S'il le déplace (autre disque, autre dossier), Reliure garde l'ancien chemin : liseuse, envoi, plein texte et couverture échouent. Cette fiche permet de lui redonner le bon chemin, un fichier à la fois ou tous ceux d'un dossier d'un coup.

## Cœur (`catalog/relocate.rs`)

- `relocate(db, file_id, new_path) -> Result<Relocated>` : le fichier doit exister et avoir le même format ; son SHA-256 et sa taille sont relus ; `file.path`, `size`, `sha256` mis à jour en une écriture. `Relocated::changed` dit si le contenu diffère de celui connu (fichier réécrit par un autre logiciel, ou autre fichier) : accepté, l'UI le signale. Un chemin déjà pris par un autre fichier de la bibliothèque est refusé.
- `missing(files) -> Vec<&BookFile>` : les fichiers sur disque introuvables (les fichiers stockés dans la base, fiche 30, ne le sont jamais).
- `find_moved(db, folder) -> Found` : parcourt `folder` (comme l'import : récursif, dossiers cachés ignorés), et pour chaque fichier introuvable cherche un fichier de **même nom et même taille** ; s'il y en a plusieurs, celui de même SHA-256. Rien n'est écrit : `Found { matches: Vec<(file_id, PathBuf)>, still_missing }`. `apply_moved(db, &matches)` écrit tout en une transaction.

## UI

- Fiche du livre, carte de chaque fichier : « Introuvable » en rouge si le fichier n'existe plus ; bouton « Changer l'emplacement… » (sélecteur de fichier natif). Message après coup ; « le contenu a changé depuis l'import » si c'est le cas.
- Réglages, onglet Bibliothèque : « Retrouver des fichiers déplacés… » → choix d'un dossier → recherche en arrière-plan → « N fichiers retrouvés, M toujours introuvables ».

## Tests

Fichier déplacé puis relocalisé (chemin, taille, empreinte) ; mauvais format refusé ; chemin déjà pris refusé ; `find_moved` : même nom et taille, homonymes départagés par l'empreinte, rien d'écrit avant `apply_moved`.
