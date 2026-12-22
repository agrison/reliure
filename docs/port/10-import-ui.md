# 10 — Import dans l'UI

Taille S · Dépend de 06, 09 · Go : `cmd/app/library_service.go` · Svelte : `App.svelte` (progression, dépôt)

## Objectif

Importer par le bouton, par Cmd+O ou en déposant des fichiers et des dossiers.

## À faire

- **Bouton** : `prompt_for_paths`. Si `cx.can_select_mixed_files_and_dirs()` (macOS), un seul sélecteur. Sinon un menu « Fichiers… » / « Dossier… » : deux clés à ajouter dans les cinq langues.
- Pas de filtre d'extension possible : développer les dossiers avec `scan`, puis ignorer le reste. Si rien n'est importable, le dire.
- **Dépôt** : `on_drop::<ExternalPaths>` sur la racine du `Shell`, voile « Déposez vos livres » pendant le survol. Le voile doit disparaître quand on quitte la fenêtre sans déposer.
- **Progression** : barre fine sous la barre d'outils, « 12/80 · Titre ». Évènements par `AppEvent::ImportProgress`.
- **Fin** : notification avec les compteurs non nuls (importés, ajoutés à un livre, doublons, échecs). Échecs : le premier message, le détail au journal.
- Un seul import à la fois : un second dépôt pendant un import est mis en file. Le Go n'a pas de garde dans `library_service.go` ; le Svelte désactive seulement le bouton.
- Pendant l'import, recharger la `Library` au plus deux fois par seconde, puis une dernière fois à la fin.
- Quitter pendant un import : lever le drapeau d'annulation et laisser finir le livre en cours.

## Checklist

- [ ] Un fichier, plusieurs, un dossier, un mélange ; un `.txt` est ignoré proprement.
- [ ] 200 livres : l'UI reste fluide et on peut naviguer.
- [ ] Modes copie et référence : les fichiers sont au bon endroit.
- [ ] Réimporter les mêmes fichiers : que des doublons.
