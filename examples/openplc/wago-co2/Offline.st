(* Standard WAGO 750-466 only: 4..20 mA = 0..32760, status in bits 0..2.
   Not for /000-003 or other formats. Ppm and Current_mA are usable only if Valid.
   TransportHealthy must come from an independent freshness/communication check;
   it defaults FALSE. A stable raw value alone cannot establish communication health.
   No retained last-good output. This block performs no network access. *)
FUNCTION_BLOCK FB_WAGO_750466_CO2
VAR_INPUT
    Raw : INT := 3;
    TransportHealthy : BOOL := FALSE;
END_VAR
VAR_OUTPUT
    Ppm : REAL := 0.0;
    Current_mA : REAL := 0.0;
    SignalValid : BOOL := FALSE;
    Valid : BOOL := FALSE;
    UnderRange : BOOL := FALSE;
    OverRange : BOOL := FALSE;
    FormatFault : BOOL := FALSE;
    StatusBits : INT := 0;
END_VAR
Ppm := 0.0;
Current_mA := 0.0;
StatusBits := Raw MOD 8;
UnderRange := (Raw >= 0) AND (StatusBits = 3);
OverRange := (Raw >= 0) AND (StatusBits = 1);
FormatFault := (Raw < 0) OR (Raw > 32761)
    OR ((StatusBits <> 0) AND NOT UnderRange AND NOT OverRange);
SignalValid := (Raw >= 0) AND (Raw <= 32760) AND (StatusBits = 0);
Valid := SignalValid AND TransportHealthy;
IF Valid THEN
    Ppm := INT_TO_REAL(Raw) * (2000.0 / 32760.0);
    Current_mA := 4.0 + INT_TO_REAL(Raw) * (16.0 / 32760.0);
END_IF;
END_FUNCTION_BLOCK

PROGRAM CO2Example
VAR
    Raw : INT := 3;
    TransportHealthy : BOOL := FALSE;
    CO2 : FB_WAGO_750466_CO2;
    CO2_ppm : REAL;
    CO2_Valid : BOOL;
END_VAR
CO2(Raw := Raw, TransportHealthy := TransportHealthy);
CO2_ppm := CO2.Ppm;
CO2_Valid := CO2.Valid;
END_PROGRAM
