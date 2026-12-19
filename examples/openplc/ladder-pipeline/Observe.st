PROGRAM Observe
VAR_EXTERNAL
    Enable : BOOL;
    ResetCount : BOOL;
    Measured : INT;
    Threshold : INT;
    CountValue : INT;
    Elapsed : TIME;
    Lamp : BOOL;
    Phase : INT;
END_VAR
VAR
    WatchPhase : INT;
    WatchEnable : BOOL;
    WatchReset : BOOL;
    WatchMeasured : INT;
    WatchThreshold : INT;
    WatchCount : INT;
    WatchElapsed : TIME;
    WatchLamp : BOOL;
END_VAR
WatchPhase := Phase;
WatchEnable := Enable;
WatchReset := ResetCount;
WatchMeasured := Measured;
WatchThreshold := Threshold;
WatchCount := CountValue;
WatchElapsed := Elapsed;
WatchLamp := Lamp;
END_PROGRAM
