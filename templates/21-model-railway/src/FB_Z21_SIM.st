(* Answers as a Z21 command station does, with the same bytes, so that all the rest of the program is the one
   that runs a real railway. It knows two locomotives, and turnouts 1 to 8. Only for the simulation. *)
FUNCTION_BLOCK FB_Z21_SIM
VAR_INPUT
    Send : BOOL;
    TxData : ARRAY[0..255] OF BYTE;
    TxCount : INT;
    Off : BOOL;                     (* no network: nothing comes in or out, but the trains drive on *)
    Module1 : BYTE;                 (* what the feedback modules see *)
    Module2 : BYTE;
    ShortCircuit : BOOL;
    StopButton : BOOL;
    Current : INT;                  (* [mA] *)
    HandAddress : INT;              (* a handset beside us *)
    HandSpeed : REAL;               (* [%] *)
END_VAR
VAR_OUTPUT
    RxData : ARRAY[0..255] OF BYTE;
    RxCount : INT;
    Power : BOOL;
    Stopped : BOOL;
    Short : BOOL;
    Address : ARRAY[1..2] OF INT;
    Percent : ARRAY[1..2] OF REAL;  (* what is sent in the rails; backwards is below zero *)
    Functions : ARRAY[1..2] OF DWORD;
    Points : ARRAY[0..7] OF INT;    (* 1 or 2 when it was ordered, from turnout 1 *)
END_VAR
VAR
    Before : BOOL;
    ButtonBefore : BOOL;
    HandBefore : REAL;
    Seen1 : BYTE;
    Seen2 : BYTE;
    Flags : INT;
    Speed : ARRAY[1..2] OF INT := [2(128)];
    Tell : ARRAY[1..2] OF BOOL;
    Data : ARRAY[0..19] OF BYTE;
    P : INT;
    L : INT;
    X : INT;
    I : INT;
    N : INT;
END_VAR

(* One message of the X-Bus: Count bytes of Data. *)
METHOD Say : BOOL
VAR_INPUT
    Count : INT;
END_VAR
VAR
    K : INT;
    Sum : BYTE;
END_VAR
Say := RxCount + Count + 5 <= 256;
IF Say THEN
    RxData[RxCount] := INT_TO_BYTE(Count + 5);
    RxData[RxCount + 1] := 0;
    RxData[RxCount + 2] := 16#40;
    RxData[RxCount + 3] := 0;
    Sum := 0;
    FOR K := 0 TO Count - 1 DO
        RxData[RxCount + 4 + K] := Data[K];
        Sum := Sum XOR Data[K];
    END_FOR;
    RxData[RxCount + 4 + Count] := Sum;
    RxCount := RxCount + Count + 5;
END_IF;
END_METHOD

(* Any other message. *)
METHOD SayPlain : BOOL
VAR_INPUT
    Header : BYTE;
    Count : INT;
END_VAR
VAR
    K : INT;
END_VAR
SayPlain := RxCount + Count + 4 <= 256;
IF SayPlain THEN
    RxData[RxCount] := INT_TO_BYTE(Count + 4);
    RxData[RxCount + 1] := 0;
    RxData[RxCount + 2] := Header;
    RxData[RxCount + 3] := 0;
    FOR K := 0 TO Count - 1 DO
        RxData[RxCount + 4 + K] := Data[K];
    END_FOR;
    RxCount := RxCount + Count + 4;
END_IF;
END_METHOD

(* The locomotive with this address; a new one gets a free place. *)
METHOD Find : INT
VAR_INPUT
    High : BYTE;
    Low : BYTE;
END_VAR
VAR
    A : INT;
END_VAR
A := (BYTE_TO_INT(High) MOD 64) * 256 + BYTE_TO_INT(Low);
Find := 0;
IF Address[1] = A THEN
    Find := 1;
ELSIF Address[2] = A THEN
    Find := 2;
ELSIF Address[1] = 0 THEN
    Find := 1;
ELSIF Address[2] = 0 THEN
    Find := 2;
END_IF;
IF Find > 0 THEN
    Address[Find] := A;
END_IF;
END_METHOD

METHOD SayPower : BOOL
VAR_INPUT
    What : BYTE;
END_VAR
Data[0] := 16#61;
Data[1] := What;
SayPower := Say(2);
END_METHOD

METHOD SayPoints : BOOL
VAR_INPUT
    Number : INT;
END_VAR
Data[0] := 16#43;
Data[1] := 0;
Data[2] := INT_TO_BYTE(Number);
Data[3] := INT_TO_BYTE(Points[LIMIT(0, Number, 7)]);
SayPoints := Say(4);
END_METHOD

