(* The RMS over the last period, new with every sample: quick enough for dips and swells. *)
FUNCTION_BLOCK FB_PeriodRms
VAR_INPUT
    X : REAL;
END_VAR
VAR_OUTPUT
    Rms : REAL;
END_VAR
VAR
    Squares : ARRAY[0..19] OF REAL; (* one period of 50 Hz with 1 ms between the samples *)
    At1 : INT;
    Sum : LREAL;
END_VAR
Sum := Sum - Squares[At1] + X * X;
Squares[At1] := X * X;
At1 := (At1 + 1) MOD 20;
Rms := LREAL_TO_REAL(SQRT(MAX(Sum / 20.0, 0.0)));
END_FUNCTION_BLOCK
