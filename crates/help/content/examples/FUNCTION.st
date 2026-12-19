FUNCTION Scale : REAL
VAR_INPUT
    Raw : INT;
    RawMax : INT;
    Low : REAL;
    High : REAL;
END_VAR
IF RawMax <= 0 THEN
    Scale := Low;
    RETURN;
END_IF;
Scale := Low + (High - Low) * INT_TO_REAL(Raw) / INT_TO_REAL(RawMax);
END_FUNCTION
