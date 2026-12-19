# SAIA Burgess PCD1.M2160

English: [README.md](README.md).

Foreslått pakke-ID: `org.procerion.saia-pcd1`. Status: planlagt, ingen driverkode.
Den konkrete labenheten er **PCD1.M2160**, med **FW 1.16.52**, **HW F** og
Booter **1.16.14 1222**, oppgitt av brukeren 31. oktober 2026.
Se [registrert labidentitet](IDENTITET.md). Transport, adressering og tilgjengelige
protokollfunksjoner må fortsatt bekreftes. Pakke-ID og mappe beholdes.

Første adaptermål er identitet/status og lesing av et avtalt PCD-medium eller
symbol. S-Bus er kandidat der den aktuelle enheten støtter riktig variant.
Andre protokoller må bekreftes separat. Generell IEC ST/FBD-deploy til en PCD1
antas ikke ut fra at PG5 kan programmere den.

## GUI-behov og laboppgaver

- Tilkoblingsprofil med modell, transport, stasjons-/endepunktadressering og timeout.
- Symbol-/medievisning med adresse, datatype og kvalitet; vis råverdi og skalering separat.
- Enhetsstatus, firmware, I/O-oversikt og tydelig manglende støtte for deploy/debug.
- Sammenlign et kjent punkt med eksisterende PG5-prosjekt/engineering-visning.
- Test brudd/gjenoppretting før noen skrivefunksjon bygges.

PCD1-profilen skal ha egne testbevis, selv om transportkode deles med PCD2.M5.
Ingen capabilities aktiveres av at denne mappen finnes.

Se [protokoller](PROTOKOLLER.md).

