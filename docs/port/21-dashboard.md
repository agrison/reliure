# 21 — Statistiques et tableau de bord

Taille L · Dépend de 19, 20 · Go : `internal/koreaderstats/*`, `internal/core/stats.go`, `cmd/app/{stats_service,calibre_service}.go` et leurs tests · Svelte : `lib/Dashboard.svelte` · captures `dashboard.png`, `stats.png`

Se découpe bien en deux sessions : **21a** la bibliothèque, **21b** les statistiques de lecture.

## 21a — `dashboard.rs`

`fn dashboard(library: &Library, device: &HashSet<i64>, content: ContentStats, now: Timestamp) -> Dashboard` : pur, sans SQL sauf l'état de l'index.

Compteurs et taille · 8 premiers auteurs, séries, tags (nombre, puis nom) · langues ramenées à 7 + « Autres » · 12 derniers mois d'ajouts, **mois vides compris** · lecture (non lus = livres − suivis) · notes de 5 à 1 avec leurs livres · 8 derniers ajouts.

Rendu :

- tuiles de 150 px au moins, cartes de 300 px au moins, qui passent à la ligne ;
- barre de statuts segmentée, 14 px, légende cliquable vers la vue ;
- barres horizontales de 9 px, une seule teinte : ce sont des `div` ;
- notes en or, lignes dépliables vers les couvertures ;
- colonnes des mois : 120 px de haut.

Couleurs des statuts : terminé `success`, en cours `primary`, abandonné `#C9821F` / `#E0A84A`, non lu gris à 16 %.

## 21b — `koreader_stats.rs`

- **Récupération** : essayer dans l'ordre les sept chemins de `statistics.sqlite3` listés dans `calibre_service.go` ; vérifier l'en-tête `SQLite format 3\0` ; fichier temporaire ; lecture ; `reading_stats.json`. Automatique 2 s après la connexion si le réglage est actif.
- Ouvrir la copie en lecture seule (`OpenFlags::SQLITE_OPEN_READ_ONLY`). Table `book` absente : toléré.
- SQL à recopier tel quel, avec `'unixepoch','localtime'` : le jour dépend du fuseau de l'ordinateur.
- Le JSON garde les noms du Go (`totalSeconds`, `byWeekday` à partir de lundi, `dayBooks`, `monthBooks`…). Un ancien fichier sans un champ récent doit se charger : `#[serde(default)]`.
- `get_file` s'arrête à 16 Mio : une base plus grosse échoue avec un message clair, comme en Go.

Rendu :

| Bloc | Détail |
|---|---|
| Tuiles | temps « 12 h 05 », jours, pages, livres, plus longue journée |
| Calendrier | 26 semaines, lundi en haut, cases de 13 px espacées de 3 px ; 4 niveaux à 25, 50, 75 % du maximum ; noms de mois séparés d'au moins 3 colonnes ; cliquer un jour montre ses livres |
| Par jour de semaine, par heure | heures vides consécutives regroupées |
| Livres les plus lus | 12, avec dernière lecture |
| Par mois | choix de l'année, mois dépliables |

Calendrier : 182 `div` conviennent. Mélanges d'accent : 28, 52, 76, 100 %.

## Tests

Porter `stats_service_test.go`, `koreaderstats_test.go` (fixer `TZ` ou calculer l'attendu avec le fuseau local), `stats_probe_test.go`. Ajouter les fonctions de disposition : `heatmap(days, today)`, `heatmap_level`, `month_labels`, `collapse_hours`.

## Checklist

- [ ] Mêmes chiffres que la version Go sur les mêmes données.
- [ ] Bibliothèque vide, sans statistiques, réglage désactivé.
- [ ] Clair et sombre : les quatre niveaux se distinguent.
