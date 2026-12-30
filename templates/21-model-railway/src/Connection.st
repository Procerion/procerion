(* The messages to and from the command station: the real one over the network, or the simulated one. *)
PROGRAM Connection
VAR_EXTERNAL
    Simulated : BOOL;
    StationAddress : STRING[60];
    Station : FB_Z21;
    AnswerData : ARRAY[0..255] OF BYTE;
    AnswerCount : INT;
    Order : ST_Order;
    Rail : ST_Rail;
    StopNow : BOOL;
END_VAR
VAR
    Line : FB_SERIAL_PORT;
END_VAR
Line(Enable := NOT Simulated, Port := StationAddress, Send := Station.Send AND NOT Simulated, TxData := Station.TxData, TxCount := Station.TxCount);
IF Simulated THEN
    Station(Ready := TRUE, RxData := AnswerData, RxCount := AnswerCount, PowerOn := Order.PowerOn, PowerOff := Order.PowerOff, StopAll := Order.StopAll OR StopNow);
ELSE
    Station(Ready := Line.Ready, RxData := Line.RxData, RxCount := Line.RxCount, PowerOn := Order.PowerOn, PowerOff := Order.PowerOff, StopAll := Order.StopAll OR StopNow);
END_IF;
Rail.Online := Station.Online;
Rail.Power := Station.TrackPower;
Rail.Stopped := Station.Stopped;
Rail.Short := Station.ShortCircuit;
Rail.Good := Rail.Online AND Rail.Power AND NOT Rail.Stopped;
Rail.Current := INT_TO_REAL(Station.Current) / 1000.0;
Rail.Voltage := Station.TrackVoltage;
Rail.Temperature := Station.Temperature;
END_PROGRAM
