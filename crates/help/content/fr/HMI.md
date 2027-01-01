---
title: Visualisations et IHM
category: studio
keys:
---
Une visualisation est un panneau opérateur avec son propre design. Un projet peut en avoir plusieurs, par exemple un dans la chaufferie, un à l’accueil et un par zone. Le même design fonctionne en panneau natif, dans le navigateur et sur Android.

## Créer et dessiner

- Insérer → Nouvelle visualisation … en crée une. Elle apparaît sous Visualisations dans l’arborescence du projet, avec un ID HMI qui ne change pas quand vous la renommez.
- Cliquez sur la visualisation pour ouvrir le Visu Designer. Choisissez des composants dans la palette, placez-les sur le canevas et réglez les propriétés du composant sélectionné.
- Liez les composants aux variables avec Parcourir les variables automate. La liste vient de la dernière compilation ; avant compilation, Studio affiche les chemins tirés des déclarations.
- Ajouter une alarme lie une alarme à un signal BOOL. Elle est listée tant que le signal est actif.
- Aperçu exécute les panneaux : avec les données réelles quand Studio est connecté et qu’un élément est lié à une variable, sinon avec des données d’exemple. Cochez Données réelles pour afficher à la place les valeurs du runtime connecté : compilez, téléversez et connectez-vous (En ligne → Connexion au runtime …), puis l’aperçu lit les signaux liés à côté de la liste Watch, sans la modifier, et en priorité si la runtime ne peut pas tout lire à la fois. Les commandes n’écrivent depuis l’aperçu que si Les commandes écrivent dans l’automate est activé (voir ci-dessous). Un modèle affiche sa première instance. Une courbe liée à une seule variable trace les valeurs enregistrées depuis la connexion de l’aperçu ou du HMI (la dernière minute). Si Studio n’est pas connecté lorsque vous cochez Données réelles, il propose de se connecter maintenant, d’ouvrir les paramètres de connexion ou d’attendre.
- Un bouton peut écrire dans l’automate sous Actions → Écrire dans l’automate : Activer (TRUE), Désactiver (FALSE), Basculer, Momentané (TRUE tant qu’il est maintenu) ou Écrire une valeur, avec confirmation en option. La passerelle HMI n’écrit que lorsqu’elle tourne avec --allow-writes (qui exige une clé d’accès), uniquement ce que le design déclare, et journalise chaque commande. Dans l’aperçu, les commandes n’écrivent qu’avec Données réelles et Les commandes écrivent dans l’automate activés, une fois via la connexion runtime de Studio, et chaque écriture est consignée dans le journal d’audit du projet (.studio/audit/writes.jsonl).
- Un composant Numeric peut laisser l’opérateur régler sa variable (Bindings → Saisie opérateur), entre un minimum et un maximum en option. Dans le HMI, un crayon le signale ; un clic sur la valeur en demande une nouvelle, et la passerelle ne l’écrit que comme un nombre dans les limites.
- Un composant Numeric peut afficher une unité après la valeur (Bindings → Unité) et la colorer selon des limites (Bindings → Limites) : au-delà d’une limite d’avertissement en jaune, au-delà d’une limite d’alarme en rouge.
- La saisie opérateur peut afficher un pavé numérique pour écrans tactiles, être un mot de passe ou un PIN (saisi comme ●●●●, jamais affiché, publié ni journalisé) et n’autoriser que certains caractères, comme 0123456789. Un PIN est écrit dans une variable entière que le programme vérifie ; les zéros initiaux sont perdus. Le champ Unité propose une liste d’unités courantes comme °C.
- Chaque design choisit comment afficher les nombres, 17.9 ou 17,9 (Signe décimal dans l’onglet Visu) ; les opérateurs peuvent saisir un point ou une virgule, et le pavé affiche le séparateur du design.
- La saisie opérateur peut proposer des choix nommés (Bindings → Saisie opérateur → Choix), comme Auto = 0, Manuel = 1, Arrêt = 2 : le composant affiche le nom de la valeur actuelle, un clic montre un bouton par choix, et seules leurs valeurs sont écrites.
- Tout composant peut n’être affiché que tant qu’un signal est actif (Bindings → Visibilité → Visible quand, un BOOL), par exemple un symbole d’alarme ; dans l’éditeur et avec des données d’exemple, il est toujours affiché. Gauge, Bar, Progress et Tank acceptent des limites comme Numeric : le remplissage devient jaune en avertissement et rouge en alarme.
- Une vanne liée à un nombre 0–100 affiche sa position en barre et en pourcentage. Un tuyau avec Pleine vitesse à (Bindings) va plus ou moins vite selon la valeur, à pleine vitesse à cette valeur.
- Un tuyau peut avoir des coudes (Bindings → Tracé → Créer un coude) : faites glisser ses points sur le canevas ou réglez-les dans la liste ; le flux suit tout le tracé, du premier au dernier point lorsque la valeur est positive.
- Faites glisser une extrémité du tuyau sur une pompe, une vanne, un réservoir, un ventilateur, un registre, un moteur ou un autre tuyau : elle s'accroche au milieu d'un côté ou au point du tuyau (un té). Le tuyau s'agrandit ou se déplace pour contenir tout le tracé, même quand un point sort de l'ancien cadre.
- « Gaine de ventilation » dessine le tuyau comme une gaine plus large aux extrémités et angles droits.
- Un tuyau accroché suit : déplacez ou redimensionnez la pompe, la vanne, le réservoir, le ventilateur, le registre ou le moteur et les extrémités du tuyau suivent (une seule annulation) ; déplacez un tuyau entier et les tés accrochés à ses points suivent. Tirez une extrémité pour la détacher.
- Un tuyau sans liaison prend le flux de la pompe ou du ventilateur auquel il est accroché : en marche, le flux s’en éloigne, aussi dans les tés accrochés plus loin. « Inverser le sens du flux » retourne le sens d’un tuyau.
- Les tuyaux qui se croisent sans raccord sont dessinés avec un pont : le tuyau le plus haut dans Calques laisse un espace dans celui du dessous. Des extrémités qui se rejoignent sont un raccord, pas un croisement.
- Une saisie opérateur avec Min et Max peut afficher un curseur (Bindings → Saisie opérateur → Curseur, avec un pas facultatif) à côté du champ texte.
- Chaque composant peut avoir son propre aspect sous Properties → Style : arrière-plan, couleur et épaisseur de bordure, rayon des coins et couleur du texte, et pour les boutons un arrière-plan et un texte de bouton. Une couleur non cochée utilise le thème.
- Les tuyaux et Energy flow montrent le sens du flux selon le signe de la valeur liée (un nombre avec ou sans unité, ou marche/arrêt). Dans l’éditeur, une flèche l’indique ; dans l’aperçu, avec des données réelles et dans le HMI, le flux se déplace. Dans Energy flow, le PV, la batterie et le réseau alimentent le nœud quand la valeur est positive, et la charge y puise.
- Un ventilateur en marche fait tourner ses pales, une pompe ou un moteur en marche montre un anneau de points qui tourne, et les voyants d’alarme d’une liste d’états clignotent, dans l’aperçu, avec des données réelles et dans le HMI.
- Energy flow peut lier chaque branche séparément (Bindings → Lier chaque branche séparément) : une variable et une unité chacune pour le PV, la batterie, le réseau et la charge.
- Une liste d’états peut lier un signal par voyant (Bindings → Voyants), en général un BOOL, avec la couleur affichée à l’état actif : vert, jaune ou rouge. Un mot d’état comme Fault ou Trip fixe la couleur lui-même.

