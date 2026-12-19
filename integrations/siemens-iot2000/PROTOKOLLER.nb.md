# IOT2000 – metoder og protokoller

English: [PROTOKOLLER.md](PROTOKOLLER.md).

Transporten bestemmes av den installerte tjenesten, ikke av produktnavnet alene.
Først dokumenteres IOT2020/IOT2040, operativsystem, arkitektur og faktisk tilgjengelige
porter. Deretter velges adapter for en eksplisitt tjeneste.

Arbeidshypoteser som må testes:

- Egen soft-PLC eller OpenPLC som separat runtime, hvis passende binær/toolchain
  og ressurskrav kan verifiseres for akkurat denne maskinen.
- Host-identitet/diagnostikk via en liten versjonert agent. Tjenestekontrakt og
  installasjon må spesifiseres; ingen agent finnes i prosjektet nå.
- Serielle eller nettverksprotokoller bare der maskinvare, drivere og installert
  programvare tilbyr dem. Ingen S7-, Modbus- eller OPC UA-støtte antas automatisk.

Første adapter skal kunne lese tjeneste-/vertsidentitet uten vilkårlige shellkommandoer.
Compiler-, deploy-, debug- og I/O-bindinger får separate kontrakter og tester.

Kilder, kontrollert 28. oktober 2026:

- [Siemens SIMATIC IOT2000, med tidligere IOT2020/IOT2040-modeller](https://www.siemens.com/en-us/content/sce-educational-institutions/iot2000/).
- [SIMATIC IOT2020/IOT2040 Operating Instructions, 07/2022](https://cache.industry.siemens.com/dl/files/658/109741658/att_899623/v1/iot2000_operating_instructions_enUS_en-US.pdf).

Åpent: eksakt variant, OS/image, arkitektur/toolchain, tjenester, I/O og valgt runtime.

Laboppdatering 28. oktober 2026: brukeren oppgir førstegenerasjon. Enheten er ikke startet; eksakt variant, OS og tjenester er fortsatt ukjent.
