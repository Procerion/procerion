(* The model: the belts with each bottle on them, the filler, the capper, the scale and the packer.
   10 ms. It gives Sens from Cmd. With a real line, take it out and fill Sens from your inputs. *)
PROGRAM PlantModel
VAR CONSTANT
    DT : REAL := 0.01;              (* the interval of the task [s] *)
    FILLER : REAL := 1.6;           (* where the first of the four bottles stands [m] *)
    BELT2 : REAL := 1.8;            (* the outfeed belt begins *)
    CAPPER : REAL := 2.6;
    SCALE_IN : REAL := 3.3;
    SCALE_OUT : REAL := 3.5;
    PUSHER : REAL := 3.9;
    QUEUE : REAL := 4.6;            (* the eye that sees bottles in line *)
    PACK : REAL := 5.2;
END_VAR
VAR
    TankKg : REAL := 48.0;          (* 60 % of 80 kg *)
    Flow : ARRAY[1..4] OF REAL;     (* [g/s] *)
    Clogged : REAL;                 (* nozzle 3 [%] *)
    Nozzles : REAL;                 (* 0 up, 1 down *)
    Arm : REAL;                     (* 0 up, 1 down *)
    Holds : BOOL;                   (* the gripper has bottles *)
    Chance : FB_Random;
    CapUnit : FB_CapperModel;
    NextCrooked : BOOL;
    ThisCrooked : BOOL;             (* the one in the clamp *)
    CrookedBefore : BOOL;
    CapDone : BOOL;                 (* the bottle in the clamp has its cap *)
    CapNo : INT;                    (* and is this one *)
    Scale : REAL;
    NextBottle : REAL;              (* until the next one comes [s] *)
    NextCase : REAL;                (* until the next one is there [s] *)
    BinTime : REAL;
    Used : REAL;                    (* juice this scan [g] *)
    D : REAL;
    Gate : REAL;
    X : REAL;
    Ahead : REAL;
    OnScale : REAL;
    N : INT;
    I : INT;
    J : INT;
    Gone : BOOL;
    Tick : INT;
    Cell : INT;
END_VAR
Chance();
D := MAX(0.03, Bottle.Diameter);
Gate := FILLER - 3.5 * D;
Sens.EStopOk := NOT Scene.EStop;
Sens.GuardsClosed := NOT Scene.GuardOpen;
Sens.Air := Sens.Air + (6.2 - Sens.Air) * 0.002;
IF Sens.EStopOk = FALSE THEN
    Sens.Air := Sens.Air * 0.995;   (* the safety valve lets the air out *)
END_IF;

(* The buffer tank and the nozzles. More juice in the tank presses more out. *)
Clogged := Clogged + LIMIT(-0.002, Scene.Clog - Clogged, 0.001);
X := 230.0 * SQRT(MAX(0.0, Sens.Level) / 60.0);
Flow[1] := X * 1.01;
Flow[2] := X * 0.98;
Flow[3] := X * (1.0 - Clogged / 100.0);
Flow[4] := X * 1.02;
Nozzles := LIMIT(0.0, Nozzles + SEL(Cmd.NozzlesDown, -DT, DT) / 0.25, 1.0);
Sens.NozzlesAreDown := Nozzles >= 1.0;
Sens.NozzlesAreUp := Nozzles <= 0.0;
Used := 0.0;

(* The arm of the packer. *)
Arm := LIMIT(0.0, Arm + SEL(Cmd.PackDown, -DT, DT) / 0.35, 1.0);
Sens.ArmDown := Arm >= 1.0;
Sens.ArmUp := Arm <= 0.0;

(* A cap that shall go on crooked. *)
IF Scene.CrookedCap AND NOT CrookedBefore THEN
    NextCrooked := TRUE;
END_IF;
CrookedBefore := Scene.CrookedCap;

