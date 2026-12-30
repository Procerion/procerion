(* The feedback, the blocks, and the two trains. *)
PROGRAM Dispatch
VAR_EXTERNAL
    Station : FB_Z21;
    Blocks : FB_BLOCKS;
    Rail : ST_Rail;
    Track : ST_Track;
    Order : ST_Order;
    Passenger : ST_Train;
    Goods : ST_Train;
    Lights : ST_Lights;
    WestFor : INT;
    EastFor : INT;
    GateWanted : BOOL;
    WestReady : BOOL;
    EastReady : BOOL;
    GateReady : BOOL;
    PlatformStop : TIME;
END_VAR
VAR
    Sensor : ARRAY[1..15] OF FB_FEEDBACK;
    One : FB_TRAIN;
    Two : FB_TRAIN;
    Loco1 : FB_LOCO;
    Loco2 : FB_LOCO;
    RouteOne : ARRAY[1..16] OF INT := [1, 3, 4, 5, 6, 7];
    RouteTwo : ARRAY[1..16] OF INT := [2, 3, 4, 5, 6, 7];
    StopsOne : ARRAY[1..16] OF TIME;
    StopsTwo : ARRAY[1..16] OF TIME;
    HasEnd : ARRAY[1..32] OF BOOL := [TRUE, TRUE, FALSE, TRUE, TRUE, TRUE];
    Held : ARRAY[1..32] OF BOOL;
    Halt : BOOL;
    I : INT;
END_VAR

(* Module 1: inputs 1 to 7 are the blocks. Module 2: 1 to 5 the ends of the blocks 1, 2, 4, 5 and 6, then the contacts
   of the west and the east points, and the barriers. The barriers and the ends need no delay. *)
FOR I := 1 TO 7 DO
    Sensor[I](Station := Station, Module := 1, Input := I, OffDelay := T#800ms);
    Track.Occupied[I] := Sensor[I].Occupied;
END_FOR;
FOR I := 8 TO 15 DO
    Sensor[I](Station := Station, Module := 2, Input := I - 7, OffDelay := T#0s);
END_FOR;
Track.AtEnd[1] := Sensor[8].Occupied;
Track.AtEnd[2] := Sensor[9].Occupied;
Track.AtEnd[4] := Sensor[10].Occupied;
Track.AtEnd[5] := Sensor[11].Occupied;
Track.AtEnd[6] := Sensor[12].Occupied;
Track.WestToA := Sensor[13].Occupied;
Track.EastToA := Sensor[14].Occupied;
Track.BarrierDown := Sensor[15].Occupied;

Held[3] := NOT EastReady;
Held[5] := NOT GateReady;
Held[7] := NOT WestReady;
Blocks(Occupied := Track.Occupied, Held := Held, Clear := Order.Forget);
Halt := NOT Rail.Good;
StopsOne[1] := PlatformStop;
StopsTwo[1] := T#4s;
One(Blocks := Blocks, Number := 1, Place := Order.Place, Run := Order.Run, Halt := Halt, Route := RouteOne, StopFor := StopsOne,
    HasEnd := HasEnd, AtEnd := Track.AtEnd, Cruise := Passenger.Cruise, Patience := T#40s);
Two(Blocks := Blocks, Number := 2, Place := Order.Place, Run := Order.Run, Halt := Halt, Route := RouteTwo, StopFor := StopsTwo,
    HasEnd := HasEnd, AtEnd := Track.AtEnd, Cruise := Goods.Cruise, Patience := T#40s);
EastFor := Blocks.Owner[3];
WestFor := Blocks.Owner[7];
(* The barriers go down when a train gets the curve before the crossing, so it need not slow down. *)
GateWanted := Blocks.Owner[4] <> 0 OR Blocks.Owner[5] <> 0;

(* A handset may drive while the way is free; where the train must stand, the program takes it. F0 is the light, F2 the
   whistle, at the crossing. *)
Loco1(Station := Station, Enable := NOT Passenger.ByHand OR One.Speed <= 0.0, Address := Passenger.Address, Speed := One.Speed,
      Ramp := SEL(Passenger.ByHand, 25.0, 60.0), Functions := BOOL_TO_DWORD(Order.Run) OR SHL(BOOL_TO_DWORD(One.Block = 4 AND Track.AtEnd[4]), 2));
Loco2(Station := Station, Enable := NOT Goods.ByHand OR Two.Speed <= 0.0, Address := Goods.Address, Speed := Two.Speed,
      Ramp := SEL(Goods.ByHand, 25.0, 60.0), Functions := BOOL_TO_DWORD(Order.Run) OR SHL(BOOL_TO_DWORD(Two.Block = 4 AND Track.AtEnd[4]), 2));

Passenger.Order := One.Speed;
Passenger.Speed := Loco1.ActualSpeed;
Passenger.Block := One.Block;
Passenger.NextBlock := One.NextBlock;
Passenger.Placed := One.Placed;
Passenger.Waiting := One.Waiting;
Passenger.InStation := One.InStation;
Passenger.Home := One.Home;
Passenger.Late := One.Late;
Passenger.Obstacle := One.Obstacle;
Passenger.Rounds := One.Rounds;
Passenger.Go := EastFor = 1 AND EastReady AND Rail.Good;
Goods.Order := Two.Speed;
Goods.Speed := Loco2.ActualSpeed;
Goods.Block := Two.Block;
Goods.NextBlock := Two.NextBlock;
Goods.Placed := Two.Placed;
Goods.Waiting := Two.Waiting;
Goods.InStation := Two.InStation;
Goods.Home := Two.Home;
Goods.Late := Two.Late;
Goods.Obstacle := Two.Obstacle;
Goods.Rounds := Two.Rounds;
Goods.Go := EastFor = 2 AND EastReady AND Rail.Good;
END_PROGRAM
