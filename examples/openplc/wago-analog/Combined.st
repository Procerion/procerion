(* @procerion-source {"object":0,"source":"AcceptanceSignals"} *)
VAR_GLOBAL
 SharedST, SharedFBD : BOOL;
 PhysicalOutput AT %QX0.0 : BOOL;
END_VAR

(* @procerion-end-source *)
(* @procerion-source {"object":null,"source":"Entry program"} *)
PROGRAM Main
VAR
 AnalogRaw0 AT %IW0 : INT;
 AnalogRaw1 AT %IW1 : INT;
 AnalogRaw2 AT %IW2 : INT;
 AnalogRaw3 AT %IW3 : INT;
 AnalogRaw4 AT %IW4 : INT;
 AnalogRaw5 AT %IW5 : INT;
 PhysicalInput AT %IX1.0 : BOOL;
 PhysicalInput2 AT %IX2.0 : BOOL;
 StObserved : BOOL;
 StObserved2 : BOOL;
END_VAR
VAR_EXTERNAL
 SharedST : BOOL;
END_VAR
StObserved := PhysicalInput;
StObserved2 := PhysicalInput2;
SharedST := StObserved;
END_PROGRAM

(* @procerion-end-source *)

(* @procerion-source {"object":1,"source":"AcceptanceFBD"} *)
PROGRAM AcceptanceFBD
VAR_EXTERNAL
 SharedST, SharedFBD : BOOL;
END_VAR

VAR
    N1_B1_FromST : BOOL := FALSE;
    N1_B2_ToLD : BOOL := FALSE;
END_VAR
(* Network 1 *)
N1_B1_FromST := SharedST;
N1_B2_ToLD := N1_B1_FromST;
SharedFBD := N1_B2_ToLD;
END_PROGRAM

(* @procerion-end-source *)

(* @procerion-source {"object":2,"source":"AcceptanceLD"} *)
PROGRAM AcceptanceLD
VAR_EXTERNAL
 PhysicalOutput, SharedFBD : BOOL;
END_VAR

(* Ladder network 1 *)
PhysicalOutput := ((SharedFBD));
END_PROGRAM

(* @procerion-end-source *)

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#100ms, PRIORITY := 0);
PROGRAM MainInstance WITH MainTask : Main;
PROGRAM FbdInstance WITH MainTask : AcceptanceFBD;
PROGRAM LdInstance WITH MainTask : AcceptanceLD;
END_RESOURCE
END_CONFIGURATION
