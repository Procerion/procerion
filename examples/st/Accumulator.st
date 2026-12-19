FUNCTION_BLOCK Accumulator
VAR_INPUT
    Enable : BOOL;
    Step : INT;
END_VAR
VAR_OUTPUT
    Total : INT;
END_VAR
IF Enable THEN
    Total := Total + Step;
END_IF;
END_FUNCTION_BLOCK
