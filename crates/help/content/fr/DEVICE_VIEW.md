---
title: Vue des appareils et affectation des E/S
category: studio
keys:
---
La vue des appareils montre l’automate et ses coupleurs tels qu’ils sont reliés, avec les modules dans un rack et un aperçu de chaque voie et de chaque adresse. C’est là que vous affectez les E/S, en saisissant un nom de variable et en choisissant un type.

## Ouvrir

- Sous l’appareil dans l’arborescence du projet, Vue des appareils ouvre le réseau : l’automate en haut, les coupleurs en dessous. Cliquez sur une boîte, ou sur une station dans l’arborescence, pour l’ouvrir.
- Les stations sont l’automate avec ses propres modules K-bus et chaque coupleur WAGO 750-362. + Coupleur 750-362 en ajoute un.

## Modules

- Ajouter un module, Retirer le module et les flèches construisent la liste des modules dans le même ordre que sur le rail. Ctrl+Z annule.
- Lire depuis le coupleur lit la liste des modules que le coupleur annonce et montre les écarts par emplacement. Utiliser la liste de modules du coupleur reprend cette liste dans le projet.
- Un Weidmüller UR20-FBC-MOD-TCP place ses modules dans l'ordre des emplacements, octet par octet, un module de deux octets ou plus sur un registre entier. Le coupleur annonce l'ID de chaque module et l'emplacement de ses données : Lire depuis le coupleur montre donc aussi une adresse qui diffère de celle de Studio.
- Sur la station de l’automate, Lire depuis l'appareil et Utiliser la liste de modules de l'appareil font de même avec la table K-bus lue par le runtime. Il faut une connexion au runtime.

## Affecter les voies

- L’aperçu de l’appareil a une ligne par voie avec une adresse fixe. Saisissez un nom de variable et choisissez un type : BOOL pour les voies numériques, INT, UINT, WORD ou REAL (mis à l'échelle) pour les voies analogiques, une zone d’octets ou Bloc pour les modules complexes.
- Remplir les noms par défaut donne aux lignes vides des noms comme S1_DI1.
- Choisissez une cible sous Insérer dans (Main, une GVL ou une nouvelle GVL) et appuyez sur Insérer. Les déclarations y sont placées ; la mise à l’échelle et les appels de blocs vont toujours dans Main.
- Insérer comme structure crée un type de données avec un membre par voie pour le module sélectionné.
- Les lignes qui ont déjà une variable affichent son nom et l’endroit où elle est déclarée.

## Appareils de terrain via Modbus

- Une pompe à chaleur, une centrale de traitement d'air ou un compteur s'ajoute comme appareil de terrain : choisissez-le dans le catalogue sous + Appareil …, ou choisissez Générique → Appareil Modbus TCP (liste de registres propre).
- Un appareil sur une ligne série (RS-485) s'ajoute avec Générique → Appareil Modbus RTU. Choisissez le port de l'automate (/dev/ttyO0 sur un PFC200, RS-485 se choisit dans le WBM), l'unit, le débit, la parité et les bits d'arrêt. Les appareils d'un même port partagent la ligne et doivent avoir les mêmes réglages, mais chacun son unit.
- Importer la liste de registres (CSV) … lit la liste du fabricant. La première ligne nomme les colonnes ; le nom et l'adresse sont requis, la fonction (holding, input, coil, discrete), le format (int16, uint16, int32, uint32, float32), l'échelle, l'unité et la direction (R, W, R/W) sont lus s'ils existent. Les adresses Modicon comme 40001 sont comprises, et Les adresses commencent à 1 sert aux listes qui comptent à partir de 1.
- Les points reçoivent des adresses fixes dans la zone de l'appareil et apparaissent comme lignes de l'aperçu. Un point R/W devient une entrée et une sortie.
- Le runtime lit les entrées à chaque cycle et n'écrit une sortie que lorsque sa valeur change. À l'arrêt, l'appareil garde la dernière valeur.
- Exporter en CSV … et Exporter vers le catalogue d'appareils … réécrivent la liste ; le second donne les tables dont un appareil du catalogue a besoin.

## Appareils BACnet/IP

- Un régulateur d'ambiance, une centrale de traitement d'air ou un compteur en BACnet/IP s'ajoute avec Générique → Appareil BACnet/IP (liste d'objets propre). Saisissez l'adresse IP (avec :port si l'appareil n'utilise pas 47808).
- Importer la liste d'objets (EDE) … lit le fichier EDE du fabricant ou de l'intégrateur. Si le fichier contient plusieurs appareils, saisissez d'abord l'instance de l'appareil sous Appareil BACnet. Les entrées sont lues ; les sorties et les valeurs modifiables deviennent une entrée et une sortie. Les plannings, calendriers et journaux de tendances sont omis.
- Sous Appareil BACnet, on choisit la priorité d'écriture (16 la plus basse, par défaut ; 8 correspond à l'opérateur manuel), ce qui se passe à l'arrêt du programme (garder la dernière valeur ou libérer la priorité), ainsi que le réseau et la MAC d'un appareil derrière un routeur BACnet.
- Valeurs sur changement (COV) sous Appareil BACnet permet à l'appareil d'envoyer la valeur présente et les indicateurs d'état lorsqu'ils changent, au lieu d'une lecture par le runtime à chaque cycle (runtime v0.56.0). L'abonnement est renouvelé à mi-vie, tous les objets sont malgré tout lus toutes les 10 secondes, et un objet sans abonnement est lu comme avant (l'état l'indique). Ajouter les indicateurs d'état crée un point BYTE « …_Status » par objet : en alarme %X0, défaut %X1, forcé %X2, hors service %X3. Un objet en défaut ou hors service rend l'appareil rouge dans l'état.
- Rechercher sur le réseau (Who-Is) ou Interroger l'appareil (Who-Is) permet au runtime de trouver les appareils depuis l'automate et d'afficher instance, nom, fabricant et modèle ; Appliquer reprend l'adresse et l'instance. La colonne Catalogue d'appareils indique quel appareil du catalogue a répondu (ID fabricant et nom de modèle) ; pour un appareil générique, Prendre les points reprend la liste d'objets du catalogue, et pour un appareil du catalogue, la colonne signale quand l'appareil qui a répondu n'est pas celui du projet.
- Le runtime lit les valeurs avec ReadPropertyMultiple à chaque cycle (1 s par défaut) et écrit une sortie avec WriteProperty lorsque sa valeur change. Nécessite le runtime v0.55.0 ou plus récent.

