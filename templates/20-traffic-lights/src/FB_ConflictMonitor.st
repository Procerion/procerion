(* Looks at the lamps that really shine, and knows nothing of why. Two greens that cross each other for
   three calls in a row are a fault. It has its own list, and does not use FC_Conflict: an error there
   must not hide itself. *)
FUNCTION_BLOCK FB_ConflictMonitor
VAR_INPUT
    Main : BOOL;                    (* green lamps *)
    Left : BOOL;
    Side : BOOL;
    WalkSide : BOOL;
    WalkMain : BOOL;
END_VAR
VAR_OUTPUT
    Conflict : BOOL;
END_VAR
VAR
    Calls : INT;
END_VAR
IF Main AND (Left OR Side OR WalkMain) OR Left AND (Side OR WalkSide OR WalkMain) OR Side AND WalkSide THEN
    Calls := MIN(Calls + 1, 3);
ELSE
    Calls := 0;
END_IF;
Conflict := Calls >= 3;
END_FUNCTION_BLOCK
