---
title: Oscilloscope, traces et boîte noire
category: studio
keys:
---
L’oscilloscope enregistre des variables à chaque cycle sur l’automate, sur l’horloge propre du runtime, et les affiche en courbes avec curseurs, zoom et analyse. Il nécessite le runtime Procerion (v0.25.0 ou plus récent).

## Enregistrer

- Ouvrez l’oscilloscope avec Débogage → Oscilloscope, ou avec Oscilloscope dans Watch.
- Ajouter des voies : cherchez dans le champ au-dessus des voies, qui trouve toutes les variables du programme, faites glisser une variable depuis Watch, ou faites un clic droit dessus dans Watch ou dans un programme et choisissez Ajouter au scope. Jusqu’à 16 voies : BOOL, nombres et TIME.
- Choisissez la tâche, une exécution sur n et le nombre d’échantillons, puis appuyez sur Enregistrer. Arrêt termine.
- Les voies analogiques partagent un axe, ou en ont chacune un avec Échelles propres. Les voies BOOL sont des pistes numériques en dessous.
- La molette zoome, le glisser déplace, un double clic montre tout. Suivre garde les dernières secondes à l’écran. La frise sous le tracé montre tout l’enregistrement.
- Les curseurs A et B donnent le temps, Δt et les valeurs, et Entre A et B donne moyenne, RMS, min, max et fréquence.
- Détacher place l’oscilloscope dans sa propre fenêtre, par exemple sur un autre écran.

## Déclencheur

- Normal donne une fenêtre à chaque déclenchement, Unique une fenêtre puis l’arrêt.
- Choisissez la voie, le front (montant, descendant ou les deux) et le niveau ; un BOOL déclenche sur son changement. Avant est la part de la fenêtre avant le déclenchement.
- Dépassement au lieu de Canal déclenche quand la tâche enregistrée dépasse son cycle : la fenêtre montre ce qui y a mené (runtime Procerion v0.61.0).
- Auto donne une fenêtre aussi quand rien n’a déclenché pendant la durée d’une fenêtre, pour que l’image ne s’arrête jamais ; la ligne d’état dit quand une fenêtre est venue en auto.
- Avant l’enregistrement, le niveau est une ligne T pointillée dans le tracé : faites-la glisser vers le haut ou le bas.

## Analyse

- Vues : dans le temps, XY, FFT et spectrogramme.
- Voie calculée crée une voie à partir d’autres avec une expression (par exemple a - b, rms(x, 1) ou power(u, i)).
- Le bouton de réglages sur la carte de la voie (les curseurs à côté de ×), ou clic droit sur le nom de la voie : fréquence et RMS dans le temps, puissance avec une voie de courant, THD dans le temps, papillotement et Limites (haute et basse).
- En FFT : puissance par harmonique, barres et limites de l’EN 50160 et de l’IEC 61000.

## Vos propres vues