RxCount := 0;
IF Send AND NOT Before AND NOT Off THEN
    P := 0;
    WHILE P + 4 <= TxCount DO
        L := BYTE_TO_INT(TxData[P]);
        IF L < 4 OR P + L > TxCount THEN
            EXIT;
        END_IF;
        X := BYTE_TO_INT(TxData[P + 2]);
        IF X = 16#50 THEN
            Flags := BYTE_TO_INT(TxData[P + 4]);
        ELSIF X = 16#85 THEN
            Data[0] := INT_TO_BYTE(Current MOD 256);
            Data[1] := INT_TO_BYTE(Current / 256);
            FOR I := 2 TO 15 DO
                Data[I] := 0;
            END_FOR;
            Data[4] := Data[0];
            Data[5] := Data[1];
            Data[6] := 34;
            Data[8] := 16#50;       (* 18.0 V in, and 16.1 V to the rails *)
            Data[9] := 16#46;
            Data[10] := 16#E4;
            Data[11] := 16#3E;
            Data[12] := BOOL_TO_BYTE(Stopped) OR SHL(BOOL_TO_BYTE(NOT Power), 1) OR SHL(BOOL_TO_BYTE(Short), 2);
            SayPlain(16#84, 16);
        ELSIF X = 16#81 THEN
            IF TxData[P + 4] = 0 THEN
                Seen1 := NOT Module1;
            END_IF;
        ELSIF X = 16#18 THEN
            Data[0] := 0;
            SayPlain(16#18, 1);
        ELSIF X = 16#40 THEN
            X := BYTE_TO_INT(TxData[P + 4]);
            IF X = 16#21 THEN
                Power := TxData[P + 5] = 16#81 AND NOT ShortCircuit;
                Stopped := FALSE;
                Short := FALSE;
                SayPower(BOOL_TO_BYTE(Power));
            ELSIF X = 16#80 THEN
                Stopped := TRUE;
                Data[0] := 16#81;
                Data[1] := 0;
                Say(2);
            ELSIF X = 16#E3 THEN
                N := Find(TxData[P + 6], TxData[P + 7]);
                IF N > 0 THEN
                    Tell[N] := TRUE;
                END_IF;
            ELSIF X = 16#E4 THEN
                N := Find(TxData[P + 6], TxData[P + 7]);
                IF N > 0 THEN
                    IF TxData[P + 5] = 16#F8 THEN
                        I := BYTE_TO_INT(TxData[P + 8]);
                        IF I >= 64 THEN
                            Functions[N] := Functions[N] OR SHL(DWORD#1, I MOD 64);
                        ELSE
                            Functions[N] := Functions[N] AND NOT SHL(DWORD#1, I);
                        END_IF;
                    ELSE
                        Speed[N] := BYTE_TO_INT(TxData[P + 8]);
                    END_IF;
                    Tell[N] := TRUE;
                END_IF;
            ELSIF X = 16#43 THEN
                SayPoints(BYTE_TO_INT(TxData[P + 6]));
            ELSIF X = 16#53 THEN
                I := BYTE_TO_INT(TxData[P + 7]) - 16#A7;
                IF Power AND (I = 1 OR I = 2) THEN
                    Points[LIMIT(0, BYTE_TO_INT(TxData[P + 6]), 7)] := I;
                    SayPoints(BYTE_TO_INT(TxData[P + 6]));
                END_IF;
            END_IF;
        END_IF;
        P := P + L;
    END_WHILE;
END_IF;
Before := Send;

(* What the station tells by itself. *)
IF ShortCircuit AND Power THEN
    Power := FALSE;
    Short := TRUE;
    IF NOT Off THEN
        SayPower(8);
    END_IF;
END_IF;
IF StopButton AND NOT ButtonBefore THEN
    Stopped := TRUE;
    IF NOT Off THEN
        Data[0] := 16#81;
        Data[1] := 0;
        Say(2);
    END_IF;
END_IF;
ButtonBefore := StopButton;
IF HandSpeed <> HandBefore THEN
    HandBefore := HandSpeed;
    IF HandSpeed > 0.0 THEN
        FOR I := 1 TO 2 DO
            IF Address[I] = HandAddress THEN
                Speed[I] := 129 + REAL_TO_INT(LIMIT(0.0, HandSpeed, 100.0) * 1.26);
                Tell[I] := TRUE;
            END_IF;
        END_FOR;
    END_IF;
END_IF;
IF NOT Off AND Flags MOD 2 = 1 THEN
    FOR N := 1 TO 2 DO
        IF Tell[N] THEN
            Tell[N] := FALSE;
            Data[0] := 16#EF;
            Data[1] := INT_TO_BYTE(Address[N] / 256 + SEL(Address[N] >= 128, 0, 192));
            Data[2] := INT_TO_BYTE(Address[N] MOD 256);
            Data[3] := 4;
            Data[4] := INT_TO_BYTE(Speed[N]);
            Data[5] := DWORD_TO_BYTE(SHL(Functions[N] AND 1, 4) OR (SHR(Functions[N], 1) AND 15));
            Data[6] := DWORD_TO_BYTE(SHR(Functions[N], 5) AND 255);
            Data[7] := 0;
            Data[8] := 0;
            Say(9);
        END_IF;
    END_FOR;
END_IF;
IF NOT Off AND Flags >= 2 AND (Module1 <> Seen1 OR Module2 <> Seen2) THEN
    FOR I := 0 TO 10 DO
        Data[I] := 0;
    END_FOR;
    Data[1] := Module1;
    Data[2] := Module2;
    IF SayPlain(16#80, 11) THEN
        Seen1 := Module1;
        Seen2 := Module2;
    END_IF;
END_IF;

FOR I := 1 TO 2 DO
    N := MAX(0, Speed[I] MOD 128 - 1);
    Percent[I] := SEL(Power AND NOT Stopped, 0.0, INT_TO_REAL(N) / 1.26);
    IF Speed[I] < 128 THEN
        Percent[I] := -Percent[I];
    END_IF;
END_FOR;
END_FUNCTION_BLOCK
