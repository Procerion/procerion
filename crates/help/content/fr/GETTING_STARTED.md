---
title: Premiers pas
category: studio
keys:
---
D’un projet vide à un programme qui tourne sur l’automate : écrire le programme, le vérifier, le compiler, le transférer et suivre les valeurs.

## Étapes

- Appuyez sur Nouveau projet vide dans la fenêtre de départ, ou choisissez un modèle. Le projet a alors un automate avec le programme `Main` ; un projet entièrement vide en reçoit un la première fois que vous appuyez sur Simuler.
- Appuyez sur Exemple : une lampe qui clignote dans le programme vide, puis sur Simuler : le programme est compilé et tourne sur ce PC, sans automate, et les valeurs se trouvent à côté des variables.
- La première compilation prend quelques minutes, car Studio récupère les compilateurs (sous Windows aussi Node.js s’il manque). Une erreur du programme figure sous Messages et est marquée sur sa ligne ; corrigez-la et appuyez de nouveau sur Simuler.
- Ouvrez `Main (PRG)` dans l’arborescence du projet et écrivez le programme en texte structuré. D’autres programmes, blocs fonctionnels, FBD et Ladder s’ajoutent avec Ajouter un objet.
- Vérifier ST contrôle la syntaxe et les types sans compiler. Les erreurs et avertissements s’affichent sous Messages et sont marqués dans l’éditeur.
- Connectez-vous à l’automate sur la page runtime de l’appareil (adresse, utilisateur et mot de passe). L’adresse seule suffit, par exemple `192.168.1.10`. La première fois, Studio montre le certificat de l’automate ; comparez son empreinte et choisissez Faire confiance à la CA et se connecter. Le mot de passe n’est pas enregistré dans le fichier du projet.
- Compiler traduit le programme pour l’automate. Transférer et démarrer l’envoie et le démarre. Compiler et charger (Ctrl+F7) fait les deux d’un coup quand un automate est connecté.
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
- Extensions et préférences de Studio : [[EXTENSIONS]].
- Rapports sur le projet, ses adresses E/S et la configuration sur l’automate : [[REPORTS]].
- Valeurs que l’automate récupère de services web (prix, météo) : [[DATA_SOURCES]].
