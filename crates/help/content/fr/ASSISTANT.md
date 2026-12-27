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
- Lire le projet : appareils, objets, sources ST, FBD et Ladder, ainsi que les erreurs et avertissements du contrôle ST et de la compilation.
- Contrôler une proposition avec la même vérification que Vérifier ST avant que vous la voyiez, sans modifier le projet.
- Faire une compilation d’essai avec le vrai compilateur de votre automate, d’une proposition ou du projet tel qu’il est, pour trouver ce que Vérifier ST ne voit pas. Rien n’est transféré et votre propre dernière compilation reste.
- Lire les valeurs Watch et voir quelles variables sont forcées pendant vos essais. Il ne peut ni écrire ni forcer.
- Proposer une modification de Main ou d’un objet ST. Vous voyez la modification ligne par ligne et choisissez Appliquer la modification ou Refuser. Une modification appliquée s’annule avec Ctrl+Z.

## Ce qu’il ne fait pas

- Enregistrer, conserver une compilation, transférer, forcer, ou démarrer et arrêter l’automate. C’est à vous de le faire.
- Modifier le FBD et le Ladder.

## Confidentialité

- Avec Claude, vos questions et ce que lit l’assistant sont envoyés à Anthropic. Avec Ollama sur cette machine, rien ne la quitte. Les mots de passe et les clés ne sont jamais envoyés.
- La conversation est enregistrée localement par fichier projet dans .studio/assistant, pour reprendre la prochaine fois. Nouvelle conversation la supprime.
- Si vous désactivez Autoriser l’assistant à lire le projet et les messages, il ne voit que l’aide et ce que vous écrivez.
- Voir aussi [[GETTING_STARTED]] et [[WATCH]].
