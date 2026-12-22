# 26 — Paquets macOS, Windows, Linux

Taille M · Dépend de 25 · Modèle : `paraige-rs/{build.sh,release.sh,about.toml}`, `paraige-rs/packaging/`, `crates/app/build.rs`

## À faire

- **Icônes** : reprendre `build/appicon.png`, `build/darwin/icons.icns`, `build/windows/icon.ico`.
- **Identité** : garder l'identifiant de `build/darwin/Info.plist`. Déclarer la description d'usage du réseau local (`NSLocalNetworkUsageDescription`) pour la liseuse.
- **macOS** : `cargo-packager`, `.app` et `.dmg`. Signature ad hoc comme aujourd'hui, sauf certificat fourni par l'utilisateur.
- **Linux** : `cargo zigbuild` pour glibc 2.31, bibliothèques X11 d'Ubuntu 20.04, `RUST_FONTCONFIG_DLOPEN=1`, fichier `.desktop`.
- **Windows** : `x86_64-pc-windows-gnu`. Reprendre `vendor/gpui_renderer_d3d11` et son `[patch.crates-io]` ; lire `PARAIGE_PATCH.md` et vérifier que la version correspond au `Cargo.lock`. Icône et manifeste par `embed-resource`. Pas de console en release (`windows_subsystem = "windows"`).
- **Licences** tierces : `cargo about`, comme Paraige.
- `SHA256SUMS` à côté des paquets, dans `dist/` (ignoré par git).
- **Pas de CI GitHub** (décision de l'utilisateur, 2026-12-22) : comme Paraige, `./build.sh` en local, puis `./release.sh` pour pousser la release. Le workflow Wails éventuel disparaît à la bascule (fiche 27).

`libsqlite3-sys` et `mlua` (Luau, C++) compilent du code natif : c'est le premier point à vérifier en compilation croisée.

## Checklist

- [ ] macOS : le `.app` s'ouvre par double-clic depuis Applications, logs dans le dossier de configuration.
- [ ] Windows et Linux : lancer, importer, OPDS, corbeille. **Sans machine disponible, écrire « non vérifié » au journal.**
- [ ] Taille des binaires notée ici, à comparer aux versions Go.

Ne rien publier sans demande de l'utilisateur.

## État (2026-12-22)

Scripts écrits et essayés : voir le journal de `RUST.md`. `cd rust && ./build.sh` fait tout (`./build.sh linux windows`, `--skip-checks` possibles) ; prérequis : `brew install rustup zig mingw-w64`, `cargo install cargo-zigbuild cargo-packager cargo-about --locked`. `./release.sh --dry-run` montre ce qui serait publié.
