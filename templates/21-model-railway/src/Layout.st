(* The simulated railway: a command station, two trains, points and barriers. It only knows what the real
   ones would: the messages, and the PLC's outputs. With Simulated FALSE it does nothing. *)
PROGRAM Layout
VAR_EXTERNAL
    Simulated : BOOL;
    Station : FB_Z21;
    AnswerData : ARRAY[0..255] OF BYTE;
    AnswerCount : INT;
    Goods : ST_Train;
    Lights : ST_Lights;
    Scene : ST_Scene;
END_VAR
VAR
    Command : FB_Z21_SIM;
    One : FB_TrackModel := (Track := 1, Length := 70.0);
    Two : FB_TrackModel := (Track := 2, Length := 90.0);
    WestAt : REAL;                  (* 0 towards A, 1 towards B *)
    EastAt : REAL;
    BarrierAt : REAL;               (* 0 up, 1 down *)
    WrongWay : BOOL;                (* a train runs into points that lie the other way: a short circuit *)
    Shared : BOOL;                  (* two trains in a block: must never happen *)
    Bits1 : BYTE;
    Bits2 : BYTE;
    Weight : BYTE;
    Taken : BOOL;
    I : INT;
END_VAR
AnswerCount := 0;
IF NOT Simulated THEN
    RETURN;
END_IF;

One(Percent := Command.Percent[1], PutHome := Scene.PutHome);
Two(Percent := Command.Percent[2], PutHome := Scene.PutHome);

(* The motors of the points take a third of a second, the barriers two seconds. *)
IF Command.Points[0] <> 0 THEN
    WestAt := LIMIT(0.0, WestAt + SEL(Command.Points[0] = 1, -0.06, 0.06), 1.0);
END_IF;
IF Command.Points[1] <> 0 AND NOT Scene.PointsStuck THEN
    EastAt := LIMIT(0.0, EastAt + SEL(Command.Points[1] = 1, -0.06, 0.06), 1.0);
END_IF;
BarrierAt := LIMIT(0.0, BarrierAt + SEL(Lights.Barrier AND NOT Scene.BarrierStuck, -0.01, 0.01), 1.0);
WrongWay := One.InBlock[7] AND WestAt > 0.5 OR Two.InBlock[7] AND WestAt < 0.5 OR One.InBlock[3] AND EastAt > 0.5 OR Two.InBlock[3] AND EastAt < 0.5;

(* The feedback modules: 1 has the blocks, 2 the ends of blocks and the contacts. *)
Bits1 := 0;
Weight := 1;
Shared := FALSE;
FOR I := 1 TO 7 DO
    Shared := Shared OR One.InBlock[I] AND Two.InBlock[I];
    Taken := One.InBlock[I] OR Two.InBlock[I] OR I = 6 AND Scene.Carriage;
    IF Taken THEN
        Bits1 := Bits1 OR Weight;
    END_IF;
    Weight := SHL(Weight, 1);
END_FOR;
Bits2 := BOOL_TO_BYTE(One.AtEnd[1]) OR SHL(BOOL_TO_BYTE(Two.AtEnd[2]), 1);
Weight := 4;
FOR I := 4 TO 6 DO
    IF One.AtEnd[I] OR Two.AtEnd[I] THEN
        Bits2 := Bits2 OR Weight;
    END_IF;
    Weight := SHL(Weight, 1);
END_FOR;
Bits2 := Bits2 OR SHL(BOOL_TO_BYTE(WestAt <= 0.0), 5) OR SHL(BOOL_TO_BYTE(EastAt <= 0.0), 6) OR SHL(BOOL_TO_BYTE(BarrierAt >= 1.0), 7);

Command(Send := Station.Send, TxData := Station.TxData, TxCount := Station.TxCount, Off := Scene.CableOut,
        Module1 := Bits1, Module2 := Bits2, ShortCircuit := Scene.ShortCircuit OR WrongWay, StopButton := Scene.StopButton,
        Current := 120 + SEL(Command.Power, 0, 180 + REAL_TO_INT(12.0 * (ABS(One.Speed) + ABS(Two.Speed)))),
        HandAddress := Goods.Address, HandSpeed := SEL(Goods.ByHand AND Goods.Order > 0.0, 0.0, Scene.HandSpeed));
AnswerData := Command.RxData;
AnswerCount := Command.RxCount;
END_PROGRAM
