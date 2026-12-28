(* Three-phase voltages and currents made in the program, to try the scope's power
   analysis without a measuring card: views «Phasors», «Power quality», «Power and
   energy» and «Impedance» of the package org.procerion.power.

   Run it in a task of 1 ms: a period of 50 Hz then has 20 samples, enough for the
   harmonics up to about the 9th. Record UL1..UL3 and IL1..IL3 in the scope, choose
   «+ View» and the analysis; it finds the channels from their names. Change the
   sizes, the angles and the fifth harmonic from Watch while it runs.
   Set Fault to TRUE for a short circuit: the impedance falls from about 23 to
   about 3.5 ohm at 50 degrees.
   A network without neutral (IT or TT): set NoNeutral to TRUE, so the currents add
   up to 0, record UL1L2, UL2L3 and UL3L1 instead of UL1..UL3, and choose «Without
   neutral» under Network in the analysis. Two voltages and two currents are enough. *)
PROGRAM Main
VAR
    Frequency : REAL := 50.0;      (* Hz *)
    TaskCycle : REAL := 0.001;     (* the task's interval in seconds *)

    VoltageL1 : REAL := 230.0;     (* V RMS *)
    VoltageL2 : REAL := 226.0;
    VoltageL3 : REAL := 232.0;
    AngleL2 : REAL := -121.0;      (* degrees from L1; -120 in balance *)
    AngleL3 : REAL := 119.0;       (* 120 in balance *)

    CurrentL1 : REAL := 10.0;      (* A RMS *)
    CurrentL2 : REAL := 10.4;
    CurrentL3 : REAL := 9.7;
    Lag : REAL := 30.0;            (* degrees the currents lag their voltages *)

    FifthU : REAL := 3.0;          (* fifth harmonic in the voltages, % *)
    FifthI : REAL := 12.0;         (* and in the currents *)

    Fault : BOOL;                  (* a short circuit on all three phases *)
    NoNeutral : BOOL;              (* the third current is what the two others leave *)

    UL1 : REAL;                    (* the signals to record *)
    UL2 : REAL;
    UL3 : REAL;
    UL1L2 : REAL;                  (* the same, between phases *)
    UL2L3 : REAL;
    UL3L1 : REAL;
    IL1 : REAL;
    IL2 : REAL;
    IL3 : REAL;

    Phase : REAL;                  (* 0..2 pi *)
    USize : REAL;                  (* the voltages' and currents' share, and the lag *)
    ISize : REAL;
    LagNow : REAL;
END_VAR
VAR CONSTANT
    TWO_PI : REAL := 6.2831853;
    RADIANS : REAL := 0.017453293; (* per degree *)
    PEAK : REAL := 1.4142136;      (* the peak of a sine with RMS 1 *)
END_VAR

Phase := Phase + TWO_PI * Frequency * TaskCycle;
IF Phase >= TWO_PI THEN
    Phase := Phase - TWO_PI;
END_IF;

IF Fault THEN
    USize := 0.4 * PEAK;
    ISize := 2.6 * PEAK;
    LagNow := 50.0;
ELSE
    USize := PEAK;
    ISize := PEAK;
    LagNow := Lag;
END_IF;

UL1 := VoltageL1 * USize * (COS(Phase) + FifthU / 100.0 * COS(5.0 * Phase));
UL2 := VoltageL2 * USize * (COS(Phase + AngleL2 * RADIANS) + FifthU / 100.0 * COS(5.0 * (Phase + AngleL2 * RADIANS)));
UL3 := VoltageL3 * USize * (COS(Phase + AngleL3 * RADIANS) + FifthU / 100.0 * COS(5.0 * (Phase + AngleL3 * RADIANS)));

IL1 := CurrentL1 * ISize * (COS(Phase - LagNow * RADIANS) + FifthI / 100.0 * COS(5.0 * (Phase - LagNow * RADIANS)));
IL2 := CurrentL2 * ISize * (COS(Phase + (AngleL2 - LagNow) * RADIANS) + FifthI / 100.0 * COS(5.0 * (Phase + (AngleL2 - LagNow) * RADIANS)));
IL3 := CurrentL3 * ISize * (COS(Phase + (AngleL3 - LagNow) * RADIANS) + FifthI / 100.0 * COS(5.0 * (Phase + (AngleL3 - LagNow) * RADIANS)));
IF NoNeutral THEN
    IL3 := -(IL1 + IL2);
END_IF;

UL1L2 := UL1 - UL2;
UL2L3 := UL2 - UL3;
UL3L1 := UL3 - UL1;
END_PROGRAM
