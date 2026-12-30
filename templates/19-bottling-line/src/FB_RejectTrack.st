(* Follows the bad bottles from the checkweigher to the pusher by how far the belt has run, so the speed
   and a stop on the way do not matter. The eye in the bin must see each of them. *)
FUNCTION_BLOCK FB_RejectTrack
VAR_INPUT
    Bad : BOOL;                     (* one call: this bottle goes out *)
    Belt : LREAL;                   (* how far the belt has run [m] *)
    Distance : LREAL := 0.4;        (* to the pusher [m] *)
    Reach : LREAL := 0.03;          (* the pusher is out this far before and after [m] *)
    InBin : BOOL;                   (* the eye *)
    Clear : BOOL;
END_VAR
VAR_OUTPUT
    Push : BOOL;
    Missed : BOOL;                  (* one call: the bottle did not fall *)
    Pending : INT;
END_VAR
VAR
    Places : ARRAY[0..7] OF LREAL;  (* where the belt is when the bottle is at the pusher *)
    First : INT;
    Before : BOOL;
END_VAR
Missed := FALSE;
IF Clear THEN
    Pending := 0;
END_IF;
IF Bad AND Pending < 8 THEN
    Places[(First + Pending) MOD 8] := Belt + Distance;
    Pending := Pending + 1;
END_IF;
Push := FALSE;
IF Pending > 0 THEN
    Push := Belt >= Places[First] - Reach AND Belt <= Places[First] + Reach;
    IF InBin AND NOT Before AND Belt >= Places[First] - Reach OR Belt > Places[First] + Distance / 2.0 THEN
        Missed := NOT (InBin AND NOT Before);
        Push := FALSE;
        First := (First + 1) MOD 8;
        Pending := Pending - 1;
    END_IF;
END_IF;
Before := InBin;
END_FUNCTION_BLOCK
