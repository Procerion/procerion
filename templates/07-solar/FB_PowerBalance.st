FUNCTION_BLOCK FB_PowerBalance
VAR_INPUT
    PvPowerKw, LoadPowerKw : REAL;
END_VAR
VAR_OUTPUT
    SelfConsumptionKw, ImportKw, ExportKw : REAL;
END_VAR

// Negative readings are treated as zero. Outputs are calculated values only.
IF PvPowerKw < 0.0 THEN
    ExportKw := 0.0;
ELSE
    ExportKw := PvPowerKw;
END_IF;
IF LoadPowerKw < 0.0 THEN
    ImportKw := 0.0;
ELSE
    ImportKw := LoadPowerKw;
END_IF;
IF ExportKw < ImportKw THEN
    SelfConsumptionKw := ExportKw;
ELSE
    SelfConsumptionKw := ImportKw;
END_IF;
ExportKw := ExportKw - SelfConsumptionKw;
ImportKw := ImportKw - SelfConsumptionKw;
END_FUNCTION_BLOCK
