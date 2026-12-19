---
title: Premiers pas
category: studio
keys:
---
D’un projet vide à un programme qui tourne sur l’automate : écrire le programme, le vérifier, le compiler, le transférer et suivre les valeurs.

## Étapes

- Créez un projet à partir d’un modèle sur la page d’accueil, par exemple Procerion Runtime. Le modèle ajoute l’automate et le programme `Main`.
- Ouvrez `Main (PRG)` dans l’arborescence du projet et écrivez le programme en texte structuré. D’autres programmes, blocs fonctionnels, FBD et Ladder s’ajoutent avec Ajouter un objet.
- Vérifier ST contrôle la syntaxe et les types sans compiler. Les erreurs et avertissements s’affichent sous Messages et sont marqués dans l’éditeur.
- Connectez-vous à l’automate sur la page runtime de l’appareil (adresse, utilisateur et mot de passe). Le mot de passe n’est pas enregistré dans le fichier du projet.
- Compiler traduit le programme pour l’automate. Transférer et démarrer l’envoie et le démarre. La petite flèche à côté de Compiler propose Compiler et charger dans l’automate (Ctrl+F7), qui fait les deux d’un coup quand un automate est connecté.
- Ouvrez Watch pour voir les valeurs : Lire les valeurs en continu (lecture seule) ou Lire une fois.

## Remarques

- Appuyez sur F1 dans l’éditeur ST sur un mot-clé ou un bloc standard pour ouvrir sa page d’aide, voir [[PROGRAM]] et [[FUNCTION_BLOCK]].
- Les valeurs peuvent être forcées pour les essais, voir [[WATCH]].
- Courbes de chaque cycle, traces et boîte noire sur l’automate : [[SCOPE]].
- Un nouvel appareil (automate ou coupleur d’E/S) s’ajoute avec Ajouter un appareil …
- Les E/S s’affectent dans la vue des appareils, voir [[DEVICE_VIEW]] ; KNX dans [[KNX_SETUP]].
- Panneaux opérateur : [[HMI]]. Versions et partage avec Git : [[PROJECT_GIT]].
- Bloqué ? Demandez à l’assistant : [[ASSISTANT]].
- Disposer les panneaux et revenir à la disposition par défaut : [[LAYOUT]].
- Créer vos propres modèles et les partager : [[TEMPLATES]].
- Rapports sur le projet, ses adresses E/S et la configuration sur l’automate : [[REPORTS]].
- Valeurs que l’automate récupère de services web (prix, météo) : [[DATA_SOURCES]].