(* Every bottle, the one in front first. *)
Sens.EntryEye := FALSE;
Sens.ExitEye := FALSE;
Sens.FillerFull := FALSE;
Sens.CapEye := FALSE;
Sens.CapGoneEye := FALSE;
Sens.ScaleEye := FALSE;
Sens.QueueEye := FALSE;
Sens.PackEye := FALSE;
OnScale := 0.0;
Ahead := 100.0;
N := 0;
CapNo := 0;
FOR I := 1 TO Bottles.Count DO
    X := Bottles.Place[I];
    Gone := Order.Changing                                                              (* people clear the line *)
        OR Holds = FALSE AND Cmd.PackGrip AND Arm < 0.7 AND X > PACK - 5.5 * D          (* lifted into the case *)
        OR RejectTrip AND ResetTrips AND X > PUSHER AND Bottles.Cap[I] <> 1;            (* taken away by hand *)
    IF NOT Gone AND Cmd.Reject AND NOT Scene.PusherStuck AND Sens.Air > 4.0 AND ABS(X - PUSHER) < 0.03 THEN
        Gone := TRUE;
        BinTime := 0.15;
    END_IF;
    IF NOT Gone THEN
        N := N + 1;
        IF X < BELT2 THEN
            Bottles.Place[N] := X + SEL(Cmd.BeltIn, 0.0, Cmd.SpeedIn) * DT;
        ELSE
            Bottles.Place[N] := X + SEL(Cmd.BeltOut, 0.0, Cmd.SpeedOut) * DT;
        END_IF;
        IF X <= Gate AND NOT Cmd.EntryGate THEN
            Bottles.Place[N] := MIN(Bottles.Place[N], Gate);
        ELSIF X <= FILLER AND NOT Cmd.ExitGate THEN
            Bottles.Place[N] := MIN(Bottles.Place[N], FILLER);
        ELSIF X <= CAPPER AND X > BELT2 AND (NOT Cmd.CapStop OR Cmd.CapClamp) THEN
            Bottles.Place[N] := MIN(Bottles.Place[N], CAPPER);
        END_IF;
        Bottles.Place[N] := MAX(X, MIN(Bottles.Place[N], MIN(PACK, Ahead - D)));
        Bottles.Juice[N] := Bottles.Juice[I];
        Bottles.Tare[N] := Bottles.Tare[I];
        Bottles.Cap[N] := Bottles.Cap[I];
        X := Bottles.Place[N];
        Ahead := X;
        IF X > Gate - 0.001 AND X < FILLER + 0.001 AND Sens.NozzlesAreDown THEN
            J := LIMIT(1, REAL_TO_INT((FILLER - X) / D) + 1, 4);
            IF J = 1 AND Cmd.Valve1 OR J = 2 AND Cmd.Valve2 OR J = 3 AND Cmd.Valve3 OR J = 4 AND Cmd.Valve4 THEN
                Bottles.Juice[N] := Bottles.Juice[N] + Flow[J] * DT * (1.0 + 0.06 * Chance.Y);
                Used := Used + Flow[J] * DT;
            END_IF;
        END_IF;
        Sens.EntryEye := Sens.EntryEye OR X > Gate + 0.001 AND X < Gate + 0.035;
        Sens.ExitEye := Sens.ExitEye OR X > FILLER + 0.005 AND X < FILLER + 0.04;
        Sens.FillerFull := Sens.FillerFull OR ABS(X - (FILLER - 3.0 * D)) < 0.004;
        Sens.CapGoneEye := Sens.CapGoneEye OR X > CAPPER + 0.01 AND X < CAPPER + 0.045;
        Sens.QueueEye := Sens.QueueEye OR X > QUEUE - 0.02 AND X < QUEUE + 0.02;
        Sens.PackEye := Sens.PackEye OR ABS(X - (PACK - 5.0 * D)) < 0.004;
        IF X > CAPPER - 0.002 AND X < CAPPER + 0.002 THEN
            Sens.CapEye := TRUE;
            CapNo := N;
        END_IF;
        IF X >= SCALE_IN AND X < SCALE_OUT THEN
            Sens.ScaleEye := TRUE;
            OnScale := OnScale + Bottles.Juice[N] + Bottles.Tare[N];
        END_IF;
    END_IF;
