# 14 — Page Réglages

Taille M · Dépend de 05, 11 · Go : `cmd/app/settings_service.go` · Svelte : `lib/SettingsView.svelte`

## Objectif

Quatre onglets. Chaque changement s'enregistre immédiatement, sans bouton « Enregistrer ».

| Onglet | Contenu | Branché en fiche |
|---|---|---|
| Réseau | OPDS : actif, port, adresse, erreur | 17 |
| | Liseuse : active, adresse, nom | 19 |
| Bibliothèque | Mode d'import (copie/référence) et dossier | ici |
| | Dossier surveillé, délai, suppression de la source | 24 |
| | Modèle de chemin distant, avec aperçu en direct | ici |
| | Écrire les métadonnées dans les fichiers | ici |
| | Régénérer les couvertures manquantes | ici |
| | Recherche dans le contenu : active, contexte, réindexer | 15 |
| | Synchronisation KOReader : liseuse ou dossier | 20 |
| | Statistiques de lecture : actives, récupérer | 21 |
| Fonctionnalités | Découvrir, Étagères | ici |
| Apparence | Thème, langue | ici |

- Construire les sections maintenant ; les contrôles d'une fiche future restent **désactivés**, avec un commentaire `// port: fiche NN`. La fiche 25 vérifie qu'il n'en reste aucun.
- Champs texte (modèle, port, délai) : enregistrés à la sortie du champ ou à Entrée. Port invalide : message, ancienne valeur conservée.
- Changer le dossier de bibliothèque ne déplace aucun livre : le texte d'aide actuel l'explique, le garder.
- Écriture des métadonnées en mode référence : garder l'avertissement, on modifie les fichiers de l'utilisateur.
- Langue : toute l'app change sans relancer. Les modèles d'affichage gardés en mémoire dépendent de la langue.
- Modèle : `pages/settings.rs` de Paraige.

## Checklist

- [ ] Chaque réglage survit à un redémarrage et se retrouve dans `settings.json`.
- [ ] Masquer Découvrir ou Étagères les retire de la barre latérale ; si la page était ouverte, retour à « Tous ».
- [ ] L'aperçu du chemin distant suit la frappe.
