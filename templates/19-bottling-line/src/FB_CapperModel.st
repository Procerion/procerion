(* A cap that is screwed on: easy at first, and then the torque climbs. Only for the model. *)
FUNCTION_BLOCK FB_CapperModel
VAR_INPUT
    Clamp : BOOL;
    Spin : BOOL;
    CapThere : BOOL;                (* the hopper gave a cap *)
    Crooked : BOOL;
    Noise : REAL;                   (* -1 to 1 *)
    Seconds : REAL;                 (* since the last call *)
END_VAR
VAR_OUTPUT
    Angle : REAL;                   (* [turns] *)
    Torque : REAL;                  (* [Nm] *)
END_VAR
VAR
    Contact : REAL;                 (* where the cap meets the bottle [turns] *)
END_VAR
IF NOT Clamp THEN
    Angle := 0.0;
    Contact := SEL(Crooked, 1.0 + 0.03 * Noise, 0.47);
END_IF;
IF Clamp AND Spin THEN
    Angle := Angle + SEL(Angle < 0.8 AND Torque < 0.5, 1.25, 3.3) * Seconds;
END_IF;
Torque := 0.0;
IF Clamp AND CapThere THEN
    Torque := SEL(Spin, 0.0, 0.15 + 0.03 * Noise);
    IF Angle > Contact THEN
        Torque := Torque + SEL(Crooked, 11.0, 8.0) * (Angle - Contact);
    END_IF;
END_IF;
END_FUNCTION_BLOCK
