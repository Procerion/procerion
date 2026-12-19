---
title: Procerion Runtime
category: extensions
keys: PROCERION
---
Procerion Runtime est le runtime d’automate open source de Procerion. Studio compile le programme, le transfère par le port de contrôle, puis lit et force des valeurs pendant son exécution.

## Ce qu’il fait

- Tourne sur un WAGO PFC200 (750-8212) avec les modules K-bus locaux, et sur un PC pour les essais.
- Compile le ST, le FBD et le Ladder avec STruC++ en un programme natif pour la cible.
- Remplace le programme en cours d’exécution quand une nouvelle compilation est transférée. Un nouveau programme démarre sans forçage.
- Lit des coupleurs comme le WAGO 750-362 en Modbus TCP, et le KNX via une passerelle KNXnet/IP que le runtime démarre et surveille.
- Prend en charge Watch avec valeurs en continu et le forçage, voir [[WATCH]].

## Connexion

- Le port de contrôle utilise TLS sur le port 7400, par exemple `tls://192.168.1.10:7400`. Choisissez le fichier CA du runtime s’il utilise son propre certificat.
- Connectez-vous avec l’utilisateur du runtime. Studio peut mémoriser le mot de passe dans le trousseau du système ; il n’est jamais enregistré dans le fichier du projet.

## Remarques

- Le K-bus n’est libre pour le runtime que si le runtime d’automate est réglé sur « None » dans l’administration web du PFC200.
- Voir aussi [[GETTING_STARTED]].