## Modèles pour plusieurs zones

- Écrivez `{parameter}` dans les chemins de signaux, les titres ou les textes de lignes, par exemple `MAININSTANCE.{zone}.TEMP`. La visualisation devient alors un modèle.
- Instances … ajoute une instance par zone. Chaque instance devient une IHM distincte avec ses propres valeurs et son propre ID HMI.

## Exécuter avec l’automate

- Compilez le programme et choisissez Exporter la table des symboles… dans Watch. Exportez de nouveau après chaque modification du programme.
- Lancez procerion-hmi-gateway avec --project (le fichier projet), --symbols (la table des symboles) et --endpoint (l’adresse du runtime). La passerelle lit le runtime et gère l’état des alarmes pour tous les panneaux.
- Connectez le panneau à la passerelle avec l’adresse et l’ID HMI, par exemple `procerion-visu ws://plc:8790/sone-2`.
- La passerelle HMI sur un automate Procerion (runtime v0.72.0 ou plus récent, TLS sur le port de contrôle) est chiffrée avec le certificat du runtime : les navigateurs ouvrent `https://plc:8790/sone-2`, et un panneau natif utilise `procerion-visu wss://plc:8790/sone-2 --ca ca.pem` avec le certificat de l’AC du runtime. Un renouvellement dans la carte Certificats s’applique à la connexion suivante.

## Configuration des alarmes

Ajouter un objet → Configuration des alarmes … sous un automate crée les alarmes de l’automate. Elles sont évaluées dans le programme de l’automate, pas dans l’IHM : Studio les écrit dans le programme à la compilation, après ses déclarations et sur la même ligne (les numéros de ligne du programme restent), et elles s’exécutent au début de chaque cycle. Elles s’exécutent dans le premier programme appelé par une tâche, ou dans celui choisi sous Programme.