## Appareils EtherNet/IP

- Un adaptateur, un variateur ou un îlot de distribution EtherNet/IP s'ajoute avec Générique → Appareil EtherNet/IP (assemblies propres). Saisissez l'adresse IP (avec :port si l'adaptateur n'utilise pas 44818).
- Saisissez l'instance et la taille des assemblies d'entrée, de sortie et de configuration indiquées dans le manuel ou le fichier EDS de l'appareil. L'assembly d'entrée devient la ligne In (ARRAY OF BYTE à partir de %IB dans la zone d'adresses), l'assembly de sortie la ligne Out (à partir de %QB). Une taille de sortie de 0 donne une connexion en entrée seule ; l'instance est alors l'instance heartbeat de l'adaptateur.
- Le RPI indique la fréquence d'envoi des données dans les deux sens (10 ms par défaut). La connexion est considérée comme perdue après RPI × (4 << multiplicateur) sans données, et le runtime la rouvre au bout d'une seconde. L'en-tête run/idle des sorties indique RUN pendant que le programme tourne et IDLE sinon.
- Importer un fichier EDS … lit le fichier EDS du fabricant et liste les connexions d'E/S (Exclusive Owner, Input Only, Listen Only …) avec assemblies, tailles, configuration et RPI. Appliquer remplit les réglages, avec le produit du fichier comme clé électronique (désactivable). Une connexion que le runtime ne peut pas ouvrir (multicast seulement, par exemple) est signalée. Si le fichier n'indique pas la taille (appareils modulaires), saisissez-la ensuite. Exporter vers le catalogue d'appareils … écrit l'identité et la connexion pour procerion-devices.
- Clé électronique permet à l'adaptateur de refuser la connexion si l'ID fabricant, le type d'appareil, le code produit ou la révision ne correspondent pas.
- Rechercher sur le réseau (ListIdentity) ou Interroger l'adaptateur (ListIdentity) permet au runtime de trouver les adaptateurs depuis l'automate ; Appliquer reprend l'adresse, Clé reprend aussi l'identité comme clé électronique. La colonne Catalogue d'appareils indique si l'adaptateur qui a répondu est l'appareil du catalogue du projet, ou de quel appareil du catalogue il s'agit ; Utiliser l'appareil du catalogue en fait un appareil générique (connexion et clé du catalogue, annulable). Un adaptateur du catalogue sous + Appareil … arrive avec la connexion du catalogue.
- Le runtime ouvre une connexion de classe 1 (Forward_Open) et échange les données via UDP 2222. Un assembly peut avoir au plus 505 octets. Nécessite le runtime v0.57.0 ou plus récent.

