(* Saves the compressor: a least time on and a least time off, and counts its starts and hours. *)
FUNCTION_BLOCK FB_Compressor
VAR_INPUT
    On : BOOL;
    Seconds : REAL;                 (* time gone since the last call *)
    LeastRun : TIME := T#10m;
    LeastRest : TIME := T#10m;
END_VAR
VAR_OUTPUT
    MayStart : BOOL := TRUE;
    MayStop : BOOL;
    Starts : UDINT;
    Hours : LREAL;
END_VAR
VAR
    Was : BOOL;
    Ran : REAL;                     (* [s] *)
    Rested : REAL := 100000.0;      (* the first start needs no rest [s] *)
END_VAR
IF On AND NOT Was THEN
    Starts := Starts + 1;
    Ran := 0.0;
ELSIF Was AND NOT On THEN
    Rested := 0.0;
END_IF;
Was := On;
IF On THEN
    Ran := MIN(Ran + Seconds, 100000.0);
    Hours := Hours + REAL_TO_LREAL(Seconds) / 3600.0;
ELSE
    Rested := MIN(Rested + Seconds, 100000.0);
END_IF;
MayStart := NOT On AND Rested >= TIME_TO_REAL(LeastRest) / 1000.0;
MayStop := On AND Ran >= TIME_TO_REAL(LeastRun) / 1000.0;
END_FUNCTION_BLOCK
