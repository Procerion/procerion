(* Lab test for the Procerion runtime.
   - Signals for Watch and Trace: sine, triangle, sawtooth and square wave with a 2 s period,
     a heartbeat (1 Hz) and a seconds counter.
   - A self-test of arithmetic, bit operations, loops and type conversions, run every scan.
     Passed should be 16 and Failed 0; bit n of FailedMask is set when test n fails.
   - LoadLoops adds work to each scan, to watch scan time and jitter under load.
   Set CycleMs to the MainTask interval (Task configuration). *)
PROGRAM Main
VAR
    (* Settings *)
    CycleMs : INT := 10;
    LoadLoops : INT := 0;

    (* Clock *)
    Scans : DINT := 0;
    Seconds : DINT := 0;
    Heartbeat : BOOL := FALSE;
    PeriodMs : DINT := 0;
    SecondMs : DINT := 0;

    (* Signals *)
    Sine : REAL := 0.0;
    Triangle : INT := 0;
    Sawtooth : INT := 0;
    Square : BOOL := FALSE;

    (* Self-test results *)
    Passed : INT := 0;
    Failed : INT := 0;
    FailedMask : DWORD := 0;

    (* Work variables *)
    Ok : ARRAY[0..15] OF BOOL;
    Values : ARRAY[0..9] OF INT;
    a : INT;
    b : INT;
    i : INT;
    n : INT;
    Sum : DINT;
    Big : DINT;
    w : WORD;
    w2 : WORD;
    One : DWORD := 1;
    r : REAL;
    Load : REAL := 0.0;
END_VAR

(* Clock *)
IF CycleMs < 1 THEN
    CycleMs := 1;
END_IF;
Scans := Scans + 1;
PeriodMs := PeriodMs + INT_TO_DINT(CycleMs);
IF PeriodMs >= 2000 THEN
    PeriodMs := PeriodMs - 2000;
END_IF;
SecondMs := SecondMs + INT_TO_DINT(CycleMs);
IF SecondMs >= 1000 THEN
    SecondMs := SecondMs - 1000;
    Seconds := Seconds + 1;
END_IF;
Heartbeat := SecondMs < 500;

(* Signals, 2 s period *)
Sine := 100.0 * SIN(6.2831853 * DINT_TO_REAL(PeriodMs) / 2000.0);
Sawtooth := DINT_TO_INT(PeriodMs / 20);
IF PeriodMs < 1000 THEN
    Triangle := DINT_TO_INT(PeriodMs / 10);
ELSE
    Triangle := DINT_TO_INT((2000 - PeriodMs) / 10);
END_IF;
Square := PeriodMs < 1000;

(* Self-test *)
a := 7;
b := 2;
Ok[0] := a / b = 3;
a := -7;
Ok[1] := a / b = -3;
Ok[2] := a MOD b = -1;

Sum := 0;
FOR i := 1 TO 100 DO
    Sum := Sum + INT_TO_DINT(i);
END_FOR;
Ok[3] := Sum = 5050;

FOR i := 0 TO 9 DO
    Values[i] := i * i;
END_FOR;
Sum := 0;
FOR i := 0 TO 9 DO
    Sum := Sum + INT_TO_DINT(Values[i]);
END_FOR;
Ok[4] := Sum = 285;

w := 16#00FF;
Ok[5] := NOT w = 16#FF00;
w := 1;
Ok[6] := SHL(w, 4) = 16;
w := 16#F0F0;
w2 := 16#FF00;
Ok[7] := (w AND w2) = 16#F000 AND (w XOR w2) = 16#0FF0 AND (w OR w2) = 16#FFF0;

Ok[8] := REAL_TO_INT(2.6) = 3 AND REAL_TO_INT(-2.6) = -3;
Ok[9] := ABS(SQRT(16.0) - 4.0) < 0.0001;
Ok[10] := ABS(SIN(1.5707963) - 1.0) < 0.0001;

n := 0;
a := 1024;
WHILE a > 1 DO
    a := a / 2;
    n := n + 1;
END_WHILE;
Ok[11] := n = 10;

CASE n OF
    0..9: Ok[12] := FALSE;
    10: Ok[12] := TRUE;
ELSE
    Ok[12] := FALSE;
END_CASE;

Big := 100000;
Ok[13] := Big * 1000 = 100000000;
Ok[14] := (TRUE XOR FALSE) AND NOT FALSE;
r := 1.0;
Ok[15] := r / 4.0 = 0.25;

Passed := 0;
Failed := 0;
FailedMask := 0;
FOR i := 0 TO 15 DO
    IF Ok[i] THEN
        Passed := Passed + 1;
    ELSE
        Failed := Failed + 1;
        FailedMask := FailedMask OR SHL(One, i);
    END_IF;
END_FOR;

(* Extra load *)
FOR i := 1 TO LoadLoops DO
    Load := SIN(Load + INT_TO_REAL(i));
END_FOR;
END_PROGRAM