## Borniers EtherCAT derrière un EK1100

- Les borniers EL derrière un EK1100 sont des esclaves EtherCAT à part entière. Ajoutez-les comme modules de la station EK1100. Le catalogue d’appareils a leur identité et leur image process en octets bruts ; leurs entrées PDO typées viennent du fichier ESI du fabricant, que vous importez (ci-dessous).
- Chaque entrée PDO devient une ligne : un bit un BOOL (%IX), un champ de plusieurs bits un BOOL par bit, un mot sur une adresse de mot entière %IW avec le type du fichier (INT pour les valeurs analogiques). Chaque bornier commence au multiple suivant de son mot le plus large, pour que les adresses soient entières ; le pilote place les données de la même façon.
- Importer un fichier ESI … sur un coupleur EtherCAT lit le fichier XML du fabricant et liste ses appareils avec leurs octets d’entrée et de sortie et si le catalogue les a. Ajouter aux appareils propres enregistre ceux choisis comme appareils propres (ci-dessous), avec leurs entrées PDO ; Enregistrer dans le dossier du catalogue … les écrit comme fichiers d’appareil ailleurs.
- Le runtime vérifie que les borniers sont dans l'ordre du projet, avec le même code produit et la même quantité de données, avant de mettre la ligne en service. Un EK1100 avec borniers doit pour l'instant être seul sur sa ligne EtherCAT, et sa zone d'adresses doit commencer sur un multiple de 8. Nécessite le runtime v0.62.0 ou plus récent (pilote EtherCAT 0.2.0).

## Appareils propres à partir des fichiers des fabricants

- Le catalogue d’appareils que Studio récupère ne contient que ses propres données : ce que disent les manuels des fabricants et ce que les appareils signalent eux-mêmes. Ce qui ne figure que dans le fichier de description d’un fabricant vient du fichier que vous importez ; Studio l’enregistre comme appareil propre dans Documents/Procerion/Devices (ou le dossier de PROCERION_DEVICES), superposé au catalogue.
- PROFINET : Catalogue de modules → Importer un fichier GSDML … lit le fichier GSDML téléchargé chez le fabricant. Choisissez le point d’accès (le coupleur et son micrologiciel) puis Ajouter aux appareils propres. Un WAGO 750-375 obtient alors ses modules, sous-modules et paramètres ; avant cela, il est reconnu lors d’un scan mais ne peut pas être planifié.
- EtherCAT : Importer un fichier ESI … sur un coupleur EtherCAT, puis Ajouter aux appareils propres (ci-dessus).
- Le catalogue de modules indique combien d’appareils propres il y a, les fichiers inutilisables avec leur raison, Afficher le dossier et Relire. Un appareil propre remplace l’appareil du catalogue de même article ; supprimez son fichier pour revenir en arrière.

## Importation d'une étude électrique

- Projet → Importer une étude électrique… place les cartes d'E/S, les voies, les noms de signaux et les textes de fonction d'une étude électrique sur l'automate sélectionné. Un projet OpenECraft (.oec) nécessite le paquet OpenECraft et OpenECraft lui-même sur cet ordinateur ; le projet est seulement lu.
- Gardez le dessin et le projet d'automate dans le même dossier de projet, par exemple plc/ à côté ou à l'intérieur du dossier du projet OpenECraft. Studio trouve alors le dessin lui-même : dans le dossier du projet, ses sous-dossiers, le dossier au-dessus et les dossiers voisins. S'il y en a plusieurs, vous choisissez. Choisir un autre fichier… prend un fichier ailleurs.
- Le projet retient le fichier par un chemin relatif : tout le dossier peut être déplacé ou partagé. Tant que Studio est au premier plan, il suit le fichier. Étude électrique sous l'appareil dans l'arborescence indique « modifié » quand les cartes, voies ou textes diffèrent du dernier import. Cliquez sur la ligne pour voir les changements.
- Pour que les modifications soient reprises d'elles-mêmes, faites un clic droit sur la ligne et choisissez Reprendre les modifications à l'enregistrement de l'étude. Studio suit alors le dessin même pendant que vous travaillez dans l'autre fenêtre. Si une décision est nécessaire, par exemple pour une voie disparue, la fenêtre d'import s'ouvre. Cliquez sur la ligne pour voir la dernière reprise et l'annuler. Seul le projet change ; le téléversement vers l'automate reste toujours une étape à part.
- OpenECraft laisse tranquille un sous-dossier inconnu lors de l'enregistrement, mais ne l'emporte pas quand il copie ou archive le projet. Copiez tout le dossier si le projet d'automate doit suivre.
- La fenêtre montre les changements avant toute modification : le module que devient chaque carte, les nouvelles variables avec leur nom et les variables qui suivent leur module. Choisissez vous-même le module quand Studio ne connaît pas la référence, décochez ce que vous ne voulez pas et choisissez la liste des nouvelles variables.
- L'étude possède les cartes, les voies et les textes de fonction ; le programme possède le nom d'une variable dès qu'elle existe. Les adresses sont celles de Studio, calculées d'après l'ordre des modules, et peuvent différer de celles du dessin.
- Le projet retient ce que chaque voie est devenue : l'importation suivante de la même étude ne montre que les changements. Une carte absente de l'étude garde son module et ses variables jusqu'à ce que vous en décidiez autrement. Annuler l'importation fonctionne tant que la fenêtre est ouverte.

