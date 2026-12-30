(* Model: a water tank in two layers. Charging takes water from the bottom and gives it back to the top;
   drawing takes it from the top and gives it back to the bottom. *)
FUNCTION_BLOCK FB_TankModel
VAR_INPUT
    Seconds : REAL;                 (* time gone since the last call *)
    Litres : REAL := 1000.0;
    ChargeFlow : REAL;              (* [m³/h] *)
    T_Charge : REAL;                (* [°C] *)
    DrawFlow : REAL;                (* [m³/h] *)
    T_Back : REAL;                  (* [°C] *)
    TopKW : REAL;                   (* heat straight to the top *)
    BottomKW : REAL;                (* a coil or a heater at the bottom *)
    T_Start : REAL := 40.0;         (* the first time [°C] *)
END_VAR
VAR_OUTPUT
    T_Top : REAL;
    T_Bottom : REAL;
END_VAR
VAR
    Top : LREAL;
    Bottom : LREAL;
    Started : BOOL;
    Layer : LREAL;                  (* litres of water in a layer *)
    Charged : LREAL;                (* litres since the last call *)
    Drawn : LREAL;
    Down : LREAL;                   (* litres from the top to the bottom *)
    Carried : LREAL;                (* what that water holds [l·K] *)
    NewTop : LREAL;
END_VAR
IF NOT Started THEN
    Started := TRUE;
    Top := REAL_TO_LREAL(T_Start);
    Bottom := Top - 3.0;
END_IF;
Layer := REAL_TO_LREAL(Litres) / 2.0;
Charged := REAL_TO_LREAL(ChargeFlow * Seconds / 3.6);
Drawn := REAL_TO_LREAL(DrawFlow * Seconds / 3.6);
Down := Charged - Drawn;
IF Down > 0.0 THEN
    Carried := Down * Top;
ELSE
    Carried := Down * Bottom;
END_IF;
NewTop := Top + (Charged * REAL_TO_LREAL(T_Charge) - Drawn * Top - Carried + REAL_TO_LREAL(TopKW * Seconds / 4.186)) / Layer;
Bottom := Bottom + (Drawn * REAL_TO_LREAL(T_Back) - Charged * Bottom + Carried + REAL_TO_LREAL(BottomKW * Seconds / 4.186)) / Layer;
Top := NewTop;
(* Warm water rises. *)
IF Bottom > Top THEN
    Top := (Top + Bottom) / 2.0;
    Bottom := Top;
END_IF;
T_Top := LREAL_TO_REAL(Top);
T_Bottom := LREAL_TO_REAL(Bottom);
END_FUNCTION_BLOCK
