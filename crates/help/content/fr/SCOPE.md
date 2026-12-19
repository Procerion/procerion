---
title: Oscilloscope, traces et boîte noire
category: studio
keys:
---
L’oscilloscope enregistre des variables à chaque cycle sur l’automate, sur l’horloge propre du runtime, et les affiche en courbes avec curseurs, zoom et analyse. Il nécessite le runtime Procerion (v0.25.0 ou plus récent).

## Enregistrer

- Ouvrez l’oscilloscope avec Débogage → Oscilloscope, ou avec Oscilloscope dans Watch.
- Ajouter des voies : faites glisser des variables depuis Watch ou Variables / Signaux, ou choisissez Ajouter au scope dans le menu contextuel de Watch. Jusqu’à 16 voies : BOOL, nombres et TIME.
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

## Échelle et lissage

- Le bouton de réglages sur la carte de la voie → Mettre à l’échelle dans une unité : deux points (brut → affiché) et une unité, par exemple 0 → 0 ppm et 32760 → 2000 ppm. Valeurs, curseurs, statistiques, voies calculées et niveau de déclenchement sont alors dans l’unité.
- Le même menu → Lisser : Médiane (supprime les pics et creux brefs, garde les marches nettes et au bon moment), Moyenne glissante ou Passe-bas (en retard comme un filtre dans l’automate). La fenêtre ou la constante de temps est en secondes. La courbe brute est affichée en pâle derrière.
- Cela ne concerne que l’affichage : l’enregistrement, le déclencheur et la boîte noire utilisent les valeurs brutes, et les enregistrements et traces sauvegardés gardent les valeurs brutes avec l’échelle et le lissage.
- Dans les expressions, median(x, s) donne la valeur médiane des s dernières secondes.

## Événements et notes

- Les marques du tracé montrent les écritures (W), forçages (F), libérations (R), dépassements (!), un nouveau programme (U), les alarmes (A) et vos notes (N). Événements ({}) dans le panneau de droite les liste, avec recherche, filtre par type et sauts.
- Les alarmes viennent de la configuration des alarmes (le runtime Procerion v0.45.0 ou plus récent les marque lui-même), de la passerelle IHM et de l’aperçu Visu.
- Clic droit dans le tracé → Ajouter une note ici… Avec un runtime à partir de v0.31.0, la note est aussi gardée dans l’enregistrement sur l’automate.
- Fichier enregistre et ouvre les enregistrements (.pscope), exporte en CSV et garde une référence de comparaison.

## Traces

Une configuration de l’oscilloscope peut être gardée avec l’automate dans le projet comme trace : voies, tâche, déclencheur et vue, mais pas les échantillons.

- Ajouter un objet → Trace …, ou Fichier → enregistrer la configuration comme trace dans l’oscilloscope. Les traces sont sous l’automate dans l’arbre, sous Traces.
- Cliquez sur une trace pour configurer l’oscilloscope ainsi. Quand la configuration a changé, la barre du haut propose Enregistrer dans la trace et Réinitialiser.

## Boîte noire

La boîte noire est un enregistrement qui tourne toujours sur l’automate. La fenêtre autour d’un instant y est enregistrée comme fichier et peut être récupérée ensuite, même si Studio n’était pas connecté. Elle nécessite le runtime Procerion v0.27.0 ou plus récent.

- Ouvrez-la avec Boîte noire sous l’automate dans l’arbre du projet, avec Ouvrir la boîte noire … dans la configuration des alarmes, ou avec le bouton Boîte noire de la barre d’outils de l’oscilloscope (groupe Enregistrement). Le panneau est à droite, sous les voies.
- Cochez Enregistrer une boîte noire sur l’automate. Elle reprend les voies, la tâche et le déclencheur de l’oscilloscope ; Reprendre les canaux et le déclencheur du scope les reprend à nouveau.
- Fenêtre et Avant donnent la longueur de la fenêtre en échantillons et la part avant l’instant. Conserver est le nombre d’enregistrements gardés par l’automate. Au plus toutes les ménage la mémoire flash lors des enregistrements déclenchés et des alarmes.
- Elle enregistre quand sa voie déclenche, avec Sauvegarder quand le chien de garde arrête le programme, avec Sauvegarder quand une alarme survient (la configuration des alarmes avec le runtime v0.45.0, la passerelle IHM sur l’automate depuis v0.30.0), et quand vous appuyez sur Sauvegarder maintenant.
- La configuration appartient à l’automate dans le projet et part avec le prochain téléversement.
- La liste montre les enregistrements sur l’automate avec l’heure et la cause. Ouvrir en affiche un dans l’oscilloscope avec l’instant à t = 0, et × le supprime.

Voir aussi [[WATCH]] et [[HMI]].
