---
title: Watch et forçage
category: studio
keys:
---
Watch affiche les valeurs des variables du programme pendant qu’il tourne sur l’automate. Le forçage impose une valeur pour les essais, par exemple pour simuler une entrée.

## Lire les valeurs

- Compilez et transférez d’abord le programme, pour que Studio connaisse ses variables.
- Lire les valeurs en continu (lecture seule) met les valeurs à jour en permanence ; Lire une fois prend un instantané.
- Les valeurs modifiées sont mises en évidence. Survolez une valeur pour voir la précédente.

## Forçage

- Cochez Autoriser le forçage pour cette connexion. L’interrupteur est de nouveau désactivé après une nouvelle connexion ou un transfert.
- Faites un clic droit sur une valeur, choisissez Forcer la valeur …, saisissez la nouvelle valeur et confirmez.
- Une variable forcée garde sa valeur jusqu’à sa libération, même si Studio se déconnecte. Libérer libère une variable, Tout libérer les libère toutes.
- Se connecter, se déconnecter ou transférer alors que des valeurs sont forcées donne d’abord un avertissement ; la deuxième fois, l’action est exécutée. Un nouveau programme dans Procerion Runtime démarre sans forçage.
- Chaque forçage et chaque libération sont journalisés avec l’heure, l’utilisateur et la valeur.
- Les variables STRING (Procerion Runtime v0.9 et plus) s’affichent comme texte et peuvent être écrites et forcées : saisissez le texte tel quel, ou comme littéral IEC entre apostrophes ('It$'s', $N pour un saut de ligne). 126 octets au plus.

## Recettes

Ajouter un objet → Recipe Manager … sous un automate crée une définition de recettes : les lignes sont des variables, les colonnes des recettes (jeux de valeurs).

- Ajouter des variables … choisit dans la dernière compilation ; une valeur est vérifiée selon le type de la variable pendant la saisie.
- Écrire dans la colonne d’une recette met une fois les variables de l’automate à ses valeurs, après confirmation. C’est une écriture simple, pas un forçage : le programme peut les modifier de nouveau. Une valeur vide reste telle quelle. 64 valeurs au plus sont prises entre deux cycles, puis les 64 suivantes.
- Lire reprend les valeurs de l’automate dans la recette ; Lire depuis l’automate comme nouvelle recette crée une nouvelle colonne.
- Exporter CSV… et Importer CSV… vont vers un tableur et en reviennent (point-virgule, première ligne Variable;Type;Comment;recettes).
- Chaque valeur écrite est journalisée avec l’heure, l’utilisateur et la valeur, comme un forçage.

### Recettes sur l’automate

Avec **Sur l’automate**, les recettes accompagnent le programme sur l’automate (runtime Procerion v0.60.0 ou plus récent), et le programme les charge et les enregistre lui-même, même sans Studio. À la compilation, Studio déclare quatre variables INT dans le programme choisi (le premier appelé par la tâche si aucun autre n’est choisi), pour une définition nommée Beer :

- `Recipe_Beer_Load` : mettez-la au numéro d’une recette (1, 2, … dans l’ordre des colonnes) et le runtime écrit ses valeurs entre deux cycles.
- `Recipe_Beer_Save` : mettez-la au numéro d’une recette et le runtime enregistre les valeurs du programme dans cette recette, dans un fichier sur l’automate que redémarrage et chargement conservent.
- `Recipe_Beer_Loaded` : la recette chargée en dernier.
- `Recipe_Beer_Status` : 1 chargée, 2 enregistrée, −1 pas de telle recette, −2 non écrite, −3 non enregistrée.

Le runtime remet Load et Save à 0 quand il a fini ; mettez-les donc une fois (sur un front), pas à chaque cycle. Une valeur enregistrée par le programme est chargée jusqu’à ce que le projet donne une autre valeur à cette valeur : la dernière modification l’emporte. **Récupérer de l’automate** reprend dans Studio les valeurs que l’automate charge maintenant.

Dans une IHM, choisissez la définition sous **Recettes** dans une liste de paramètres (Visu Designer → Paramètres). Studio place des lignes en tête de la liste et les garde en phase : **Charger la recette** et **Enregistrer dans la recette**, où l’opérateur choisit une recette par son nom, ainsi que la recette chargée et l’état. L’enregistrement écrase aussitôt la recette sur l’automate. Avec la passerelle IHM sur l’automate, l’écriture doit être activée.

## Remarques

- Le forçage passe outre le programme et les entrées. Ne l’utilisez que sur une installation où c’est sans danger.
- Tous les runtimes ne prennent pas en charge le forçage ; Studio indique ce que permet celui qui est connecté.
- Voir aussi [[GETTING_STARTED]].
