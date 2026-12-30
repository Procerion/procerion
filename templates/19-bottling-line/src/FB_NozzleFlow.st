(* Learns how much juice a nozzle gives in a second from the bottles it filled, and says how long the
   valve must be open. Each bottle is compared with its own filling time, so it does not matter that it
   is weighed long after. *)
FUNCTION_BLOCK FB_NozzleFlow
VAR_INPUT
    Weighed : BOOL;                 (* one call: a bottle from this nozzle *)
    Juice : REAL;                   (* what it held [g] *)
    Seconds : REAL;                 (* how long its valve was open *)
    Target : REAL;                  (* [g] *)
    Share : REAL := 0.3;            (* how much one bottle counts, 0 to 1 *)
END_VAR
VAR_OUTPUT
    Flow : REAL := 230.0;           (* [g/s] *)
    OpenFor : REAL;                 (* [s] *)
END_VAR
VAR
    Seen : REAL;
END_VAR
IF Weighed AND Seconds > 0.2 THEN
    Seen := Juice / Seconds;
    IF Seen > 60.0 AND Seen < 600.0 THEN    (* a fallen bottle says nothing about the nozzle *)
        Flow := Flow + LIMIT(0.0, Share, 1.0) * (Seen - Flow);
    END_IF;
END_IF;
OpenFor := Target / Flow;
END_FUNCTION_BLOCK
