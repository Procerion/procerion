(* @procerion-source {"object":0,"source":"AcceptanceSignals"} *)
VAR_GLOBAL
 SharedST, SharedFBD : BOOL;
 PhysicalOutput AT %QX0.0 : BOOL;
END_VAR

(* @procerion-end-source *)
(* @procerion-source {"object":null,"source":"Entry program"} *)
PROGRAM Main
VAR
 PhysicalInput AT %IX1.0 : BOOL;
 StObserved : BOOL;
END_VAR
VAR_EXTERNAL
 SharedST : BOOL;
END_VAR
StObserved := PhysicalInput;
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