## Schémas pour l'étude électrique

- Projet → Schémas pour l’étude électrique… écrit les réseaux FBD et Ladder et les diagrammes SFC sous forme de pages (SVG) dans le dossier diagrams à côté du fichier de projet, à chaque enregistrement. OpenECraft ou un autre outil d'étude peut les montrer dans son jeu de plans. DIAGRAM-EXPORT dans la documentation décrit les fichiers.
- Chaque schéma a un identifiant qui reste le même quand le réseau ou le programme est renommé, déplacé ou modifié. Une copie reçoit le sien. Copier l’identifiant permet de le coller dans l'autre programme.
- Choisissez A3, A4 ou ANSI B. Un schéma trop grand pour une page est coupé entre ses blocs en feuilles qui se renvoient l'une à l'autre. Les macro-étapes ont leurs propres feuilles.
- Seuls les schémas modifiés sont réécrits, l'autre programme voit donc ce qui est nouveau.
- Studio 0.999.373 et les versions antérieures ne peuvent plus ouvrir un projet une fois l'export activé.

## Appareils réglés et non programmés

- Relais de protection, variateurs et appareils similaires peuvent avoir leurs réglages dans le projet quand un paquet pour eux est installé. Réglages d'appareils → Réglages depuis un fichier dans l'arborescence lit le fichier du fabricant. WRITING-AN-EXTENSION explique comment créer un tel paquet ; le dépôt contient un exemple avec un relais fictif.
- La page montre les réglages par section, avec plage, unité et description. Recherchez dans tous les réglages, ou n'affichez que ceux qui diffèrent du défaut ou posent problème. Les équations logiques s'écrivent sous le tableau. L'extension les contrôle une demi-seconde après la fin de la saisie.
- Enregistrer comme fichier… écrit le fichier du fabricant, et Relire un fichier… reprend les valeurs d'un fichier dans le même appareil. Studio n'envoie jamais de réglages à l'appareil ; utilisez pour cela le programme du fabricant.
- Les réglages sont enregistrés dans le projet et comparés dans Versions. Ils se lisent sans l'extension.
- Une extension peut aussi proposer des modifications du projet, par exemple des constantes qui suivent les réglages d'un relais. Modifications proposées montre chaque modification avant qu'elle soit faite, et la dernière acceptée peut être annulée. Accepter ses propositions sans demander est un choix propre à cet ordinateur ; il n'écrase jamais ce que vous avez modifié depuis.

## Remarques

- Un coupleur ou un appareil de terrain se retire avec Supprimer… à côté de son nom, ou par un clic droit sur sa station dans la vue des appareils ou dans l'arborescence du projet. Studio demande d'abord. Annuler le retrait rétablit le dernier ; les variables du programme à ses adresses restent.
- Un coupleur reçoit sa propre zone d’adresses, par exemple à partir de l’octet 1000, pour que ses adresses n’entrent pas en conflit avec les modules propres de l’automate. Lui donner sa propre zone à partir de l'octet déplace un coupleur plus ancien.
- Les adresses s’appliquent à Procerion Runtime. Un appareil OpenPLC affecte les E/S déportées avec Configuration E/S (OpenPLC).
- Voir aussi [[KNX_SETUP]] et [[WATCH]].
