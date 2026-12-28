---
title: Extensions et préférences
category: studio
keys:
---
Les extensions ajoutent des vues à l’oscilloscope, des services sur l’automate (comme Home Assistant ou un système central pour bornes de recharge), des outils et des appareils. Les réglages de Studio lui-même sont réunis dans une seule fenêtre.

## Extensions

Ouvrez la page avec **En ligne → Extensions** dans le ruban, ou dans l’arborescence du projet. La liste à gauche montre toutes les extensions, celles installées, celles avec une mise à jour, ou une catégorie ; la recherche porte sur les noms et les descriptions. Cliquez sur une carte pour lire ce que fait l’extension et où la trouver ensuite dans Studio.

- **Installer** et **Mettre à jour** téléchargent l’extension et l’utilisent aussitôt. Studio vérifie que le catalogue est signé par Procerion et que le paquet est bien celui du catalogue.
- **Depuis un fichier** installe un paquet reçu autrement : un zip, ou un dossier avec `package.toml`. Studio ne peut pas savoir qui a fait un tel paquet ; s’il contient ses propres programmes, il demande si vous faites confiance à la source.
- **Supprimer…** se trouve sur la page d’une extension que vous avez installée. Ce que les projets ont configuré pour elle y reste, et sur un automate elle continue de fonctionner.
- Une extension livrée avec Studio ne peut pas être supprimée, mais une version plus récente du catalogue est utilisée à sa place. Les runtimes Procerion et OpenPLC suivent Studio.

Sans réseau, la page montre les extensions installées et le catalogue de la dernière fois.

## Préférences

**Ctrl+,** ou le bouton en haut à droite ouvre les réglages de cet ordinateur : langue, démarrage de Studio, thème, zoom et ruban, contrôle continu du ST, assistant, extensions, catalogue de modules et emplacement des fichiers de Studio. Un changement s’applique aussitôt.

Les réglages propres à un projet ou à un automate se trouvent dans l’arborescence du projet, pas ici.

Voir aussi [[GETTING_STARTED]], [[LAYOUT]] et [[ASSISTANT]].
