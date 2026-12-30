(* The model's people: the share of each zone's seats in use, from the time of day. *)
FUNCTION FC_Presence : REAL
VAR_INPUT
    Zone : INT;                     (* 1 and 2 classrooms, 3 canteen, 4 offices *)
    H : REAL;                       (* [h] *)
END_VAR
FC_Presence := 0.0;
CASE Zone OF
    1, 2:
        IF (H >= 8.25 AND H < 10.0) OR (H >= 10.25 AND H < 11.25) OR (H >= 12.0 AND H < 14.75) THEN
            FC_Presence := 0.95;
        ELSIF H >= 10.0 AND H < 12.0 THEN
            FC_Presence := 0.1;
        END_IF;
        IF Zone = 2 AND H >= 13.0 THEN
            FC_Presence := 0.45 * FC_Presence;  (* half of the classes are out *)
        END_IF;
    3:
        IF H >= 11.25 AND H < 12.0 THEN
            FC_Presence := 0.9;
        ELSIF H >= 7.5 AND H < 15.0 THEN
            FC_Presence := 0.08;
        END_IF;
    4:
        IF H >= 7.5 AND H < 16.0 THEN
            FC_Presence := 0.8;
        END_IF;
ELSE
    FC_Presence := 0.0;
END_CASE;
END_FUNCTION
