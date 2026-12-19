# STEP/DIR-sekvens for lab

English: [README.md](README.md).

`FB_LAB_STEPPER_PULSES` lager 1–32 langsomme testpulser for en indikator eller en simulert driver. I `Main.st` kan `Run` kobles til en labbryter. Start med bryteren av og slå den på. Blokken låser retning og antall steg ved start og holder hvert høyt og lavt nivå i minst ett sekund ved regelmessige skann. Slipp bryteren for å avbryte. Etter avsluttet sekvens må bryteren av før en ny sekvens.

`CommandedSteps` teller stigende flanker i PLC-programmet. I eksemplet tilsvarer hvert kommanderte steg 1 mm simulert X-posisjon. Bruk separat tilbakelesing av WAGO-utgangen for å se hvilke nivåer som er sendt til prosessbildet. Blokken forutsetter lab-I/O og har ingen akseregulering eller mekanisk posisjonstilbakemelding.

`native-harness.cpp` kjører blokkens genererte C++ med en simulert 100 ms oppgaveklokke. Bygg med STruC++ ved å legge blokkilden og `Main.st` i samme ST-bygg, og lenk testprogrammet med den genererte blokkilden og `pou_TON.cpp`.
