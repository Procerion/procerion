NAMESPACE Tank
FUNCTION Volume : REAL
VAR_INPUT
    Level : REAL;
END_VAR
Volume := Level * Area();
END_FUNCTION

FUNCTION Area : REAL
Area := 2.5;
END_FUNCTION
END_NAMESPACE

NAMESPACE Silo
FUNCTION Volume : REAL
VAR_INPUT
    Level : REAL;
END_VAR
Volume := Level * 10.0;
END_FUNCTION
END_NAMESPACE

PROGRAM Main
USING Tank;
VAR
(* @declare *)
    InTank : REAL;
    InSilo : REAL;
(* @end *)
END_VAR
(* @insert *)
InTank := Volume(Level := 2.0);
InSilo := Silo.Volume(Level := 2.0);
(* @end *)
END_PROGRAM
