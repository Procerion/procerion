(* Measures three phases over ten periods, as EN 61000-4-30 does: RMS, power, the fundamental and the
   fifth and seventh harmonic, distortion, unbalance and frequency. Call it once per sample.
   While Hold is on, a voltage event is going on, and the frequency, the distortion and the
   unbalance keep what they were, as the standard flags them. With 1 ms between the samples it sees harmonics up to the ninth. *)
FUNCTION_BLOCK FB_PowerMeter
VAR_INPUT
    UL1 : REAL;
    UL2 : REAL;
    UL3 : REAL;
    IL1 : REAL;
    IL2 : REAL;
    IL3 : REAL;
    CycleSeconds : REAL := 0.001;
    Hold : BOOL;
END_VAR
VAR_OUTPUT
    Result : ST_Power;
END_VAR
VAR CONSTANT
    TWO_PI : REAL := 6.2831853;
    PERIODS : INT := 10;
    LONGEST : INT := 260;           (* samples; the measurement then ends without periods *)
END_VAR
VAR
    U : ARRAY[1..3] OF REAL;
    I : ARRAY[1..3] OF REAL;
    SumUU : ARRAY[1..3] OF LREAL;
    SumII : ARRAY[1..3] OF LREAL;
    SumUI : ARRAY[1..3] OF LREAL;
    (* Voltage and current against cosine and sine; 1 to 3 the fundamental, 4 to 6 the fifth and
       7 to 9 the seventh harmonic of the voltage. *)
    UC : ARRAY[1..9] OF LREAL;
    US : ARRAY[1..9] OF LREAL;
    IC : ARRAY[1..3] OF LREAL;
    IS : ARRAY[1..3] OF LREAL;
    Angle : REAL;                   (* the meter's own turn, in step with the voltage *)
    C : ARRAY[1..3] OF REAL;
    S : ARRAY[1..3] OF REAL;
    Previous : REAL;
    Since : INT := 100;             (* samples since the last crossing *)
    Crossings : INT;
    Samples : INT;
    Start : REAL;                   (* part of a sample from the first crossing *)
    Part : REAL;
    N : REAL;
    K : INT;
    H : INT;
    Rms : REAL;
    First : REAL;
    Total : REAL;
    Reactive : REAL;
    Apparent : REAL;
    Fundamental : REAL;
    Flagged : BOOL;                 (* Hold was on in these ten periods *)
    Next : ST_Power;
    Value : REAL;
    Re : REAL;
    Im : REAL;
    Positive : REAL;
    Negative : REAL;
    A1 : REAL;
    B1 : REAL;
    A2 : REAL;
    B2 : REAL;
    A3 : REAL;
    B3 : REAL;
END_VAR

IF Hold THEN Flagged := TRUE; END_IF;
U[1] := UL1; U[2] := UL2; U[3] := UL3;
I[1] := IL1; I[2] := IL2; I[3] := IL3;

(* A rising crossing of L1 ends a period. *)
IF Since < 1000 THEN Since := Since + 1; END_IF;
IF Previous <= 0.0 AND UL1 > 0.0 AND Since > 10 THEN
    Part := UL1 / (UL1 - Previous);
    Since := 0;
    Crossings := Crossings + 1;
END_IF;
Previous := UL1;

IF Crossings > PERIODS OR Samples >= LONGEST THEN
    IF Samples > 0 THEN
        N := INT_TO_REAL(Samples);
        Total := 0.0;
        Reactive := 0.0;
        Apparent := 0.0;
        Fundamental := 0.0;
        Next := Result;
        IF NOT Flagged THEN
            Next.ThdU := 0.0;
            Next.ThdI := 0.0;
            Next.FifthU := 0.0;
            Next.SeventhU := 0.0;
        END_IF;
        FOR K := 1 TO 3 DO
            (* The current. *)
            Rms := LREAL_TO_REAL(SQRT(SumII[K] / N));
            CASE K OF
                1: Next.I1 := Rms;
                2: Next.I2 := Rms;
                3: Next.I3 := Rms;
            END_CASE;
            Value := LREAL_TO_REAL(SumII[K] / N);
            First := LREAL_TO_REAL(2.0 * (IC[K] * IC[K] + IS[K] * IS[K])) / N / N;
            IF Rms > 1.0 AND First > 0.0 AND NOT Flagged THEN
                Next.ThdI := MAX(Next.ThdI, 100.0 * SQRT(MAX(0.0, Value - First) / First));
            END_IF;
            (* The voltage. *)
            Value := LREAL_TO_REAL(SumUU[K] / N);
            Rms := SQRT(Value);
            CASE K OF
                1: Next.U1 := Rms;
                2: Next.U2 := Rms;
                3: Next.U3 := Rms;
            END_CASE;
            First := LREAL_TO_REAL(2.0 * (UC[K] * UC[K] + US[K] * US[K])) / N / N;
            IF Rms > 20.0 AND First > 0.0 AND NOT Flagged THEN
                Next.ThdU := MAX(Next.ThdU, 100.0 * SQRT(MAX(0.0, Value - First) / First));
                Value := LREAL_TO_REAL(2.0 * (UC[K + 3] * UC[K + 3] + US[K + 3] * US[K + 3])) / N / N;
                Next.FifthU := MAX(Next.FifthU, 100.0 * SQRT(Value / First));
                Value := LREAL_TO_REAL(2.0 * (UC[K + 6] * UC[K + 6] + US[K + 6] * US[K + 6])) / N / N;
                Next.SeventhU := MAX(Next.SeventhU, 100.0 * SQRT(Value / First));
            END_IF;
            (* Power, and that of the fundamental. *)
            Total := Total + LREAL_TO_REAL(SumUI[K] / N);
            Apparent := Apparent + Rms * LREAL_TO_REAL(SQRT(SumII[K] / N));
            Reactive := Reactive + LREAL_TO_REAL(2.0 * (UC[K] * IS[K] - US[K] * IC[K])) / N / N;
            Fundamental := Fundamental + LREAL_TO_REAL(2.0 * (UC[K] * IC[K] + US[K] * IS[K])) / N / N;
        END_FOR;
        Next.ActiveKW := Total / 1000.0;
        Next.ReactiveKvar := Reactive / 1000.0;
        Next.ApparentKVA := Apparent / 1000.0;
        IF Apparent > 100.0 THEN
            Next.PowerFactor := ABS(Total) / Apparent;
        ELSE
            Next.PowerFactor := 1.0;
        END_IF;
        Value := SQRT(Fundamental * Fundamental + Reactive * Reactive);
        IF Value > 100.0 THEN
            Next.CosPhi := ABS(Fundamental) / Value;
        ELSE
            Next.CosPhi := 1.0;
        END_IF;

        (* Sequence components of the fundamental: L2 and L3 turned a third forwards and back.
           The sine sum has the opposite sign of the vector's imaginary part. *)
        A1 := LREAL_TO_REAL(UC[1]); B1 := -LREAL_TO_REAL(US[1]);
        A2 := LREAL_TO_REAL(UC[2]); B2 := -LREAL_TO_REAL(US[2]);
        A3 := LREAL_TO_REAL(UC[3]); B3 := -LREAL_TO_REAL(US[3]);
        Re := A1 - 0.5 * (A2 + A3) - 0.8660254 * (B2 - B3);
        Im := B1 - 0.5 * (B2 + B3) + 0.8660254 * (A2 - A3);
        Positive := SQRT(Re * Re + Im * Im);
        Re := A1 - 0.5 * (A2 + A3) + 0.8660254 * (B2 - B3);
        Im := B1 - 0.5 * (B2 + B3) - 0.8660254 * (A2 - A3);
        Negative := SQRT(Re * Re + Im * Im);
        IF Positive > 1.0 AND NOT Flagged THEN
            Next.Unbalance := 100.0 * Negative / Positive;
        END_IF;

        (* Ten whole periods from the first crossing to this one. *)
        IF Crossings > PERIODS AND NOT Flagged THEN
            Next.Frequency := INT_TO_REAL(PERIODS) / ((N + Start - Part) * CycleSeconds);
        END_IF;
        Next.Readings := Next.Readings + 1;
        Result := Next;
    END_IF;
    IF Crossings > PERIODS THEN Crossings := 1; ELSE Crossings := 0; END_IF;
    Start := Part;
    Flagged := FALSE;
    Samples := 0;
    Angle := 0.0;
    FOR K := 1 TO 9 DO
        UC[K] := 0.0;
        US[K] := 0.0;
    END_FOR;
    FOR K := 1 TO 3 DO
        SumUU[K] := 0.0;
        SumII[K] := 0.0;
        SumUI[K] := 0.0;
        IC[K] := 0.0;
        IS[K] := 0.0;
    END_FOR;
ELSIF Crossings = 0 AND Since > 0 AND Samples = 0 THEN
    (* Waits for the first crossing, or for a voltage that does not come. *)
    Start := 0.0;
END_IF;

C[1] := COS(Angle);        S[1] := SIN(Angle);
C[2] := COS(5.0 * Angle);  S[2] := SIN(5.0 * Angle);
C[3] := COS(7.0 * Angle);  S[3] := SIN(7.0 * Angle);
FOR K := 1 TO 3 DO
    SumUU[K] := SumUU[K] + U[K] * U[K];
    SumII[K] := SumII[K] + I[K] * I[K];
    SumUI[K] := SumUI[K] + U[K] * I[K];
    IC[K] := IC[K] + I[K] * C[1];
    IS[K] := IS[K] + I[K] * S[1];
    FOR H := 1 TO 3 DO
        UC[K + 3 * (H - 1)] := UC[K + 3 * (H - 1)] + U[K] * C[H];
        US[K + 3 * (H - 1)] := US[K + 3 * (H - 1)] + U[K] * S[H];
    END_FOR;
END_FOR;
Samples := Samples + 1;
Angle := Angle + TWO_PI * Result.Frequency * CycleSeconds;
IF Angle > TWO_PI THEN Angle := Angle - TWO_PI; END_IF;
END_FUNCTION_BLOCK