- Chaque alarme a un nom, un message, une gravité (High, Medium, Low, Info), une condition et un retard à l’enclenchement. La condition est un BOOL à TRUE ou à FALSE, une valeur au-dessus ou en dessous d’une limite (un nombre ou une variable) avec hystérésis, ou une expression ST dans la portée du programme, par exemple Level > 80 AND Pump.Run.
- Le programme reçoit Alarm_<Nom>_Active, Alarm_<Nom>_Unacked, Alarm_<Nom>_Ack et Alarm_<Nom>_Count. Écrivez TRUE dans _Ack pour acquitter ; le programme le remet à FALSE. Une alarme sans la case Acquitter n’est jamais non acquittée.
- Alarms_Active et Alarms_Unacked les comptent, Alarms_Highest donne la gravité la plus haute des alarmes actives (4 haute … 1 info, 0 aucune), et Alarms_AckAll acquitte toutes les alarmes.
- En ligne lit leur état depuis l’automate ; Acquitter et Tout acquitter écrivent depuis Studio, dans le journal d’audit.
- Dans une IHM : sélectionnez une liste d’alarmes et cochez Alarmes de la configuration des alarmes de l’automate sous Alarmes. La liste montre alors toutes les alarmes de la configuration, tenues à jour avec elle, à côté de ses propres lignes. L’automate détient leur état : la liste montre ce que dit le programme (active, acquittée, disparue mais non acquittée), et Acquitter écrit TRUE dans le _Ack de chaque alarme. Il faut que la passerelle IHM puisse écrire (IHM sur l’automate : Écriture ; sur un PC : --allow-writes) ; une passerelle en lecture seule les laisse non acquittées, et le panneau reçoit un message qui en donne la raison (aussi quand l’automate n’est pas joint ou refuse l’écriture). Dans l’aperçu Visu, activez Les commandes écrivent dans l’automate avec les données réelles.
- Messages par langue : ajoutez des langues avec + Langue dans la configuration des alarmes et écrivez le message dans chaque colonne. Une IHM montre le message de sa propre langue, sinon le message lui-même : la page web la langue du navigateur (ou ?lang=de dans l’adresse), procerion-visu --language de (ou PROCERION_LANGUAGE), l’aperçu Visu la langue de Studio. Exporter les textes… et Importer les textes… transmettent les messages en CSV (Name;Message;de;fr …) à un traducteur et retour.
- Historique des alarmes sur l’automate : le runtime Procerion (v0.43.0 ou plus récent) conserve ce qui arrive aux alarmes de la configuration des alarmes (apparue, disparue, acquittée) dans un fichier sur l’automate, même quand personne n’est connecté ; les 1000 derniers événements sont gardés. Historique sur l’automate dans la configuration des alarmes l’affiche du plus récent au plus ancien, avec un filtre et Exporter CSV…. Une alarme qui va et vient très souvent donne au plus 120 événements par minute ; le reste est compté dans un seul événement « Omis ».
- Effacer et exporter : Exporter CSV… dans Historique sur l’automate enregistre tout ce que l’automate conserve (il attend que tout soit lu). Effacer sur l’automate… supprime l’historique après confirmation (runtime Procerion v0.44.0 ou plus récent) ; un événement indique qui l’a effacé et quand, et les alarmes actives restent. La passerelle IHM ne peut pas effacer.
- Marques dans les enregistrements : avec le runtime Procerion v0.45.0 ou plus récent, le runtime marque lui-même les alarmes de la configuration des alarmes dans Scope et la boîte noire, et une alarme qui apparaît enregistre la boîte noire si « Sauvegarder quand une alarme survient » est choisi, même sans IHM. La passerelle et l’aperçu ne marquent alors que les alarmes propres à l’IHM. Voir [[SCOPE]].
- Historique dans l’IHM : une liste d’alarmes avec les alarmes de l’automate reçoit le bouton History à côté d’Acknowledge sur la page web et dans procerion-visu (via procerion-hmi-gateway 0.999.199 ou plus récent). Elle montre l’historique des alarmes de la liste, les plus récentes d’abord, avec la date et l’heure du panneau, et les nouveaux événements arrivent d’eux-mêmes ; appuyez de nouveau sur History pour les alarmes actuelles. Le message s’affiche dans la langue du panneau. L’aperçu Visu de Studio a le même bouton avec les données réelles, quand le runtime connecté tient un historique.

## Connexion opérateur

Cochez Les opérateurs se connectent pour écrire sous Connexion opérateur dans l’onglet Visu du ruban (le cadenas) pour que seuls les opérateurs connectés puissent écrire et acquitter sur les panneaux. Ils se connectent avec Log in sur le panneau (page web et procerion-visu) comme utilisateur du runtime (Utilisateurs et rôles) et reçoivent son rôle.

