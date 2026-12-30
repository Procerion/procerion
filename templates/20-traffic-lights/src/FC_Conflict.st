(* Which signal groups cross each other: 1 main road, 2 left turns, 3 side road, 4 people across the
   side road, 5 people across the main road. *)
FUNCTION FC_Conflict : BOOL
VAR_INPUT
    A : INT;
    B : INT;
END_VAR
VAR
    Low : INT;
    High : INT;
END_VAR
Low := MIN(A, B);
High := MAX(A, B);
FC_Conflict := Low = 1 AND (High = 2 OR High = 3 OR High = 5)
    OR Low = 2 AND High > 2
    OR Low = 3 AND High = 4;
END_FUNCTION
