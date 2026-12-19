TYPE TCounters :
STRUCT
    Count : INT;
    Ready : BOOL;
END_STRUCT
END_TYPE

TYPE TState :
STRUCT
    Enabled : BOOL;
    Name : STRING;
    Counters : TCounters;
END_STRUCT
END_TYPE

PROGRAM Main
VAR
    State : TState;
END_VAR

State.Enabled := TRUE;
State.Name := 'Jan';
State.Counters.Count := 1;
State.Counters.Ready := TRUE;
END_PROGRAM