- Le rôle choisi s’applique à chaque écriture ; un bouton, une valeur ou une ligne d’une liste de paramètres peut avoir le sien sous Rôle, par exemple ingénieur pour une réinitialisation.
- Déconnecter après : l’opérateur est déconnecté après cette durée sans écriture ni acquittement (0 : jusqu’à Log out).
- La passerelle vérifie chaque écriture et note qui l’a faite dans le journal ; cinq connexions erronées font attendre le panneau 30 s.
- Qui voit chaque page : une page peut être réservée à un rôle, par exemple une page de service pour les ingénieurs. La passerelle n’envoie ses valeurs qu’aux panneaux connectés avec ce rôle ou plus, et le panneau affiche un cadenas à la place de la page jusque-là.
- Les opérateurs peuvent se connecter avec un code PIN : le panneau propose un clavier. Un administrateur donne à chaque utilisateur un code PIN de 4 à 8 chiffres sous Utilisateurs et rôles (runtime v0.76.0 ou plus récent) ; deux utilisateurs ne peuvent pas avoir le même.
- Un toucher sur le panneau maintient la connexion, de sorte qu’un opérateur qui ne fait que regarder n’est pas déconnecté.
- Dans l’aperçu, Aperçu en tant que affiche les pages et laisse passer les écritures qu’une connexion avec ce rôle aurait.
- Nécessite procerion-hmi-gateway 0.999.273 et, sur l’automate, Procerion Runtime v0.75.0 ou plus récent. Les rôles par page, les codes PIN et l’activité nécessitent 0.999.274 et v0.76.0. Le jeton d’accès reste nécessaire.

## OPC UA sur l’automate

D’autres systèmes (SCADA, GTB, UaExpert) peuvent lire le programme de l’automate par OPC UA. Cochez Exécuter le serveur OPC UA sur l’automate dans la carte OPC UA sur l’automate sous Connexion runtime et envoyez ; le runtime Procerion (v0.73.0 ou plus récent, TLS sur le port de contrôle) démarre le serveur à côté de lui.

- Les clients se connectent à `opc.tcp://plc:4840` en Basic256Sha256 (signer et chiffrer). Les variables du programme sont sous le dossier PLC, un dossier par partie du chemin.
- Un nouveau client est refusé jusqu’à ce qu’un administrateur approuve son certificat dans la carte Certificats, où il figure parmi les refusés.
- Les clients se connectent avec le nom et le mot de passe d’un utilisateur du runtime (Utilisateurs et rôles) et reçoivent le rôle de cet utilisateur. L’écriture demande Les clients peuvent écrire dans le programme, le rôle opérateur ou plus, et une variable que la configuration des symboles autorise en écriture (toutes sans configuration). Le runtime journalise chaque écriture.
- Les clients sans nom d’utilisateur ne peuvent lire que si c’est coché. Le point de terminaison sans chiffrement est réservé à un réseau fermé : le serveur n’y accepte que des lecteurs anonymes.

## Le bord de vie

Le bord autour de l'IHM montre que le programme de l'automate tourne réellement. Il respire en vert tant que le runtime signale de nouveaux cycles via la passerelle. S'il reste immobile et gris, ne vous fiez pas aux valeurs. Cela arrive quand le programme est arrêté, la connexion coupée, la passerelle figée ou le runtime absent. La raison s'affiche dans la barre d'état de procerion-visu et en info-bulle sur le bord dans le navigateur. Nécessite la passerelle 0.999.248 et Procerion Runtime v0.64.0 ou plus récent. Avec le mouvement réduit (réglage du navigateur, ou `PROCERION_REDUCED_MOTION=1` pour procerion-visu), le bord reste vert fixe au lieu de respirer.

## Remarques

- **Symbol Configuration** (Ajouter un objet → Configuration des symboles … sous un automate Procerion) limite ce que la passerelle IHM sur l’automate peut lire et écrire : seulement les variables listées, et l’écriture seulement pour celles marquées « Lecture et écriture ». Studio n’est pas limité. Ce que MQTT publie doit aussi y figurer (Studio 0.999.278, runtime v0.77.0). « Ajouter les signaux de l’IHM » liste ce que l’IHM sur l’automate utilise ; la compilation s’arrête s’il manque un signal. Runtime Procerion v0.42.0 ou plus récent. Les chemins d’accès que le programme déclare avec `VAR_ACCESS` sont ajoutés à chaque compilation (`READ_WRITE` donne l’écriture).
- Exporter le design en JSON… et Exporter l’aperçu Web… se trouvent dans le menu Fichier du designer.
- Voir aussi [[WATCH]] et [[GETTING_STARTED]].