- Choisissez + Vue au-dessus de la barre d’outils pour une vue de votre domaine, un de vos modèles ou une vue vide. Courbes est l’oscilloscope habituel.
- Cette vue → Enregistrer comme modèle… garde une vue pour d’autres projets, avec un domaine et une icône. Les fichiers sont sous Mes modèles de vue et peuvent être donnés à d’autres ; Importer un modèle de vue… en ouvre un.
- + Panneau ajoute un panneau. Faites-le glisser par son nom pour diviser, empiler ou déplacer ; × l’enlève. Cette vue renomme, duplique et supprime.
- Le paquet Analyse de réseau donne phaseurs, composantes symétriques, déséquilibre, puissance et harmoniques de trois tensions et courants. Choisissez les voies sous Voies et paramètres ; Studio les propose d’après des noms comme UL1 et IL1.
- Puissance et énergie montre P, Q et S dans le temps, le triangle des puissances et l'énergie reçue et fournie. L'énergie est comptée pendant l'enregistrement et finit avec lui ; un registre durable a sa place dans le programme de l'automate.
- Dans un réseau sans neutre (IT ou TT, 230 V entre phases), réglez Réseau sur Sans neutre et choisissez les tensions entre phases. Deux tensions et deux courants suffisent ; la puissance totale est juste, la valeur par phase n'en est qu'une part.
- Impédance montre Z = U/I dans le plan R/X avec son trajet et des zones de référence au choix. Les zones servent à comparer, ce ne sont pas les réglages d'un relais.
- Analyse PID (le paquet Analyse de régulation) lit le temps mort, la montée, le dépassement et la stabilisation d’un échelon de la consigne. Appuyez sur Garder comme avant, changez le réglage et refaites un échelon pour voir les deux côte à côte. Qualité de la boucle montre la tenue de la consigne en marche normale. L’analyse n’écrit rien dans l’automate.
- Le paquet Analyse de ventilation offre Air humide (les points de la centrale dans un diagramme de Mollier ou de teneur en eau, avec point de rosée et enthalpie) et Centrale de traitement d’air (récupération de chaleur, SFP, débit et filtres). ≈ marque une humidité non mesurée, déduite du point précédent.
- Placez seulement le curseur A pour voir un instant, ou A et B pour les échantillons entre eux.
- Les courbes demandent une tâche et une entrée rapides : 1 ms donne 20 échantillons par période à 50 Hz. Avec un module de mesure, les voies contiennent plutôt des valeurs efficaces.
- + Vue → Événements et comparaison place les enregistrements de protections (COMTRADE), les enregistrements sauvegardés et celui-ci sur un axe de temps, alignés par les horloges, les déclenchements, les formes d’onde ou à la main, avec une liste de tous les événements. Ouvrir dans l’oscilloscope permet d’utiliser curseurs, FFT et Analyse de réseau sur un tel enregistrement.

## Instruments de mesure

- Le bouton **+ Instrument** à côté des courbes connecte un instrument de mesure, et ses mesures deviennent des voies à côté de celles de l’automate. Les instruments viennent avec l’extension Instruments de mesure ; elle en contient un simulé pour essayer.
- **Instrument SCPI** : multimètres, alimentations, analyseurs de puissance et enregistreurs sur le réseau ou un port série, et sur USB et GPIB si VISA est installé. Sans autre choix, il lit ce que l’instrument est réglé pour mesurer ; avec vos propres questions, chaque ligne du tableau est une voie.
- **Compteur Modbus** lit des compteurs d’énergie et autres par TCP ou RTU, avec un tableau des registres ou un modèle connu.
- Un fichier CSV d’un enregistreur s’ouvre avec Fichier, Ouvrir un enregistrement.
- Sans voie de l’automate, l’oscilloscope peut enregistrer l’instrument seul, sans connexion ni compilation.
- Le plus rapide de l’automate et des instruments fixe les échantillons. Les autres gardent leur dernière valeur jusqu’à la suivante.
- Les informations de l’enregistrement disent de combien les temps de l’automate et de l’instrument peuvent différer.
- Si l’instrument perd le contact, la courbe a un trou, et Studio se reconnecte tout seul.
- Studio lit seulement l’instrument, il n’y règle rien.

## Réglage et contrôle d’une installation

- **+ Vue → Sonde et référence** compare une sonde de l’installation à un instrument de référence. La référence est une voie, ou vous la lisez sur l’instrument et la saisissez.
- Prenez un point à des valeurs basses, moyennes et hautes. Studio montre l’écart par rapport à votre tolérance et calcule la correction : le décalage, ou le décalage et le gain quand les points sont assez éloignés. Copiez la ligne de ST, ou utilisez la nouvelle échelle, pas les deux.
- **+ Vue → Débit par bouche** contient les bouches d’une installation avec leur débit prévu. Ajoutez-les une à une, ou collez-les depuis un tableur. Mesurez le débit, ou la pression et le facteur k de la bouche.
- Après chaque mesure, la vue passe à la bouche suivante. Étape suivante indique quelle bouche fermer et de combien, et la vitesse du ventilateur quand les bouches se partagent l’air comme prévu. ▼ marque la bouche qui reste entièrement ouverte.
- Une mesure est la moyenne des dernières secondes pendant l’enregistrement. Attendez Stable. Dans un enregistrement arrêté ou ouvert depuis un fichier, placez les curseurs A et B autour de la partie à utiliser.
- **Rapport de réglage** crée une page PDF ou HTML pour le client avec les instruments, les résultats avant et après et la place pour les signatures, et un fichier CSV avec chaque mesure. Les mesures sont enregistrées avec le projet.

