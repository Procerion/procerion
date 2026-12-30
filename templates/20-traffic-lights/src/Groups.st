(* The five signal groups, and the time between them. 100 ms. *)
PROGRAM Groups
VAR
    MinMain : REAL := 10.0;         (* shortest green [s] *)
    MinLeft : REAL := 5.0;          (* [s] *)
    MinSide : REAL := 6.0;          (* [s] *)
    WalkTime : REAL := 7.0;         (* green for people [s] *)
    ClearSide : REAL := 7.0;        (* flashes: across the side road, 8 m [s] *)
    ClearMain : REAL := 11.0;       (* flashes: across the main road, 13 m [s] *)
    Between : FB_Intergreen;
    MainLights : FB_SignalGroup;
    LeftLights : FB_SignalGroup;
    SideLights : FB_SignalGroup;
    WalkSideLights : FB_SignalGroup;
    WalkMainLights : FB_SignalGroup;
    Tick : INT;
END_VAR
Tick := (Tick + 1) MOD 10;
Blink := Tick < 5;

Between.State[1] := MainLights.State;
Between.State[2] := LeftLights.State;
Between.State[3] := SideLights.State;
Between.State[4] := WalkSideLights.State;
Between.State[5] := WalkMainLights.State;
Between.RedFor[1] := MainLights.RedFor;
Between.RedFor[2] := LeftLights.RedFor;
Between.RedFor[3] := SideLights.RedFor;
Between.RedFor[4] := WalkSideLights.RedFor;
Between.RedFor[5] := WalkMainLights.RedFor;
Between();

MainLights(Reset := NOT Order.Run, Wanted := Order.Main, MayStart := Between.MayStart[1], MinGreen := MinMain);
LeftLights(Reset := NOT Order.Run, Wanted := Order.Left, MayStart := Between.MayStart[2], MinGreen := MinLeft);
SideLights(Reset := NOT Order.Run, Wanted := Order.Side, MayStart := Between.MayStart[3], MinGreen := MinSide);
(* People go with the cars beside them. When others wait, only at the beginning of the green. *)
WalkSideLights(Reset := NOT Order.Run, Walk := TRUE, MayStart := Between.MayStart[4], MinGreen := WalkTime, EndTime := ClearSide,
    Wanted := AskSide AND MainLights.State > 0 AND Order.Main AND (MainLights.GreenFor < 5.0 OR NOT (LeftWaits OR SideWaits)));
WalkMainLights(Reset := NOT Order.Run, Walk := TRUE, MayStart := Between.MayStart[5], MinGreen := WalkTime, EndTime := ClearMain,
    Wanted := AskMain AND SideLights.State > 0 AND Order.Side AND SideLights.GreenFor < 5.0 AND NOT Sens.Ambulance);

MainRoad.Red := MainLights.Red;
MainRoad.Yellow := MainLights.Yellow;
MainRoad.Green := MainLights.Green;
MainRoad.State := MainLights.State;
MainRoad.GreenFor := MainLights.GreenFor;
MainRoad.RedFor := MainLights.RedFor;
LeftTurn.Red := LeftLights.Red;
LeftTurn.Yellow := LeftLights.Yellow;
LeftTurn.Green := LeftLights.Green;
LeftTurn.State := LeftLights.State;
LeftTurn.GreenFor := LeftLights.GreenFor;
LeftTurn.RedFor := LeftLights.RedFor;
SideRoad.Red := SideLights.Red;
SideRoad.Yellow := SideLights.Yellow;
SideRoad.Green := SideLights.Green;
SideRoad.State := SideLights.State;
SideRoad.GreenFor := SideLights.GreenFor;
SideRoad.RedFor := SideLights.RedFor;
WalkSide.Red := WalkSideLights.Red;
WalkSide.Green := WalkSideLights.Green;
WalkSide.State := WalkSideLights.State;
WalkSide.Steady := WalkSideLights.State = 2;
WalkSide.GreenFor := WalkSideLights.GreenFor;
WalkSide.RedFor := WalkSideLights.RedFor;
WalkMain.Red := WalkMainLights.Red;
WalkMain.Green := WalkMainLights.Green;
WalkMain.State := WalkMainLights.State;
WalkMain.Steady := WalkMainLights.State = 2;
WalkMain.GreenFor := WalkMainLights.GreenFor;
WalkMain.RedFor := WalkMainLights.RedFor;
AllAreRed := MainRoad.State = 0 AND LeftTurn.State = 0 AND SideRoad.State = 0 AND WalkSide.State = 0 AND WalkMain.State = 0;
END_PROGRAM
