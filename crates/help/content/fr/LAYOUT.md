---
title: Panneaux et dispositions
category: studio
keys:
---
L’arborescence du projet, les documents, les symboles et propriétés, le panneau des messages et Watch sont des panneaux que vous disposez vous-même. Une disposition embrouillée est toujours à un clic de celle par défaut.

## Le ruban

- Les onglets du haut (Accueil, Insérer, Online, Débogage, Analyse, Projet, Affichage) contiennent les commandes en groupes nommés. Dans une fenêtre étroite, les groupes montrent des commandes plus petites, puis seulement les icônes ; le nom est dans l’infobulle.
- Un programme FBD, Ladder ou SFC ouvert, et une visualisation dans Visu Designer, a son propre onglet (FBD, Ladder, SFC ou Visu) avec ses outils : modifier, insérer, organiser, affichage et les autres. Il apparaît avec le document et disparaît quand vous le quittez. Au-dessus du dessin reste une seule ligne avec ce qui sert tout le temps, comme annuler et rétablir.
- Les symboles et propriétés s’affichent à côté des programmes. Les pages de réglages, comme les alarmes et les recettes, utilisent toute la largeur, et le panneau revient quand vous ouvrez un programme. Un point d’interrogation près du nom d’une page explique à quoi elle sert.
- Compiler, Compiler et charger, Simuler, Démarrer, Arrêter et Connecter sont toujours à droite des onglets.
- Ctrl+F1 ou un double-clic sur un onglet réduit le ruban à ses onglets. Un clic sur un onglet montre alors ses commandes jusqu’à ce que vous en utilisiez une.
- Ctrl+Maj+P trouve une commande par son nom. Dans l’éditeur ST, les mêmes touches ouvrent les commandes de l’éditeur.
- Fichier contient les commandes de projet, et tous les anciens menus sous Tous les menus.

## Disposer les panneaux

- Faites glisser un panneau par son onglet sur les flèches qui apparaissent : gauche, droite, haut, bas, ou le centre pour l’empiler en onglet à côté d’un autre panneau.
- Faites-le glisser hors des panneaux pour en faire une fenêtre flottante, et de nouveau sur les flèches pour l’ancrer.
- Faites glisser la ligne entre deux panneaux pour les redimensionner.
- Fermez un panneau avec × sur son onglet ; rouvrez-le sous Affichage (Arborescence du projet, Panneau des messages, Watch, Propriétés). Il revient là où la disposition par défaut le place.
- Les documents restent toujours ; ils ne peuvent être ni fermés ni détachés.
- Deux documents à la fois : faites glisser un onglet de document hors de la barre d’onglets (relâchez-le en bas de la fenêtre pour le placer en dessous), clic droit sur l’onglet → Ouvrir à côté ou Ouvrir en dessous, ou Affichage → Ouvrir à côté. Cela place le document actif dans son propre panneau, que vous pouvez faire glisser, empiler ou détacher comme les autres. Cliquez dans un panneau pour rendre son document actif (symboles, propriétés et raccourcis le suivent). Clic droit sur l’onglet → Retour dans Documents, ou × pour fermer le document. Les documents ouverts à côté ne sont pas enregistrés avec une disposition.
- Watch : Ouvrir dans sa propre fenêtre place Watch dans une vraie fenêtre à part, que vous pouvez déplacer sur un autre écran ; fermez-la, ou choisissez Ramener Watch ici, pour le remettre dans son panneau. Le graphique Watch a aussi son bouton de fenêtre.

## Dispositions

- Affichage → Espaces de travail → Réinitialiser la disposition : retour à la disposition par défaut (arborescence à gauche, documents au centre, symboles et propriétés à droite, messages et Watch en onglets en bas).
- Espaces de travail : Programmation est la disposition par défaut ; Mise en service donne à Watch un grand panneau avec les messages à côté et omet les symboles et propriétés.
- Enregistrer la disposition actuelle sous : donnez-lui un nom et choisissez-la plus tard sous Dispositions enregistrées ; × la supprime. Un nom existant est remplacé. 20 au plus.
- Studio retient votre disposition d’une session à l’autre, par utilisateur (`.studio/layouts.json`). Les fenêtres flottantes se rouvrent à un emplacement par défaut.
- Dans le concepteur Visu et la page CNC, le panneau des messages, Watch et les symboles et propriétés laissent la place (les symboles aussi dans Bibliothèques) et reviennent quand vous en sortez.

## Remarques

- Voir aussi [[GETTING_STARTED]] et [[WATCH]].
