---
title: Versions du projet
category: studio
keys:
---
Studio conserve des versions du fichier projet avec Git : une liste des versions enregistrées, une comparaison de ce qui a changé en ST, FBD et Ladder, et la synchronisation avec un serveur. Il n’est pas nécessaire de connaître Git pour le travail quotidien.

## Ouvrir

- Fichier → Versions …, ou Versions … sous Informations du projet.
- La carte en haut indique s’il y a des modifications depuis la dernière version, quelle est la dernière version et si le projet suit un serveur.
- Si le projet n’a pas encore d’historique, Démarrer un historique de versions en crée un dans le dossier du projet sur ce PC. Rien n’est envoyé nulle part.

## Enregistrer une version

- Enregistrer comme version … demande ce qui a changé. Enregistrer la version conserve l’état actuel de tout le projet. Si l’éditeur a des modifications non enregistrées, le projet est d’abord enregistré.
- La première fois, Studio demande le nom et l’e-mail enregistrés avec chaque version.
- Comparer avec la dernière version montre les modifications par source ST, réseau FBD et Ladder et partie de configuration, avant et après.

## La liste des versions

- Maintenant est le projet tel qu’il est ; en dessous se trouvent les versions enregistrées, la plus récente d’abord.
- Pointez une version : Comparer avec maintenant montre ce qui a changé depuis, Ouvrir comme copie ouvre cette version comme un nouveau projet non enregistré. L’historique n’est pas modifié, et le projet ouvert reste tel quel jusqu’à votre choix.

## Synchroniser avec un serveur

- Connecter un serveur … ouvre les réglages du serveur sous Avancé.
- Synchroniser récupère les nouvelles versions du serveur et envoie les vôtres. Si seul le serveur a de nouvelles versions, le projet est mis à jour et rouvert. Enregistrez d’abord vos modifications comme version.
- Si vous et le serveur avez tous deux de nouvelles versions, Studio ne les fusionne pas de lui-même ; Comparer avec le serveur montre la différence.

## Avancé

- Avancé (Git) contient les branches, l’indexation, la connexion au serveur, l’auteur et l’historique complet, avec le vocabulaire de Git.
- Studio ne met à jour qu’en avance rapide (fast-forward) et ne force jamais un push.
- Les paquets de projet (Fichier → Exporter le paquet de projet …) sont une alternative sans Git.
- Voir aussi [[GETTING_STARTED]].
