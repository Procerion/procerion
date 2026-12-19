FUNCTION_BLOCK FB_Blinker
VAR_INPUT
    Enable : BOOL;
    Period : TIME := T#1S;
END_VAR
VAR_OUTPUT
    Light : BOOL;
END_VAR
VAR
    Timer : TON;
END_VAR
Timer(IN := Enable AND NOT Timer.Q, PT := Period / 2);
IF Timer.Q THEN
    Light := NOT Light;
END_IF;
IF NOT Enable THEN
    Light := FALSE;
END_IF;
END_FUNCTION_BLOCK