## Échelle et lissage

- Le bouton de réglages sur la carte de la voie → Mettre à l’échelle dans une unité : deux points (brut → affiché) et une unité, par exemple 0 → 0 ppm et 32760 → 2000 ppm. Valeurs, curseurs, statistiques, voies calculées et niveau de déclenchement sont alors dans l’unité.
- Le même menu → Lisser : Médiane (supprime les pics et creux brefs, garde les marches nettes et au bon moment), Moyenne glissante ou Passe-bas (en retard comme un filtre dans l’automate). La fenêtre ou la constante de temps est en secondes. La courbe brute est affichée en pâle derrière.
- Cela ne concerne que l’affichage : l’enregistrement, le déclencheur et la boîte noire utilisent les valeurs brutes, et les enregistrements et traces sauvegardés gardent les valeurs brutes avec l’échelle et le lissage.
- Dans les expressions, median(x, s) donne la valeur médiane des s dernières secondes.

## Événements et notes

- Les marques du tracé montrent les écritures (W), forçages (F), libérations (R), dépassements (!), un nouveau programme (U), les alarmes (A) et vos notes (N). Événements ({}) dans le panneau de droite les liste, avec recherche, filtre par type et sauts. Une variable écrite sans cesse ne reçoit que de petits traits en haut et n’est pas dans la liste ; Répétées la montre.
- Les alarmes viennent de la configuration des alarmes (le runtime Procerion v0.45.0 ou plus récent les marque lui-même), de la passerelle IHM et de l’aperçu Visu.
- Clic droit dans le tracé → Ajouter une note ici… Avec un runtime à partir de v0.31.0, la note est aussi gardée dans l’enregistrement sur l’automate.
- Fichier enregistre et ouvre les enregistrements (.pscope), exporte en CSV et garde une référence de comparaison.

## Traces

Une configuration de l’oscilloscope peut être gardée avec l’automate dans le projet comme trace : voies, tâche, déclencheur et vue, mais pas les échantillons.

- Ajouter un objet → Nouvelle trace …, ou Fichier → enregistrer la configuration comme trace dans l’oscilloscope. Les traces sont sous l’automate dans l’arbre, sous Traces.
- Cliquez sur une trace pour configurer l’oscilloscope ainsi. Quand la configuration a changé, la barre du haut propose Enregistrer dans la trace et Réinitialiser.

## Boîte noire

La boîte noire est un enregistrement qui tourne toujours sur l’automate. La fenêtre autour d’un instant y est enregistrée comme fichier et peut être récupérée ensuite, même si Studio n’était pas connecté. Elle nécessite le runtime Procerion v0.27.0 ou plus récent.

- Ouvrez-la avec Boîte noire sous l’automate dans l’arbre du projet, avec Ouvrir la boîte noire … dans la configuration des alarmes, ou avec le bouton Boîte noire de la barre d’outils de l’oscilloscope (groupe Enregistrement). Le panneau est à droite, sous les voies.
- Cochez Enregistrer une boîte noire sur l’automate. Elle reprend les voies, la tâche et le déclencheur de l’oscilloscope ; Reprendre les canaux et le déclencheur du scope les reprend à nouveau.
- Fenêtre et Avant donnent la longueur de la fenêtre en échantillons et la part avant l’instant. Conserver est le nombre d’enregistrements gardés par l’automate. Au plus toutes les ménage la mémoire flash lors des enregistrements déclenchés et des alarmes.
- Elle enregistre quand sa voie déclenche, avec Sauvegarder quand le chien de garde arrête le programme, avec Sauvegarder quand une alarme survient (la configuration des alarmes avec le runtime v0.45.0, la passerelle IHM sur l’automate depuis v0.30.0), et quand vous appuyez sur Sauvegarder maintenant.
- La configuration appartient à l’automate dans le projet et part avec le prochain téléversement.
- La liste montre les enregistrements sur l’automate avec l’heure et la cause. Ouvrir en affiche un dans l’oscilloscope avec l’instant à t = 0, et × le supprime.

