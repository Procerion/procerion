(* K-bus test for the Procerion runtime on a WAGO PFC200 (io kind "kbus"), for the lab node
   at 192.168.10.90. Addresses come from the K-bus table the runtime prints at start (v0.3.4):
   modules with byte data (analog, special) take %IB0..%IB167 and %QB0..%QB95; the digital
   bits follow, packed in module order:
     Outputs %QB96..%QB100 (38 bits)
       Step 0..5    750-508 at positions 1, 2, 3 (2 DO each)   %QX96.0..%QX96.5
       Step 6..21   16 DO at position 20                       %QX96.6..%QX98.5
       Step 22..37  16 DO at position 21                       %QX98.6..%QX100.5
     Inputs %IB168..%IB172 (34 bits)
       750-508 diagnostics (2 bits each)   %IX168.0..%IX168.5
       4 DI at positions 4, 5, 6           %IX168.6..%IX170.1
       8 DI at position 11                 %IX170.2..%IX171.1
       8 DI at position 12                 %IX171.2..%IX172.1
   Walk = TRUE moves one output through all 38 digital outputs, one step every StepMs; Watch
   Step and Module to see which module should light. With Walk = FALSE, Out96..Out100 are
   written as set in Watch. Only digital outputs are written; the special modules' bytes stay 0.
   Set CycleMs to the MainTask interval (Task configuration). *)
PROGRAM Main
VAR
    CycleMs : INT := 10;
    StepMs : INT := 500;
    Walk : BOOL := TRUE;
    Step : INT := 0;
    Module : INT := 1;
    Elapsed : INT := 0;
    Scans : DINT := 0;

    Out96 AT %QB96 : BYTE;
    Out97 AT %QB97 : BYTE;
    Out98 AT %QB98 : BYTE;
    Out99 AT %QB99 : BYTE;
    Out100 AT %QB100 : BYTE;

    In168 AT %IB168 : BYTE;
    In169 AT %IB169 : BYTE;
    In170 AT %IB170 : BYTE;
    In171 AT %IB171 : BYTE;
    In172 AT %IB172 : BYTE;

    Diag1 AT %IX168.0 : BOOL;
    Diag2 AT %IX168.2 : BOOL;
    Diag3 AT %IX168.4 : BOOL;
    Di4_1 AT %IX168.6 : BOOL;
    Di5_1 AT %IX169.2 : BOOL;
    Di6_1 AT %IX169.6 : BOOL;
    Di11_1 AT %IX170.2 : BOOL;
    Di12_1 AT %IX171.2 : BOOL;

    Bit : BYTE;
    One : BYTE := 1;
END_VAR

Scans := Scans + 1;
IF CycleMs < 1 THEN
    CycleMs := 1;
END_IF;

IF Walk THEN
    Elapsed := Elapsed + CycleMs;
    IF Elapsed >= StepMs THEN
        Elapsed := 0;
        Step := Step + 1;
        IF Step >= 38 THEN
            Step := 0;
        END_IF;
    END_IF;
    IF Step < 6 THEN
        Module := 1 + Step / 2;
    ELSIF Step < 22 THEN
        Module := 20;
    ELSE
        Module := 21;
    END_IF;
    Bit := SHL(One, Step MOD 8);
    Out96 := 0;
    Out97 := 0;
    Out98 := 0;
    Out99 := 0;
    Out100 := 0;
    CASE Step / 8 OF
        0: Out96 := Bit;
        1: Out97 := Bit;
        2: Out98 := Bit;
        3: Out99 := Bit;
        4: Out100 := Bit;
    END_CASE;
END_IF;
END_PROGRAM
