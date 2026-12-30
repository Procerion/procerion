---
title: L’assistant
category: studio
keys:
---
L’assistant est un chat dans Studio qui vous accompagne dans tout le projet : planification, affectation des E/S, code ST, erreurs de compilation, transfert et essais. Il utilise Claude d’Anthropic ou un modèle local dans Ollama.

## Pour commencer

- Ouvrez-le avec Affichage → Assistant, ou Demander à l’assistant … dans le même onglet.
- Appuyez sur Paramètres dans le panneau et collez une clé API d’Anthropic. Elle est enregistrée dans le trousseau du système, jamais dans le projet. La variable d’environnement ANTHROPIC_API_KEY est utilisée si elle est définie.
- Si rien ne doit quitter la machine, choisissez Service → Ollama (modèle local) dans Paramètres et un modèle qui prend en charge les outils, par exemple qwen3:14b. Ollama n’a pas besoin de clé.
- Écrivez une question et appuyez sur Entrée. Maj+Entrée ajoute une ligne.

## Ce qu’il sait faire

- Lire les pages d’aide et les exemples, et répondre avec les mêmes noms de boutons que Studio.
- Proposer un modèle de projet de la page d’accueil et lire son README et ses sources, pour partir d’un programme qui fonctionne.
- Avec Claude : créer et modifier tout le projet. Il travaille sur une ébauche, une copie du projet tel qu’il est ouvert dans Studio, et peut écrire du ST, dessiner en FBD, Ladder et SFC, créer des écrans opérateur (HMI), des alarmes, des recettes, des traces et des tests, ajouter un API et des bibliothèques, et régler les tâches.
- Contrôler, compiler, tester et simuler l’ébauche sur votre ordinateur avant de vous montrer quoi que ce soit. Rien n’est transféré et votre propre dernière compilation reste.
- Tout montrer en une seule proposition, avec ce qui est nouveau, modifié et retiré. Cliquez sur une source ST modifiée pour la voir ligne par ligne. « Intégrer au projet » l’ajoute, « Annuler l’intégration » la retire tant que vous n’avez pas modifié le projet depuis, et « Refuser » jette l’ébauche.
- Lire les erreurs et avertissements, les valeurs Watch et les variables forcées pendant vos essais. Il ne peut ni écrire dans l’API ni forcer.
- Avec un modèle local dans Ollama : lire le projet, contrôler et compiler le ST à l’essai, et proposer une modification de Main ou d’un objet ST à la fois. « Appliquer la modification » l’ajoute et Ctrl+Z l’annule.

## Bon à savoir

- Une proposition n’est pas enregistrée : enregistrez le projet après l’avoir intégrée. Si vous êtes connecté à l’API, l’intégration vous déconnecte ; le programme de l’API n’est pas modifié.
- Si vous modifiez le projet pendant que l’assistant travaille, la carte le dit avant l’intégration.
- Pour essayer le programme sans API, intégrez la proposition et appuyez sur Simuler.

## Ce qu’il ne fait pas

- Enregistrer, transférer, forcer, ou démarrer et arrêter l’automate. C’est à vous de le faire.
- Régler les modules E/S, les coupleurs et KNX. Cela se fait dans la vue des appareils.

## Confidentialité

- Avec Claude, vos questions et ce que lit l’assistant sont envoyés à Anthropic. Avec Ollama sur cette machine, rien ne la quitte. Les mots de passe et les clés ne sont jamais envoyés.
- La conversation est enregistrée localement par fichier projet dans .studio/assistant, pour reprendre la prochaine fois. Nouvelle conversation la supprime.
- Si vous désactivez Autoriser l’assistant à lire le projet et les messages, il ne voit que l’aide et ce que vous écrivez.
- Voir aussi [[GETTING_STARTED]] et [[WATCH]].