END_FOR;
Bottles.Count := N;
Holds := Cmd.PackGrip AND Arm < 0.7;

(* New bottles on the infeed. *)
NextBottle := NextBottle - DT;
IF NextBottle <= 0.0 AND N < 60 AND Ahead > D AND Cmd.BeltIn AND NOT Scene.NoBottles AND NOT Order.Changing THEN
    N := N + 1;
    Bottles.Place[N] := 0.0;
    Bottles.Juice[N] := 0.0;
    Bottles.Tare[N] := Bottle.Tare + 0.8 * Chance.Y;
    Bottles.Cap[N] := 0;
    Bottles.Count := N;
    NextBottle := 45.0 / MAX(10.0, Bottle.BestRate) * (1.0 + 0.4 * Chance.Y);
END_IF;

(* The capper. *)
CapUnit(Clamp := Cmd.CapClamp, Spin := Cmd.CapSpin, CapThere := NOT Scene.NoCaps, Crooked := ThisCrooked, Noise := Chance.Y, Seconds := DT);
Sens.Torque := CapUnit.Torque;
Sens.Angle := CapUnit.Angle;
IF CapNo > 0 AND Cmd.CapClamp THEN
    IF Sens.Torque > 0.9 * Bottle.CapTorque THEN
        Bottles.Cap[CapNo] := SEL(ThisCrooked, 1, 2);
        CapDone := TRUE;
    END_IF;
END_IF;
IF CapDone AND NOT Cmd.CapClamp THEN
    CapDone := FALSE;
    NextCrooked := NextCrooked AND NOT ThisCrooked;
END_IF;
IF NOT Cmd.CapClamp THEN
    ThisCrooked := NextCrooked;
END_IF;

(* The checkweigher: a scale that needs a moment. *)
Scale := Scale + (OnScale - Scale) * 0.4;
Sens.Weight := Scale + 1.5 * Chance.Y;
BinTime := MAX(0.0, BinTime - DT);
Sens.RejectEye := BinTime > 0.0;
Sens.Encoder := Sens.Encoder + SEL(Cmd.BeltOut, 0.0, Cmd.SpeedOut) * DT;

(* Empty cases for the packer: a new one when the arm has put the bottles down. *)
IF Cmd.PackOver AND NOT Cmd.PackGrip THEN
    NextCase := 1.0;
END_IF;
IF NOT Scene.NoCases THEN
    NextCase := MAX(0.0, NextCase - DT);
END_IF;
Sens.CaseReady := NextCase <= 0.0;

IF NOT Scene.NoJuice THEN
    TankKg := TankKg + Cmd.Pump * 0.012 * DT;                                           (* 1.2 kg/s at 100 % *)
END_IF;
TankKg := LIMIT(0.0, TankKg - Used / 1000.0, 80.0);
Sens.Level := TankKg / 0.8 + 0.05 * Chance.Y;

(* The picture of the line, ten times a second. *)
Tick := Tick + 1;
IF Tick >= 10 THEN
    Tick := 0;
    FOR I := 1 TO 48 DO
        Picture.Empty[I] := FALSE;
        Picture.Good[I] := FALSE;
        Picture.Bad[I] := FALSE;
    END_FOR;
    FOR I := 1 TO Bottles.Count DO
        X := Bottles.Place[I];
        Cell := LIMIT(1, TRUNC_INT(X / 0.11) + 1, 48);
        IF X <= FILLER + 0.001 AND Bottles.Juice[I] < 0.5 * Bottle.Target THEN
            Picture.Empty[Cell] := TRUE;
        ELSIF X > FILLER + 0.001 AND ABS(Bottles.Juice[I] - Bottle.Target) > Bottle.Tolerance OR X > CAPPER AND Bottles.Cap[I] <> 1 THEN
            Picture.Bad[Cell] := TRUE;
        ELSE
            Picture.Good[Cell] := TRUE;
        END_IF;
    END_FOR;
END_IF;
END_PROGRAM
