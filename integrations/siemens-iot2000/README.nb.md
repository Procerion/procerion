# Siemens IOT2000

English: [README.md](README.md).

Foreslått pakke-ID: `org.procerion.siemens-iot2000`. Status: planlagt, ingen driverkode.
Brukeren oppgir førstegenerasjons IOT2000. Dette er ikke tilstrekkelig til å velge eksakt variant. Fortsatt uavklart: IOT2020 eller IOT2040, maskinvarerevisjon, CPU-arkitektur,
OS/image og installerte tjenester. Siemens omtaler disse som tidligere modeller;
IOT2050-data skal ikke brukes som profil for labens enhet.

Integrasjonen skal beskrive en gateway/vertsmaskin og en separat valgt runtime.
Siemens-merket gir ikke automatisk støtte for S7, TIA-programmer eller en bestemt
PLC-runtime. Procerions soft-PLC eller OpenPLC kan undersøkes som et eget arbeidsspor
når toolchain, OS, ressursbruk og I/O er kjent.

GUI-behov: vertsidentitet, OS/arkitektur, endepunkt for valgt tjeneste, runtime-
identitet og eventuelle I/O-utvidelser. Host-diagnostikk og PLC-operasjoner skal
ha ulike capabilities. SSH-terminal blir ikke en skjult deploy-mekanisme.

Første labmål er inventar og dokumentert tjenestetilkobling. Ingen ny runtime,
pakke eller OS-oppdatering installeres som følge av denne kartleggingen.

Se [protokoller](PROTOKOLLER.md).
