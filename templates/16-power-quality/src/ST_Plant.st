(* What is connected to the switchboard, and what the network does: written by the demo sequence or
   from the HMI, read by the model. Without the model these are only for the simulation. *)
TYPE ST_Plant :
STRUCT
    LoadKW : REAL := 24.0;          (* ordinary three-phase load [kW] *)
    LoadKvar : REAL := 14.0;        (* and its reactive power [kvar] *)
    MotorOn : BOOL;                 (* a motor of 37 kW, started direct on line *)
    RectifierA : REAL;              (* a drive with a six-pulse rectifier [A per phase] *)
    HeaterKW : REAL;                (* a heater between L1 and neutral [kW] *)
    SolarKW : REAL;                 (* the solar inverter's production [kW] *)
    FactorL1 : REAL := 1.0;         (* the network's voltage, 1.0 is nominal *)
    FactorL2 : REAL := 1.0;
    FactorL3 : REAL := 1.0;
    FlickerPercent : REAL;          (* 8.8 Hz variation of the voltage *)
    ShortCircuit : BOOL;            (* between L2 and neutral *)
    Frequency : REAL := 50.0;       (* [Hz] *)
END_STRUCT
END_TYPE