## Profileur

Debug → Profileur montre ce que coûte chaque POU sur l’automate (runtime Procerion v0.90.0 ou plus récent).

- Activez Mesurer le temps de chaque POU du programme, puis compilez et téléversez. Chaque PROGRAM, FUNCTION_BLOCK, FUNCTION et METHOD est mesuré ; chaque appel coûte deux lectures de l’horloge, désactivez donc la mesure quand vous avez fini.
- Le tableau montre, par POU, son temps propre dans la dernière exécution d’une tâche (sans les appels qu’elle fait), le temps avec ses appels, les appels de cette exécution, les moyennes, l’appel le plus long et tous les appels. Part est la part de la POU dans l’ensemble des temps propres.
- Remettre les compteurs à zéro remet à 0 les appels, les moyennes et l’appel le plus long. Copier le tableau le donne en texte pour un tableur.
- Oscilloscope enregistre le temps de chaque exécution d’une POU dans l’oscilloscope, à côté des signaux du programme. Watch peut aussi lire les valeurs : ce sont les variables PROCERION_PROFILE.<POU>.<CHAMP>.

## Débogueur

Débogage → Débogueur arrête le programme sur une ligne et vous permet de le parcourir ligne par ligne (runtime Procerion v0.91.0 ou plus récent).

- Cochez Compiler avec le débogage, puis compilez et chargez. Chaque ligne reçoit un contrôle, le programme devient donc un peu plus lent ; désactivez-le avant la mise en service.
- Cliquez dans la marge à gauche de l’éditeur ST, ou appuyez sur F9, pour poser ou retirer un point d’arrêt. Un point d’arrêt sur une ligne sans instruction (une déclaration, END_IF) prend la ligne suivante qui en a une dans la même POU.
- Quand une tâche atteint un point d’arrêt, Studio ouvre la ligne et la marque. Seule cette tâche attend ; avec un fil par tâche, les autres continuent.
- Continuer (F5) va jusqu’au point d’arrêt suivant. Pas à pas principal (F10) va à la ligne suivante, Pas à pas détaillé (F11) entre aussi dans un bloc, une fonction ou une méthode appelée, Pas à pas sortant (Maj+F11) va à la ligne après l’appel.
- La pile d’appels montre les POU de la tâche jusqu’à la ligne ; un clic en ouvre une.
- Tant que le programme est arrêté, Watch et l’éditeur montrent ses valeurs à cet endroit, et une valeur peut être écrite (pas forcée). Les sorties gardent leurs valeurs et les E/S ne sont pas échangées ; un coupleur de bus de terrain peut couper ses sorties avec son propre chien de garde. Le chien de garde du runtime laisse une tâche qui attend tranquille.
- Un arrêt, un chargement ou Retirer tous les points d’arrêt laisse le programme continuer.
- Dans un objet FBD, LD ou SFC, cochez dans la fenêtre du débogueur les réseaux ou les étapes où le programme doit s’arrêter : un réseau FBD ou LD s’arrête à sa première instruction, une étape SFC à chaque cycle où elle est active. Studio ouvre le réseau quand le programme s’y arrête.
- Un point d’arrêt peut avoir une condition, comme Compteur > 10 AND NOT Fini, et un compteur de passages : il ne s’arrête que si la condition est vraie, et seulement une fois sur n (runtime v0.92.0 ou plus récent). Un nom sans chemin est une variable de l’instance de l’objet quand l’objet a une seule instance ; sinon, écrivez le chemin complet. Un point d’arrêt avec condition a un point creux dans la marge.

Voir aussi [[WATCH]] et [[HMI]].
