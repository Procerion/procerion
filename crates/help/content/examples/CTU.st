(* @fields 12 *)
PROGRAM Main
VAR
(* @declare *)
    Sensor : BOOL;
    Reset : BOOL;
    BoxFull : BOOL;
    Boxes : CTU;
(* @end *)
END_VAR
(* @insert *)
Boxes(CU := Sensor, R := Reset, PV := 12);
BoxFull := Boxes.Q;
(* @end *)
END_PROGRAM
