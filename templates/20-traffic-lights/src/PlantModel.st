(* The model: cars in six lanes, people at two crossings, and the lamps. 100 ms. It gives Sens from Out.
   With a real junction, take it out and fill Sens from your inputs. *)
PROGRAM PlantModel
VAR
    East : FB_LaneModel;            (* the main road, from left to right on the map *)
    West : FB_LaneModel;
    LeftEast : FB_LaneModel;        (* turn left *)
    LeftWest : FB_LaneModel;
    South : FB_LaneModel;           (* the side road, downwards on the map *)
    North : FB_LaneModel;
    AcrossSide : FB_WalkModel;
    AcrossMain : FB_WalkModel;
    Chance : FB_Random;
    Luck : ARRAY[1..8] OF REAL;
    Share : REAL := 1.0;            (* of the busiest hour *)
    MainGo : BOOL;
    Free : BOOL;                    (* nobody on the main road: the side road may go when it flashes *)
    DayBefore : UDINT;
    I : INT;
END_VAR
IF Scene.NewDay <> DayBefore THEN
    DayBefore := Scene.NewDay;
    Hour := Scene.StartHour;
END_IF;
Hour := Hour + 0.1 / 3600.0;
IF Hour >= 24.0 THEN
    Hour := Hour - 24.0;
END_IF;
Share := SEL(Scene.FollowDay, 1.0, FC_DayTraffic(LREAL_TO_REAL(Hour)));
FOR I := 1 TO 8 DO
    Chance();
    Chance();
    Luck[I] := 0.5 + 0.5 * Chance.Y;
END_FOR;

(* The lamps, with their faults. *)
Sens.Lit := Out;
IF Scene.RedBroken THEN
    Sens.Lit.MainRed := FALSE;
END_IF;
IF Scene.RelayStuck THEN
    Sens.Lit.WalkMainGreen := TRUE;
END_IF;

(* The people see the lamps, and give way when they flash. *)
MainGo := Sens.Lit.MainGreen OR Order.Flash;
Free := Order.Flash AND NOT East.Near AND NOT West.Near;
East(Go := MainGo, Ends := Sens.Lit.MainYellow AND NOT Sens.Lit.MainRed, PerHour := Scene.MainFlow * Share, Chance := Luck[1], Bus := Scene.Bus);
West(Go := MainGo, Ends := Sens.Lit.MainYellow AND NOT Sens.Lit.MainRed, PerHour := Scene.MainFlow * Share, Chance := Luck[2]);
LeftEast(Go := Sens.Lit.LeftGreen OR Free, Ends := Sens.Lit.LeftYellow AND NOT Sens.Lit.LeftRed AND NOT Order.Flash, PerHour := Scene.LeftFlow * Share, Chance := Luck[3], Speed := 9.0);
LeftWest(Go := Sens.Lit.LeftGreen OR Free, Ends := Sens.Lit.LeftYellow AND NOT Sens.Lit.LeftRed AND NOT Order.Flash, PerHour := Scene.LeftFlow * Share, Chance := Luck[4], Speed := 9.0);
South(Go := Sens.Lit.SideGreen OR Free, Ends := Sens.Lit.SideYellow AND NOT Sens.Lit.SideRed AND NOT Order.Flash, PerHour := Scene.SideFlow * Share, Chance := Luck[5], Ambulance := Scene.Ambulance, Speed := 11.0);
North(Go := Sens.Lit.SideGreen OR Free, Ends := Sens.Lit.SideYellow AND NOT Sens.Lit.SideRed AND NOT Order.Flash, PerHour := Scene.SideFlow * Share, Chance := Luck[6], Speed := 11.0);
AcrossSide(Go := WalkSide.Steady AND Sens.Lit.WalkSideGreen OR Free, PerHour := Scene.WalkFlow * Share, Chance := Luck[7]);
AcrossMain(Go := WalkMain.Steady AND Sens.Lit.WalkMainGreen OR Free, PerHour := Scene.WalkFlow * Share, Chance := Luck[8]);

Sens.MainStop := East.AtStop OR West.AtStop;
Sens.MainFar := East.AtFar OR West.AtFar;
Sens.LeftStop := LeftEast.AtStop OR LeftWest.AtStop;
Sens.SideStop := (South.AtStop OR North.AtStop) AND NOT Scene.LoopBroken;
Sens.SideFar := (South.AtFar OR North.AtFar) AND NOT Scene.LoopBroken;
Sens.SideLoopFault := Scene.LoopBroken;
Sens.ButtonSide := AcrossSide.Button;
Sens.ButtonMain := AcrossMain.Button;
Sens.Bus := East.BusNear;
Sens.Ambulance := South.AmbulanceNear;

CountMain := East.Cars + West.Cars;
CountLeft := LeftEast.Cars + LeftWest.Cars;
CountSide := South.Cars + North.Cars;
CountWalk := AcrossSide.People + AcrossMain.People;
LossMain := East.WaitSum + West.WaitSum;
LossLeft := LeftEast.WaitSum + LeftWest.WaitSum;
LossSide := South.WaitSum + North.WaitSum;
LossWalk := AcrossSide.WaitSum + AcrossMain.WaitSum;
Figures.Queue := East.Queue + West.Queue + LeftEast.Queue + LeftWest.Queue + South.Queue + North.Queue;
Figures.BusWait := East.BusWait;
Figures.AmbulanceWait := South.AmbulanceWait;
END_PROGRAM
