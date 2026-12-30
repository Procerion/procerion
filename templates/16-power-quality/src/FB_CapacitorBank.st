(* Compensates reactive power with four equal capacitor steps. A step is connected when the network has
   delivered more than 70 % of a step for ConnectDelay, and one is taken out when it gets as much
   back for ReleaseDelay. The step that has been used least goes in first, so they wear evenly. *)
FUNCTION_BLOCK FB_CapacitorBank
VAR_INPUT
    Automatic : BOOL := TRUE;
    ReactiveKvar : REAL;            (* measured, positive is inductive *)
    StepKvar : REAL := 12.5;
    VoltageOK : BOOL := TRUE;       (* FALSE takes all steps out at once *)
    ConnectDelay : TIME := T#4s;
    ReleaseDelay : TIME := T#3s;
END_VAR
VAR_OUTPUT
    Contactor : ARRAY[1..4] OF BOOL;
    Steps : INT;                    (* how many are in *)
    Connections : ARRAY[1..4] OF UDINT;
    Full : BOOL;                    (* more is needed than there is *)
END_VAR
VAR
    More : TON;
    Less : TON;
    K : INT;
    Best : INT;
END_VAR
IF NOT VoltageOK OR NOT Automatic THEN
    FOR K := 1 TO 4 DO
        Contactor[K] := FALSE;
    END_FOR;
    Steps := 0;
    Full := FALSE;
    More(IN := FALSE, PT := ConnectDelay);
    Less(IN := FALSE, PT := ReleaseDelay);
    RETURN;
END_IF;

More(IN := ReactiveKvar > 0.7 * StepKvar AND Steps < 4, PT := ConnectDelay);
Less(IN := ReactiveKvar < -0.7 * StepKvar AND Steps > 0, PT := ReleaseDelay);
Full := Steps = 4 AND ReactiveKvar > 0.7 * StepKvar;
Best := 0;
IF More.Q THEN
    FOR K := 1 TO 4 DO
        IF NOT Contactor[K] THEN
            IF Best = 0 THEN
                Best := K;
            ELSIF Connections[K] < Connections[Best] THEN
                Best := K;
            END_IF;
        END_IF;
    END_FOR;
    Contactor[Best] := TRUE;
    Connections[Best] := Connections[Best] + 1;
    Steps := Steps + 1;
    More(IN := FALSE);
ELSIF Less.Q THEN
    (* Out goes the one that has been in most often. *)
    FOR K := 1 TO 4 DO
        IF Contactor[K] THEN
            IF Best = 0 THEN
                Best := K;
            ELSIF Connections[K] > Connections[Best] THEN
                Best := K;
            END_IF;
        END_IF;
    END_FOR;
    Contactor[Best] := FALSE;
    Steps := Steps - 1;
    Less(IN := FALSE);
END_IF;
END_FUNCTION_BLOCK
