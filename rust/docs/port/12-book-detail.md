# 12 — Fiche du livre

Taille L · Dépend de 06, 11 · Svelte : `lib/BookDetail.svelte` (le `<style>` donne toutes les mesures) · capture `currently_reading_koreader_details.png`

## Objectif

Le panneau de droite (420 px), en lecture et en édition.

```
                      [Modifier] [✕]
            couverture 190 px, 2:3
        [ Métadonnées en ligne ]            → fiche 22
Titre
Auteurs · Série #2 · tags
Description
Langue · Publié · ISBN · Ajouté · Modifié
TRI        titre de tri, nom de tri par auteur   (enregistré à la sortie du champ ou à Entrée ; × efface)
LECTURE    [Non lu][En cours][Terminé][Abandonné]   ★★★★☆ ×
           ▓▓▓▓░░ 62 %   [62] % ou page [120] / [340]
           dernière lecture · annotations           → fiche 20
KOREADER   chemin distant calculé
FICHIERS   EPUB  chemin  1,2 Mo  date  sha256 (12 caractères)
[ Retirer de la bibliothèque ]  → confirmation en deux temps
```

## Règles

- `window.open_sheet` avec une entité `BookDetailPage`. Elle relit le livre dans la `Library` à chaque version ; si le livre a disparu, elle se ferme.
- **Édition** : un `InputState` par champ, créés en entrant en édition. Une nouvelle version de la `Library` ne doit **pas** effacer une saisie en cours.
- Auteurs et tags dans un seul champ : séparés par des virgules. Attention, un nom « Nom, Prénom » serait coupé en deux : garder ce comportement.
- Description : `TextareaState`, affichée en texte simple.
- Étoiles : `Rating` ; recliquer la note courante l'efface.
- Cliquer un statut ou une étoile enregistre tout de suite, sans mode édition.
- Chemin KOReader : case « personnaliser » et champ ; sinon chemin calculé par `render_remote_path`.
- Le texte de suppression distingue fichiers gérés (corbeille) et externes (conservés).
- Fermer pendant une édition modifiée : demander confirmation (petit plus sur le Svelte).
- Clic droit ou bouton sur un fichier : « Afficher dans le Finder » (`cx.reveal_path`) est une piste, pas une obligation.

## Checklist

- [ ] Modifier chaque champ, rouvrir : la valeur est là ; le fichier géré a été déplacé.
- [ ] Erreur de validation : message clair, saisie conservée.
- [ ] Tab passe d'un champ à l'autre dans l'ordre visuel ; Échap ferme.
- [ ] Statut et note : grille et barre latérale à jour aussitôt.
- [ ] Livre sans série, sans couverture, avec 12 auteurs, avec une description de 5 000 caractères.
- [ ] Suppression : fichier dans la corbeille, couverture disparue.
