PROGRAM Main
VAR
    Demo : FB_PowerBalance;
    PvPowerKw : REAL := 4.0;
    LoadPowerKw : REAL := 2.5;
    SelfConsumptionKw, ImportKw, ExportKw : REAL;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(PvPowerKw := PvPowerKw, LoadPowerKw := LoadPowerKw);
SelfConsumptionKw := Demo.SelfConsumptionKw;
ImportKw := Demo.ImportKw;
ExportKw := Demo.ExportKw;
END_PROGRAM
