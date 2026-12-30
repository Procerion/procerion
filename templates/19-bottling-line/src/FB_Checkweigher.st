(* Weighs a bottle while it moves: the mean after the scale has settled, until the bottle leaves. *)
FUNCTION_BLOCK FB_Checkweigher
VAR_INPUT
    Eye : BOOL;                     (* a bottle is on the scale *)
    Signal : REAL;                  (* [g] *)
    Moving : BOOL := TRUE;          (* the belt runs *)
    Settle : TIME := T#150ms;       (* not counted: the scale swings *)
    CycleTime : TIME := T#10ms;     (* the interval of the task *)
END_VAR
VAR_OUTPUT
    Weight : REAL;                  (* the last bottle [g] *)
    Done : BOOL;                    (* one call: Weight is new *)
END_VAR
VAR
    Before : BOOL;
    OnScale : TIME;
    Sum : REAL;
    N : INT;
END_VAR
Done := FALSE;
IF Eye THEN
    IF NOT Before THEN
        OnScale := T#0s;
        Sum := 0.0;
        N := 0;
    END_IF;
    IF Moving THEN
        OnScale := OnScale + CycleTime;
        IF OnScale > Settle THEN
            Sum := Sum + Signal;
            N := N + 1;
        END_IF;
    END_IF;
ELSIF Before THEN
    Weight := 0.0;
    IF N > 0 THEN
        Weight := Sum / INT_TO_REAL(N);
    END_IF;
    Done := TRUE;
END_IF;
Before := Eye;
END_FUNCTION_BLOCK
