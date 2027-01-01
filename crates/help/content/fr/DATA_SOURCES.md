---
title: Sources de données
category: studio
keys: UTC_SECONDS, FB_TIME_SERIES
---
Les sources de données permettent à l’automate de récupérer des valeurs de services web : prix de l’électricité, prévisions météo, consignes d’un système de bâtiment. L’automate récupère chaque adresse par HTTP GET, lit la réponse en JSON et écrit les valeurs choisies dans des variables du programme. Il faut le Procerion Runtime (v0.65.0 ou plus récent).

## Configuration

- Ajouter un objet → Sources de données … sur un automate. Les sources de données apparaissent dans l’arborescence du projet sous l’automate.
- Donnez à chaque source un nom, l’adresse (http:// ou https://) et la fréquence de récupération (10 s à 24 h).
- Sous Valeurs, choisissez chaque valeur avec un pointeur JSON : `/price` est le champ price, `/data/0/value` le champ value du premier élément du tableau data. Un pointeur vide prend toute la réponse.
- Choisissez la variable de destination avec «…» après un build, ou écrivez son nom. Un nom sans point est une variable du programme ; `GVL.Price` est une variable globale.
- Avec Éléments supérieur à 0, un tableau de la réponse remplit une variable tableau : l’élément i va à l’indice Premier + i, Champ choisit une valeur dans chaque élément, et Longueur dans reçoit le nombre d’éléments de la réponse. Les éléments manquants valent 0.

## Dates et variables dans l'adresse

Avec le runtime v0.93.0 ou plus récent, l'automate remplit des espaces réservés dans l'adresse à chaque récupération, seulement dans le chemin et la requête :

- `{date:YYYY-MM-DD}` : la date du jour. `YYYY`, `YY`, `MM`, `DD`, `hh`, `mm` et `ss` sont remplacés, les autres caractères restent. `{date+1:…}` est demain, `{date-1:…}` hier.
- `{Zone}` : la valeur d'une variable du programme (un nom sans point est celle du programme), lue juste avant la récupération.
- `{secret:Cle}` : un secret sur l'automate, pour un service qui veut sa clé dans la requête.
- Fuseau horaire : l'horloge de l'automate, ou un fuseau choisi pour la source (l'automate tourne souvent en UTC).
- Jours : une source peut récupérer la même adresse pour plusieurs jours de suite. Chaque `{date…}` avance d'un jour à chaque fois, et les tableaux des réponses sont réunis en un seul (Réunir à choisit le tableau ; vide est toute la réponse). Un jour suivant que le serveur n'a pas encore (HTTP 404) est omis ; Longueur dans indique combien d'éléments sont arrivés.

Prix de l'électricité d'aujourd'hui et de demain sur hvakosterstrommen.no (Norvège), un élément par heure :

```
https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json
```

avec Jours 2, le fuseau Europe centrale et `PriceArea : STRING := 'NO3';` dans le programme. « Ajouter une série de prix … » avec un tableau vide et les champs `/time_start`, `/time_end` et `/NOK_per_kWh` remplit un `FB_PRICE_SERIES` (voir Séries de prix).

## Dans le programme

Pour chaque source, Studio déclare trois variables dans le programme (le premier appelé par une tâche, ou celui que vous choisissez) :

- `Data_<Nom>_Status : INT` : 0 OK, 1 en attente de la première récupération, −1 pas de connexion, −2 le serveur a répondu par une erreur, −3 la réponse était trop grande, −4 pas du JSON, −5 une valeur manquait ou ne convenait pas, −6 un secret manque sur l’automate, −7 une variable n’a pas pu être écrite.
- `Data_<Nom>_Age : DINT` : secondes depuis la dernière récupération réussie, −1 avant. Utilisez-la pour revenir à une valeur sûre quand les données vieillissent.
- `Data_<Nom>_Fetch : BOOL` : mettez-la à TRUE pour récupérer maintenant ; le runtime la remet à FALSE.

Une récupération échouée garde les anciennes valeurs. Le runtime récupère dans un thread à part, jamais dans un cycle, donc un serveur lent ne retarde jamais le programme.

```
IF Data_Prices_Status <> 0 OR Data_Prices_Age > 7200 THEN
    Price := 1.0; (* pas de prix récent : supposer une heure chère *)
END_IF
```

## Brokers MQTT

Avec le runtime v0.66.0 ou plus récent, l'automate peut aussi prendre des valeurs d'un broker MQTT (MQTT 3.1.1), par exemple de capteurs, d'un autre système ou d'un serveur domotique.

- Sous Brokers MQTT, ajoutez un broker avec son adresse : `mqtt://broker:1883`, ou `mqtts://broker:8883` avec TLS. Le nom d'utilisateur et le nom d'un secret pour le mot de passe sont facultatifs ; le mot de passe est enregistré comme secret sur l'automate, jamais dans le projet.
- Ajoutez les topics auxquels s'abonner. `+` représente un niveau du topic et `#` (en dernier) le reste : `installation/+/temperature`, `installation/#`. Avec QoS 1, le broker envoie chaque message jusqu'à ce que l'automate l'ait pris.
- Chaque topic a ses valeurs, choisies avec des pointeurs JSON comme ci-dessus. Un message qui n'est pas du JSON est pris comme texte : avec un pointeur vide, il remplit une STRING, ou un nombre ou TRUE/FALSE écrit en texte.
- L'automate reste connecté, se réabonne après chaque nouvelle connexion et réessaie après 1 s, puis jusqu'à 30 s quand le broker est absent.

Pour chaque broker, Studio déclare `Mqtt_<Nom>_Status : INT` (0 connecté et abonné, −1 pas de connexion, −8 le broker a refusé la connexion ou un topic, les autres codes comme pour les sources web) et `Mqtt_<Nom>_Age : DINT` (secondes depuis le dernier message, −1 avant). «Âge dans» sur un topic donne à un DINT de votre choix les secondes depuis le dernier message de ce topic. Les valeurs du dernier bon message restent quand la connexion est perdue.

### Publication

Avec le runtime v0.67.0 ou plus récent, un broker peut aussi publier des variables du programme. Sous Publier, donnez à chacune un topic sans joker et la variable. L'automate publie la valeur en texte (un nombre, `true`/`false` ou la STRING elle-même) quand elle change, au plus une fois par «Au plus toutes les», et à nouveau après «À nouveau toutes les» quand ce n'est pas 0. Après chaque nouvelle connexion, chaque valeur est publiée une fois. «Conserver (retain)» fait garder au broker la dernière valeur pour ceux qui s'abonnent plus tard. Un topic d'état reçoit `online` (conservé) tant que l'automate est connecté, et le broker y met `offline` quand la connexion est perdue. Un broker peut seulement publier, sans topic auquel s'abonner. Quand l'automate a une configuration des symboles, MQTT ne peut publier que les variables qu'elle liste (la lecture suffit) : la compilation s'arrête tant qu'elles n'y sont pas (« Ajouter ce que MQTT publie »), et le runtime v0.77.0 ou plus récent refuse un paquet qui en publie d'autres.

## Home Assistant

**Ajouter un objet → Extension sur l'automate … → Home Assistant** configure Home Assistant dans sa
propre fenêtre (la ligne « Home Assistant » sous l'automate la rouvre). Mettez l'adresse du broker MQTT
qu'utilise Home Assistant (souvent le module Mosquitto). Ce que vous changez dans la fenêtre entre tout
de suite dans le projet ; les entités apparaissent d'elles-mêmes sous l'intégration MQTT, comme un
appareil, après le prochain chargement. **Retirer Home Assistant de cet automate …** dans la fenêtre le
retire du projet.

**Chercher sur le réseau** (et une nouvelle configuration d'elle-même) interroge le réseau local par
DNS multicast, comme on trouve une imprimante : un broker qui s'annonce, et Home Assistant, dont la
machine est proposée quand un broker y répond sur le port 1883 (le module Mosquitto ne s'annonce pas).
**Utiliser** prend l'adresse IP, car l'automate ne trouve pas toujours les noms `.local` ; donnez une
adresse fixe à cette machine dans le routeur. La recherche ne traverse pas les routeurs.

Cliquez avec le bouton droit sur une variable dans l'éditeur ST, le panneau des symboles ou Watch et
choisissez **Afficher dans Home Assistant** : la fenêtre s'ouvre avec la variable comme nouvelle
entité (nommée d'après son commentaire), ou montre l'entité qui l'a déjà.

- **+ Depuis le programme …** propose après une compilation une entité pour chaque variable propre
  du programme et chaque variable globale ; **Ajouter les …** les prend toutes. Le commentaire donne
  le nom et l'unité : `Temp : REAL; (* Séjour [°C] *)` devient le capteur « Séjour » en °C avec la
  classe temperature.
- **Genre** : capteur et capteur binaire ne font qu'afficher ; interrupteur, nombre, liste de choix et
  bouton se règlent depuis Home Assistant. Un bouton écrit TRUE ; le programme le remet à FALSE.
- **+ Thermostat** est une pièce : sa température, la consigne que Home Assistant règle (entre min et
  max), et éventuellement le chauffage et marche/arrêt.
- Ce que Home Assistant règle est vérifié par rapport au type et aux limites avant que le programme
  le reçoive ; chaque commande est une ligne du journal de l'automate.
- Le topic d'état est la disponibilité de l'appareil : quand l'automate est absent, les entités sont
  *indisponibles*.
- Avec une configuration de symboles, ce que Home Assistant affiche doit être lisible et ce qu'il
  règle modifiable.
- Home Assistant est une extension qui tourne sur l'automate à côté du runtime (runtime v0.79.0
  ou plus récent). Studio l'installe sur l'automate au téléversement, la première fois et quand son
  paquet est plus récent.

## Apple Maison

**Ajouter un objet → Extension sur l'automate … → Apple Maison** fait de l'automate un pont HomeKit,
configuré dans sa propre fenêtre (la ligne de l'arbre sous l'automate la rouvre). Après le prochain
téléversement, l'app Maison d'un iPhone, iPad ou Mac sur le même réseau trouve le pont d'elle-même :
**+ → Ajouter un accessoire → Plus d'options …**, choisissez le pont et saisissez le **code de
configuration** affiché dans la fenêtre. L'app Maison indique que l'accessoire n'est pas certifié
(le pont ne fait pas partie du programme MFi d'Apple) ; ajoutez-le quand même.

- **Type** : un interrupteur, une prise, une lumière (avec luminosité) ou un ventilateur se règle
  depuis l'app Maison ; un capteur de température, d'humidité, de luminosité, de contact, de
  mouvement ou de fuite ne fait qu'afficher. **+ Thermostat** est une pièce : sa température, la
  consigne que règle l'app Maison (dans la plage), et éventuellement le chauffage et marche/arrêt.
  Un store a sa position et la position souhaitée.
- **+ Depuis le programme …** et **Afficher dans Apple Maison** sur une variable fonctionnent comme
  pour Home Assistant : un BOOL devient un interrupteur, un nombre un capteur dont l'unité du
  commentaire donne le type (`[°C]`, `[%]`, `[lx]`).
- Ce que règle l'app Maison est vérifié contre le type et la plage avant que le programme le
  reçoive. L'**id** nomme l'accessoire dans l'app Maison ; gardez-le, sinon l'accessoire revient
  comme un nouveau.
- **Nouveau code** donne un nouveau code pour jumeler à nouveau ; une app Maison jumelée continue de
  fonctionner. **Oublier tous les jumelages …** fait oublier à l'automate toutes les apps Maison au
  prochain téléversement.
- Le pont écoute sur le port 51826 (TCP) et s'annonce par DNS multicast (UDP 5353) ; un pare-feu sur
  l'automate doit laisser passer les deux. Il ne traverse pas les routeurs.
- Avec une configuration de symboles, ce que l'app Maison affiche doit être lisible et ce qu'elle
  règle modifiable.
- Apple Maison est une extension qui tourne sur l'automate à côté du runtime (runtime v0.79.0 ou
  plus récent).

## Bornes de recharge (OCPP)

**Ajouter un objet → Extension sur l'automate … → Système central OCPP** fait de l'automate un
système central OCPP 1.6 pour bornes de recharge, configuré dans sa propre fenêtre. Chaque borne a
un **identifiant** (celui du point de charge avec lequel elle se présente) et des variables dans le
programme : ce que le programme règle (la **limite de courant** en A, **Démarrer** et **Arrêter**
sur front montant) et ce que la borne fournit (connectée, état, véhicule branché, en charge,
puissance, compteur, session, courant, tension, transaction, badge, code d'erreur, limite
acceptée). **Noms standard** les nomme `Ev1_LimitA`, `Ev1_Status` …, et **Copier les
déclarations** les donne en ST à coller dans le programme.

- Dans les réglages OCPP de la borne (pour une Vestel EVC04 dans sa configuration web), l'adresse
  du système central est `ws://<adresse IP de l'automate>:8887/ocpp`, et l'identifiant du point de
  charge celui de la configuration ; certaines bornes veulent l'identifiant à la fin de l'adresse.
- La limite part vers la borne comme profil de charge en ampères quand elle change et après chaque
  connexion ; sous 6 A elle vaut 0, une pause. **État** vaut 0 libre, 1 en préparation, 2 en charge,
  3 suspendu par la borne, 4 suspendu par le véhicule, 5 en fin, 7 indisponible, 8 en défaut, et −1
  quand la borne n'est pas connectée.
- **Qui peut charger** : tout badge et toute app, ou seulement les badges de la liste ; un
  démarrage depuis le programme est toujours permis.
- Un mot de passe (profil de sécurité OCPP 1) est un secret sur l'automate : indiquez son nom dans
  la configuration et enregistrez-le sous **Secrets sur l'automate** ; le même mot de passe va dans
  la borne. Sans mot de passe, toute personne sur le réseau qui connaît l'identifiant d'une borne
  peut se faire passer pour elle.
- Le système central écoute sur le port 8887 (TCP) sans TLS ; gardez les bornes sur un réseau à
  part. Avec une configuration des symboles, la limite, Démarrer et Arrêter doivent être lisibles et
  le reste inscriptible.
- OCPP est une extension qui tourne sur l'automate à côté du runtime (runtime v0.79.0 ou plus
  récent). Le partage de puissance entre plusieurs bornes et la maison se fait dans le programme,
  par exemple avec `FB_EV_POWER_ALLOCATION` de la bibliothèque Energy EV.

## Séries : prévisions, mesures et prix

Avec le runtime v0.68.0 ou plus récent, une heure dans la réponse, comme `2026-12-09T13:00:00+01:00` ou `2026-12-09T12:00:00Z`, devient des secondes depuis 1970-01-01 en UTC quand la variable est d'un type entier (LINT ou DINT) ; un temps Unix a déjà cette forme. `UTC_SECONDS()` donne l'horloge de l'automate sous la même forme, en LINT. Une heure sans décalage est prise en UTC. Avec le runtime v0.94.0 ou plus récent, null dans un REAL ou LREAL, ou un champ absent d'un élément de tableau qui va dans un REAL ou LREAL, est NaN : aucune valeur. Pour les autres types, la récupération s'arrête, comme avant.

«Ajouter une série …» sous les valeurs d'une source web ou d'un sujet MQTT remplit un bloc à partir d'un tableau de la réponse :

- **Série temporelle** : `FB_TIME_SERIES` de la bibliothèque Data Series, jusqu'à 192 points avec une heure et une valeur, pour la météo, le pollen, le niveau de la mer et d'autres prévisions ou mesures. Les heures et les valeurs viennent d'un tableau d'objets (le même tableau deux fois avec un champ chacun, comme `/properties/timeseries` de MET Norvège avec `/time` et `/data/instant/details/air_temperature`) ou de deux tableaux parallèles (`/hourly/time` et `/hourly/temperature_2m` d'Open-Meteo, champs vides). Le bloc donne `Value` maintenant et `ValueAhead` à Now + Ahead (maintenue, ou en ligne droite avec Interpolate), et `Minimum`, `Maximum`, `Mean` et `Sum` sur Window à partir de maintenant. Les points sans valeur sont ignorés (`HasValue`, `Samples`).
- **Périodes de prix** : `FB_PRICE_SERIES` de la bibliothèque Energy Prices, jusqu'à 192 périodes avec début, fin et prix, et `FB_PRICE_OPTIMIZER` pour charger dans les périodes les moins chères avant une échéance.

Les deux blocs vérifient chaque nouvelle série et gardent la dernière approuvée quand une nouvelle est fausse ; `Valid` n'est TRUE que tant que la série couvre Now, si bien qu'une ancienne prévision ne passe jamais pour une nouvelle.

```
Now := UTC_SECONDS();
Temperature(Now := Now, Interpolate := TRUE, Window := T#12h);
Frost := Temperature.Samples > 0 AND Temperature.Minimum < 0.0;
Prices(Now := Now);
Charging(Series := Prices, Now := Now, EnergyNeeded := 20.0, Power := 11.0, ChargeBelow := 0.0);
```

### Exemples prêts

«À partir d'un exemple …» à côté de «+ Source» crée toute la source, ajoute la bibliothèque, et déclare et appelle les blocs dans le programme choisi en haut (avec des noms propres quand les noms sont pris) :

| Exemple | Blocs | Service |
| --- | --- | --- |
| Prévisions météo (MET Norvège) | WeatherTemperature, WeatherWind, WeatherPressure, WeatherRain | api.met.no, neuf jours, pour Latitude et Longitude |
| Prévisions météo (Open-Meteo) | les mêmes | api.open-meteo.com, trois jours |
| Prévisions de pollen (Open-Meteo, Europe) | PollenBirch, PollenGrass, PollenAlder, PollenMugwort | air-quality-api.open-meteo.com |
| Niveau de la mer et marée (Open-Meteo) | SeaLevel | marine-api.open-meteo.com ; valeurs de modèle, pas pour la navigation |
| Prix de l'électricité (hvakosterstrommen.no) | Prices | deux jours, pour PriceArea |

Vérifiez les conditions de chaque service. MET Norvège veut savoir qui demande : le runtime envoie le User-Agent procerion-runtime avec sa version, et l'exemple récupère toutes les 30 minutes. Open-Meteo est gratuit pour un usage non commercial. Les tables de marée officielles norvégiennes (Kartverket) sont en XML, que les sources de données ne lisent pas.

Le modèle **Recharge de VE avec les prix de l'électricité** associe les prix à un plan de charge et une borne OCPP (voir `templates/15-ev-charging/README.md`).

## Secrets

- Une clé d’API ne figure jamais dans le fichier projet. Donnez à l’en-tête (par exemple `Authorization`) le type Secret sur l’automate, le nom du secret et un préfixe comme `Bearer `.
- Connectez-vous à l’automate et enregistrez le secret sous Secrets sur l’automate. Le runtime le conserve dans un fichier que lui seul peut lire ; Studio peut définir et supprimer un secret mais jamais le relire, et sa valeur n’est jamais journalisée.

## Tester

- Récupérer maintenant depuis Studio récupère l’adresse depuis votre PC et montre les valeurs que l’automate écrirait, avant tout téléversement. Un secret saisi pour le test sert une fois et n’est pas conservé.
- Une fois connecté, Sur l’automate montre l’état de chaque source, la dernière récupération réussie, le statut HTTP et le nombre de récupérations.

L’automate a besoin d’une route vers Internet et d’un serveur DNS pour les adresses avec des noms. Les redirections ne sont pas suivies : utilisez l’adresse indiquée par le serveur.
