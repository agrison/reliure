# 08 — PDF et vignettes

Taille M · Dépend de 07 · Go : `internal/formats/pdf/*`, `internal/formats/thumbnail.go` et leurs tests

## PDF

Pas de vrai lecteur PDF : on balaie les octets, comme en Go. **Ne pas ajouter de crate PDF** pendant le port.

- Métadonnées : 4 premiers et 4 derniers Mio, dictionnaire `Info`. Title, Author, Subject → description, Keywords → tags, CreationDate → date. Chaînes `(…)` avec échappements, `<hex>`, UTF-16 avec BOM. Repli : nom du fichier.
- Couverture : premier flux `DCTDecode` d'au moins 200×200 (ou 20 Kio si les dimensions sont inconnues) dans les 48 premiers Mio.
- Écriture : non gérée, renvoie `false`.

Travailler sur `&[u8]`, jamais sur un `String` : un PDF n'est pas de l'UTF-8. Recherche de motif : `windows(n).position(…)` convient, ou `memchr::memmem` (déjà dans l'arbre des dépendances) si c'est lent.

## Vignettes

`thumbnail(bytes, max) -> Result<Vec<u8>>` : décoder JPEG, PNG, GIF, WebP ; réduire sans jamais agrandir ; `CatmullRom` ; JPEG qualité 82. 1200×1800 → 267×400 dans le prototype.

- Transparence : le Go ne la traite pas. Poser l'image sur un fond blanc avant le JPEG, sinon les zones transparentes virent au noir.
- Borner les dimensions avec `image::Limits`, contre une image piégée.

## Tests

Porter `pdf_test.go`, `cover_test.go`, `thumbnail_test.go`. Ajouter : PDF vide, tronqué, ou dont une chaîne ne se ferme jamais.
