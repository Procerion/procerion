---
title: Modèles
category: studio
keys:
---
Un modèle est un point de départ sur la page d’accueil : un projet complet à reprendre, ou un démarrage guidé qui ajoute l’automate, Main et des blocs. Les modèles sont des fichiers et ne font pas partie de Studio : vous pouvez créer les vôtres, les envoyer à d’autres et installer les leurs.

## Partir d’un modèle

- Sur la page d’accueil, choisissez un modèle puis Créer le projet. Un projet complet (par exemple la brasserie domestique) s’ouvre comme un nouveau projet non enregistré : Enregistrer sous lui donne un nom et un emplacement.
- La fenêtre de démarrage montre tous les modèles à la fois. En haut, les modèles à la une défilent d’eux-mêmes (les flèches permettent de les parcourir) ; la liste de gauche montre les favoris, vos propres modèles ou une catégorie, et la recherche trouve un modèle par son nom, sa description ou son contenu. L’étoile d’une carte en fait un favori. Fermer la fenêtre sans projet donne un projet vide.

## Faire un modèle de votre projet

- Fichier → Enregistrer comme modèle … demande un nom, une description, une catégorie, des points forts (une ligne chacun) et une image PNG pour la carte.
- Le modèle est enregistré dans votre dossier de modèles (Documents/Procerion/Templates, ou le dossier de `PROCERION_TEMPLATES`). Mon dossier de modèles sur la page d’accueil l’ouvre.
- Les connexions (adresse, utilisateur et certificat) ne sont jamais incluses, et les mots de passe ne sont jamais dans un projet. Les informations sur le client et l’installation (client, site, contact, notes, documents) ne sont incluses que si vous cochez la case.

## Envoyer un modèle

- Choisissez le modèle sur la page d’accueil puis Exporter le modèle … : il devient un seul fichier, `Nom.procerion-template`.
- Le destinataire choisit Installer un modèle … sur la page d’accueil. Studio montre le contenu du fichier avant de l’installer ; rien n’y est exécuté. Un modèle déjà présent n’est remplacé qu’après confirmation.
- Chaque fichier du paquet est vérifié avec son SHA-256, et les fichiers hors du dossier du modèle sont refusés.
- Les programmes d’un modèle ne tournent sur l’automate que lorsque vous les compilez et les chargez : vérifiez un modèle reçu avant de l’utiliser sur une installation réelle.

## Remarques

- Un modèle peut fournir ses textes en plusieurs langues ; la fenêtre de démarrage les affiche dans la langue de Studio, et en anglais lorsqu’un texte manque.
- Afficher dans le dossier et Supprimer le modèle … concernent vos propres modèles. Les projets créés à partir d’un modèle ne changent pas quand le modèle est supprimé.
- Le format est décrit dans `templates/README.md` du dépôt Procerion.
