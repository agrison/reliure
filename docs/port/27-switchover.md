# 27 — Bascule : `rust/` à la racine, fin du Go

Taille M · Dépend de 26 · **Accord explicite de l'utilisateur requis avant toute suppression.**

## Avant

1. `git status` : la copie de travail contient depuis longtemps des fichiers personnels non suivis (PDF, `out.md`, `rewrite*.py`, `test.py`, `app`…). **Les laisser en place** ; demander pour chacun avant d'y toucher.
2. Les modifications Go non commitées doivent être commitées par l'utilisateur, sinon elles seraient perdues avec la suppression.
3. Proposer une étiquette `go-final` sur le dernier commit Go, et une branche dédiée pour la bascule.

## Déplacer

`git mv` du contenu de `rust/` vers la racine : `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `crates/`, `docs/`, `tools/`, `packaging/`, `vendor/`, `build.sh`… Fusionner `.gitignore`. Conflits à prévoir : `build/` et `bin/` existent déjà à la racine.

## Supprimer (liste à faire valider)

`cmd/`, `internal/`, `frontend/`, `go.mod`, `go.sum`, `Taskfile.yml`, `build-all.sh`, `build/`, `bin/` (binaires suivis par git), workflow Wails, `tools/port-i18n.py`, `docs/port/snippets/`.

Avant de supprimer `frontend/` et `build/`, vérifier que logo, icônes et `Info.plist` ont été repris. Garder `screenshots/`, à refaire avec la nouvelle version.

## Documents

- `ARCH.md` : réécrit à partir de 00-architecture et de ce qui a vraiment été fait.
- `DB.md` : chemins de fichiers à jour ; le schéma n'a pas changé.
- `README.md` : installation, compilation, captures.
- `AGENTS.md` : remplacer le plan Wails par les conventions Rust ; garder les règles de qualité, les sessions 10 et 11 si elles restent voulues, et les idées hors port.
- `RUST.md` et `docs/port/` : les liens `rust/…` changent. Les archiver dans `docs/port/` avec leur journal.
- Commentaires du code citant un fichier Go : les retirer.

## Vérifier

- [ ] Clone neuf dans un dossier temporaire : `cargo test --workspace`, `./build.sh`.
- [ ] `grep -rniE "wails|svelte|npm|\.go\b" --include='*.md' --include='*.rs' --include='*.toml' .` : seulement de l'historique.
- [ ] L'app installée ouvre la vraie bibliothèque.

## Ensuite

Les idées hors port (RUST.md §4) et les migrations de schéma redeviennent possibles.
