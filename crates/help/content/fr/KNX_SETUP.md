---
title: KNX
category: studio
keys:
---
Un appareil avec Procerion Runtime peut lire et écrire des adresses de groupe KNX via KNXnet/IP. Une passerelle KNX sur l’automate fait la traduction entre KNX et les variables de Main.

## Configuration

- Choisissez KNX sous l’appareil dans l’arborescence du projet et appuyez sur Activer KNX pour cet appareil.
- Sous Connexion, choisissez Tunnel (interface KNX IP) avec l’adresse IP de l’interface, ou Routage (multicast) avec l’interface réseau.
- Ajouter un point crée une ligne : nom du signal, adresse de groupe (par exemple 1/1/1), type de point de données (par exemple 9.001) et sens. Entrée va de KNX vers l’automate, Sortie de l’automate vers KNX.
- Lire au démarrage demande la valeur quand la connexion s’établit. Pour les sorties, Répondre aux lectures renvoie la dernière valeur, et Répéter réécrit la valeur à intervalle fixe.

## Importer depuis ETS

- Exportez les adresses de groupe dans ETS en CSV ou XML et choisissez Importer depuis ETS ….
- Les noms deviennent des noms de signaux (æ, ø et å deviennent ae, oe et aa) et DPST-9-1 devient 9.001. Tout arrive comme entrée ; réglez ensuite le sens des sorties.

## Utilisation dans le programme

- Insérer dans Main ajoute les variables Knx_ manquantes dans Main, avec Annuler dans l’éditeur ST.
- La compilation s’arrête avec un message si la configuration contient des erreurs ou s’il manque des variables dans Main. Sinon la configuration KNX accompagne le programme, et le runtime démarre la passerelle au transfert.
- Passerelle KNX sur l'API indique si la passerelle tourne tant que Studio est connecté.
- Exporter la configuration … écrit les fichiers générés dans un dossier, pour contrôle ou exploitation manuelle.

## Remarques

- Les modules KNX de WAGO (753-646/753-1646) ne sont pas encore utilisés directement ; utilisez une interface KNX IP ou un routeur IP.
- Voir aussi [[DEVICE_VIEW]] et [[GETTING_STARTED]].
