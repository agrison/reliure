# Reliure

Bibliothèque EPUB/PDF de bureau avec envoi vers KOReader. Application **Rust + GPUI** (gpui-kit), à la racine de ce dépôt.

- Avant toute tâche : lire [RUST.md](RUST.md) (protocole de session, statut, journal), puis [docs/port/00-architecture.md](docs/port/00-architecture.md).
- `go_old/` : l'ancienne version Go + Wails + Svelte, gardée comme référence uniquement. Ne pas la modifier. Son plan de sessions est dans `go_old/AGENTS.md`.
- Qualité : code Rust lisible « à la Go » (pas de traits ni d'abstractions inutiles), DRY, commentaires en anglais, textes d'interface dans `crates/app/locales/app.yml` (5 langues), schéma de base dans [DB.md](DB.md), rapide avant tout.
- Vérifications avant de dire « terminé » : `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- Ne jamais toucher à la vraie bibliothèque de l'utilisateur : utiliser `RELIURE_CONFIG_DIR` vers un dossier jetable.
