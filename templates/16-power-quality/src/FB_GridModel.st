(* The switchboard and the network it hangs on, sampled once per call: voltages and currents of
   three phases with harmonics. A stand-in for the plant; remove it when real inputs are used.

   The network is 230/400 V behind 0.03 + j0.07 ohm, so a large current pulls the voltage down.
   The drive's current has 20 % fifth and 14 % seventh harmonic, and distorts the voltage. The
   capacitors and the network's reactance resonate between the two when all steps are in, and make
   the distortion several times larger: why such a bank needs reactors in a plant with drives. *)
FUNCTION_BLOCK FB_GridModel
VAR_INPUT
    Plant : ST_Plant;
    CapacitorSteps : INT;           (* each 12.5 kvar *)
    CycleSeconds : REAL := 0.001;   (* the task's interval *)
END_VAR
VAR_OUTPUT
    UL1 : REAL;                     (* [V] *)
    UL2 : REAL;
    UL3 : REAL;
    IL1 : REAL;                     (* [A], positive towards the switchboard *)
    IL2 : REAL;
    IL3 : REAL;
END_VAR
VAR CONSTANT
    TWO_PI : REAL := 6.2831853;
    THIRD : REAL := 2.0943951;      (* a third of a turn *)
    ROOT2 : REAL := 1.4142136;
    NOMINAL : REAL := 230.0;
    RESISTANCE : REAL := 0.03;
    REACTANCE : REAL := 0.07;
    STEP_KVAR : REAL := 12.5;
END_VAR
VAR
    Phase : REAL;                   (* the angle of L1 *)
    FlickerPhase : REAL;
    MotorSpeed : REAL;              (* 0 to 1 *)
    MotorAmps : REAL;
    MotorCos : REAL := 0.25;
    Active : ARRAY[1..3] OF REAL;   (* current in phase with the voltage, RMS *)
    Reactive : ARRAY[1..3] OF REAL; (* and a quarter behind it *)
    GoalActive : REAL;
    GoalReactive : REAL;
    Rectifier : REAL;
    Factor : ARRAY[1..3] OF REAL;
    Voltage : ARRAY[1..3] OF REAL;
    Current : ARRAY[1..3] OF REAL;
    OldSteps : INT;
    Ring : REAL;                    (* the oscillation when a capacitor is connected *)
    RingPhase : REAL;
    K : INT;
    Angle : REAL;
    C1 : REAL;
    S1 : REAL;
    C2 : REAL;                      (* the cosine squared *)
    C3 : REAL;
    S5 : REAL;
    S7 : REAL;
    Tuning : REAL;                  (* the network's reactance over the capacitors' *)
    Raise5 : REAL;                  (* what the resonance does to each harmonic *)
    Raise7 : REAL;
    C5 : REAL;
    C7 : REAL;
    Size : REAL;
    Flicker : REAL;
END_VAR

Phase := Phase + TWO_PI * Plant.Frequency * CycleSeconds;
IF Phase > TWO_PI THEN Phase := Phase - TWO_PI; END_IF;
FlickerPhase := FlickerPhase + TWO_PI * 8.8 * CycleSeconds;
IF FlickerPhase > TWO_PI THEN FlickerPhase := FlickerPhase - TWO_PI; END_IF;
Flicker := 1.0 + Plant.FlickerPercent / 200.0 * SIN(FlickerPhase);

(* The motor: 62 A and cos phi 0.86 when it runs, five and a half times as much from standstill. *)
IF Plant.MotorOn THEN
    MotorSpeed := LIMIT(0.0, MotorSpeed + CycleSeconds / 1.8, 1.0);
    MotorAmps := 62.0 * (1.0 + 4.5 * (1.0 - MotorSpeed * MotorSpeed * MotorSpeed * MotorSpeed));
    MotorCos := 0.25 + 0.61 * MotorSpeed * MotorSpeed;
ELSE
    MotorSpeed := 0.0;
    MotorAmps := 0.0;
END_IF;
Rectifier := Rectifier + (Plant.RectifierA - Rectifier) * CycleSeconds / 0.1;

IF CapacitorSteps > OldSteps THEN
    Ring := 1.0;
    RingPhase := 0.0;
END_IF;
OldSteps := CapacitorSteps;
Ring := Ring * 0.85;
RingPhase := RingPhase + TWO_PI * 330.0 * CycleSeconds;
IF RingPhase > TWO_PI THEN RingPhase := RingPhase - TWO_PI; END_IF;

Tuning := REACTANCE * INT_TO_REAL(CapacitorSteps) * STEP_KVAR * 1000.0 / 3.0 / NOMINAL / NOMINAL;
Raise5 := 1.0 / SQRT((1.0 - 25.0 * Tuning) * (1.0 - 25.0 * Tuning) + 0.09);
Raise7 := 1.0 / SQRT((1.0 - 49.0 * Tuning) * (1.0 - 49.0 * Tuning) + 0.09);

Factor[1] := Plant.FactorL1;
Factor[2] := Plant.FactorL2;
Factor[3] := Plant.FactorL3;
FOR K := 1 TO 3 DO
    GoalActive := (Plant.LoadKW - Plant.SolarKW) * 1000.0 / 3.0 / NOMINAL + MotorAmps * MotorCos + Rectifier;
    GoalReactive := Plant.LoadKvar * 1000.0 / 3.0 / NOMINAL
        + MotorAmps * SQRT(1.0 - MotorCos * MotorCos)
        - INT_TO_REAL(CapacitorSteps) * STEP_KVAR * 1000.0 / 3.0 / NOMINAL * Factor[K];
    IF K = 1 THEN
        GoalActive := GoalActive + Plant.HeaterKW * 1000.0 / NOMINAL;
    ELSIF K = 2 AND Plant.ShortCircuit THEN
        GoalActive := GoalActive + 420.0;
        GoalReactive := GoalReactive + 900.0;
    END_IF;
    (* Without voltage nothing draws current. *)
    IF Factor[K] < 0.2 THEN
        GoalActive := GoalActive * Factor[K];
        GoalReactive := GoalReactive * Factor[K];
    END_IF;
    Active[K] := Active[K] + (GoalActive - Active[K]) * CycleSeconds / 0.006;
    Reactive[K] := Reactive[K] + (GoalReactive - Reactive[K]) * CycleSeconds / 0.006;

    Angle := Phase - INT_TO_REAL(K - 1) * THIRD;
    C1 := COS(Angle);
    S1 := SIN(Angle);
    C2 := C1 * C1;
    C3 := C1 * (4.0 * C2 - 3.0);
    C5 := C1 * ((16.0 * C2 - 20.0) * C2 + 5.0);
    S5 := S1 * ((16.0 * C2 - 12.0) * C2 + 1.0);
    S7 := S1 * (((64.0 * C2 - 80.0) * C2 + 24.0) * C2 - 1.0);
    C7 := C1 * (((64.0 * C2 - 112.0) * C2 + 56.0) * C2 - 7.0);

    Size := NOMINAL * Factor[K] * Flicker - RESISTANCE * Active[K] - REACTANCE * Reactive[K];
    Voltage[K] := ROOT2 * (Size * (C1 + 0.008 * C5 + 0.004 * C7)
        + REACTANCE * Rectifier * (Raise5 * S5 + 0.98 * Raise7 * S7)
        + 60.0 * Ring * COS(RingPhase) * Factor[K]);
    Current[K] := ROOT2 * (Active[K] * C1 + Reactive[K] * S1
        + 0.02 * Plant.LoadKW * C3 * Factor[K]
        + Rectifier * (0.2 * Raise5 * C5 + 0.14 * Raise7 * C7) * Factor[K]
        + 90.0 * Ring * SIN(RingPhase) * Factor[K]);
END_FOR;

UL1 := Voltage[1];
UL2 := Voltage[2];
UL3 := Voltage[3];
IL1 := Current[1];
IL2 := Current[2];
IL3 := Current[3];
END_FUNCTION_BLOCK
