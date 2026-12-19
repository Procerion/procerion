CLASS C_Counter
VAR
    Count : INT;
END_VAR
METHOD PUBLIC Increase : INT
VAR_INPUT
    Step : INT;
END_VAR
Count := Count + Step;
Increase := Count;
END_METHOD
METHOD PUBLIC Clear
Count := 0;
END_METHOD
END_CLASS

PROGRAM Main
VAR
(* @declare *)
    Parts : C_Counter;
    Total : INT;
(* @end *)
END_VAR
(* @insert *)
Parts.Clear();
Parts.Increase(Step := 2);
Total := Parts.Increase(Step := 3);
(* @end *)
END_PROGRAM
