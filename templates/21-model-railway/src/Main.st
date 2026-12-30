(* Supervision, twice a second: how it goes. *)
PROGRAM Main
VAR
    Reserved : ARRAY[1..7] OF BOOL; (* for the map: somebody has the block *)
    RoundsBefore : UDINT;
    HaltBefore : BOOL;
    ResetFigures : BOOL;            (* the HMI *)
    I : INT;
END_VAR
FOR I := 1 TO 7 DO
    Reserved[I] := Blocks.Owner[I] <> 0;
END_FOR;
(* H0 is 1:87: 1 cm/s is 3.13 km/h, and full speed 40 cm/s. *)
Passenger.ScaleSpeed := Passenger.Speed * 1.253;
Goods.ScaleSpeed := Goods.Speed * 1.253;
Passenger.StateText := FC_TrainText(Passenger, Rail.Good);
Goods.StateText := FC_TrainText(Goods, Rail.Good);
IF Passenger.Waiting AND Rail.Good THEN
    Passenger.Waited := Passenger.Waited + 0.5;
END_IF;
IF Goods.Waiting AND Rail.Good THEN
    Goods.Waited := Goods.Waited + 0.5;
END_IF;

Figures.Rounds := Passenger.Rounds + Goods.Rounds;
Figures.RoundsPerHour := Figures.RoundsPerHour + (7200.0 * UDINT_TO_REAL(Figures.Rounds - RoundsBefore) - Figures.RoundsPerHour) / 600.0;
RoundsBefore := Figures.Rounds;
IF Order.Run THEN
    Figures.ServiceFor := Figures.ServiceFor + 0.5 / 60.0;
END_IF;
IF Lights.Fault AND NOT HaltBefore THEN
    Figures.StopsForFault := Figures.StopsForFault + 1;
END_IF;
HaltBefore := Lights.Fault;
Figures.MostCurrent := MAX(Figures.MostCurrent, Rail.Current);
IF ResetFigures THEN
    ResetFigures := FALSE;
    Passenger.Waited := 0.0;
    Goods.Waited := 0.0;
    Figures.ServiceFor := 0.0;
    Figures.StopsForFault := 0;
    Figures.MostCurrent := 0.0;
END_IF;
END_PROGRAM
