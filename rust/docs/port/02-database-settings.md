# 02 — Base, migrations, réglages

Taille M · Dépend de 01 · Go : `internal/core/{db,migrate,config}.go`, `internal/settings/settings.go` et leurs tests

## Objectif

`reliure-core` ouvre la base et les réglages existants, dans le format exact du Go.

## Base

```rust
pub struct Db { pub path: PathBuf, conn: Mutex<Connection> }
impl Db {
    pub fn open(path: &Path) -> Result<Db>;
    pub fn open_in_memory() -> Result<Db>;
    pub fn read<T>(&self, job: impl FnOnce(&Connection) -> Result<T>) -> Result<T>;
    /// Runs `job` in one transaction, rolled back on error.
    pub fn write<T>(&self, job: impl FnOnce(&Transaction) -> Result<T>) -> Result<T>;
}
```

- PRAGMA, comme en Go : `foreign_keys=1`, `busy_timeout=5000`, `journal_mode=WAL`.
- Migrations : copier les huit fichiers SQL **sans les modifier** dans `crates/core/migrations/`, puis une liste `const MIGRATIONS: &[(i64, &str, &str)]` avec `include_str!`. Pas de lecture de dossier.
- `schema_version` : **une ligne par version appliquée**, version courante = `MAX(version)`. Une transaction par migration, `execute_batch`, puis l'insertion de la version.
- Base plus récente que l'app : refuser avec un message clair (le Go continue en silence).
- `prepare_cached` pour les requêtes répétées.

## Dossiers (`paths.rs`)

`config_dir()` : `RELIURE_CONFIG_DIR` si défini, sinon `dirs::config_dir()/reliure`, créé au besoin. Vérifier que cela tombe bien sur les dossiers du Go (00-architecture §4). Fonctions `db_path`, `covers_dir`, `devices_dir`, `settings_path`, `reading_stats_path`.

## Réglages

`Settings` avec `#[serde(rename_all = "camelCase", default)]`. Le port porte `Default` et `normalize()` du Go.

| Clé | Défaut | Règle |
|---|---|---|
| `importMode` | `copy` | `copy` ou `reference`, sinon `copy` |
| `libraryDir` | `<config>/Library` | vide → défaut |
| `remotePathTemplate` | `{authors}/{series}/{series_index} {title}` | vide → défaut |
| `opdsEnabled`, `opdsPort` | `false`, 8088 | |
| `calibreEnabled`, `lastDeviceName` | `false`, vide | |
| `writeMetadataToFile` | `false` | |
| `theme` | `system` | `system`, `light`, `dark` |
| `language` | `fr` | `fr en de es it` |
| `koreaderSyncDir` | vide | |
| `featureDiscover`, `featureSmartShelves` | **`true` si la clé est absente** | |
| `watchFolderEnabled`, `watchFolderDir`, `watchFolderDelaySeconds`, `watchFolderDeleteSource` | `false`, vide, 10, `false` | délai ≤ 0 → 10 |
| `contentSearchEnabled`, `contentSearchContext` | `false`, `minimal` | `minimal`, `phrase`, `paragraph`, sinon `minimal` |
| `readingStatsEnabled` | `false` | |

- Le nom JSON exact et le défaut se lisent dans `settings.go` : c'est lui qui fait foi. Aucun champ n'a `omitempty` : toutes les clés sont toujours écrites.
- `load(path)` : fichier absent → défauts écrits sur disque ; JSON corrompu → **erreur**, jamais d'écrasement.
- `save` atomique : fichier temporaire dans le même dossier, puis renommage.
- Conserver les clés inconnues (`#[serde(flatten)] extra: serde_json::Map<…>`), pour ne rien perdre en alternant les deux versions.

## Dans l'app

Au démarrage : réglages, base, puis `AppData` minimal (`db`, `settings`). En cas d'échec, une fenêtre d'erreur avec le chemin et le message (modèle : `startup_error.rs` de Paraige). Langue et thème viennent des réglages ; `update_settings(cx, |s| …)` modifie, enregistre et prévient.

## Tests

Porter `settings_test.go`, plus `TestMigrateIdempotent`, `TestOpenFileBackedPersists`, `TestDefaultDBPath` de `core_test.go`. Ajouter : base trop récente refusée ; clé inconnue conservée ; base arrêtée à la version 5 correctement mise à jour.

## Checklist

- [ ] Avec une copie de la bibliothèque : l'app s'ouvre dans la bonne langue et le bon thème.
- [ ] `sqlite3 …/library.db "select max(version) from schema_version"` renvoie toujours 8.
- [ ] `settings.json` corrompu : fenêtre d'erreur, fichier intact.
- [ ] La version Go rouvre ce dossier sans plainte (à faire par l'utilisateur).
