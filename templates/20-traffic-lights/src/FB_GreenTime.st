(* How long a green lasts: at least MinGreen, then as long as cars keep coming, and never longer than
   MaxGreen after someone else began to wait. *)
FUNCTION_BLOCK FB_GreenTime
VAR_INPUT
    GreenFor : REAL;                (* 0 when it is not green [s] *)
    Cars : BOOL;                    (* a loop sees a car *)
    OthersWait : BOOL;
    Finish : BOOL;                  (* someone more important waits *)
    Hold : BOOL;                    (* someone more important comes here *)
    LoopFault : BOOL;               (* the loops cannot be trusted: FaultGreen *)
    Fixed : BOOL;                   (* always PlanGreen *)
    MinGreen : REAL := 6.0;         (* [s] *)
    MaxGreen : REAL := 30.0;        (* [s] *)
    PlanGreen : REAL := 20.0;       (* [s] *)
    FaultGreen : REAL := 12.0;      (* [s] *)
    Gap : REAL := 2.5;              (* longer than this between two cars: the queue has gone [s] *)
    Seconds : REAL := 0.1;          (* since the last call *)
END_VAR
VAR_OUTPUT
    MayEnd : BOOL;
    Reason : INT;                   (* why: 1 no more cars, 2 longest green, 3 priority, 4 plan or fault *)
    Empty : REAL;                   (* since the last car [s] *)
    Waited : REAL;                  (* the others, during this green [s] *)
END_VAR
IF GreenFor <= 0.0 THEN
    Empty := 0.0;
    Waited := 0.0;
    MayEnd := FALSE;
    RETURN;
END_IF;
Empty := SEL(Cars, Empty + Seconds, 0.0);
IF OthersWait THEN
    Waited := Waited + Seconds;
END_IF;
MayEnd := FALSE;
IF GreenFor >= MinGreen AND NOT Hold THEN
    IF Finish THEN
        Reason := 3;
        MayEnd := TRUE;
    ELSIF Fixed OR LoopFault THEN
        Reason := 4;
        MayEnd := GreenFor >= SEL(Fixed, FaultGreen, PlanGreen);
    ELSIF Empty >= Gap THEN
        Reason := 1;
        MayEnd := TRUE;
    ELSIF Waited >= MaxGreen THEN
        Reason := 2;
        MayEnd := TRUE;
    END_IF;
END_IF;
END_FUNCTION_BLOCK
