---
title: Rapports de projet
category: studio
keys:
---
Le rapport décrit le projet tel qu’il est dans Studio à cet instant : informations du projet, automates, E/S, tâches, objets, bibliothèques et ce que le programme emporte sur l’automate. Il s’ouvre depuis la page Informations du projet → « Exporter le rapport… ».

## Formats

- **HTML** et **PDF** : un rapport lisible avec table des matières. « avec source et diagrammes » inclut aussi le code ST et les diagrammes FBD/LD.
- **JSON** : l’instantané complet avec le texte exact, pour un traitement ultérieur.
- **Markdown** : un inventaire versionnable.
- **Adresses E/S CSV** : une ligne par voie de la vue des appareils avec station, module, voie, adresse, type et la variable que le programme a sur l’adresse.
- **Affectation E/S CSV** : les anciennes voies OpenPLC avec leurs adresses Modbus.

## Ce que montre le rapport

- **Instantané** : version de Studio, date, SHA-256 du projet, présence de modifications non enregistrées, et le commit Git du fichier de projet (avec la branche, et si le fichier a changé depuis).
- **Adresses E/S** : chaque station (modules propres de l’automate, coupleurs et appareils de terrain) avec les adresses calculées par la vue des appareils et la variable déclarée sur l’adresse dans Main, une GVL ou un programme.
- **Configuration sur l’automate** : alarmes, recettes, configuration des symboles, services de l’automate (serveur Modbus, page d’état, RTU), IHM sur l’automate, traces et boîte noire.

## Remarques

- Le rapport est établi à partir du projet, pas de ce qui s’exécute. Il ne lit pas les modules sur site.
- Les mots de passe, la clé de l’IHM et les autres secrets ne sont jamais inclus. Les documents intégrés sont seulement nommés.
- Voir aussi [[DEVICE_VIEW]] et [[PROJECT_GIT]].
