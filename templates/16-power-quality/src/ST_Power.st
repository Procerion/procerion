(* The measured values, worked out over ten periods. *)
TYPE ST_Power :
STRUCT
    U1 : REAL;                      (* RMS voltage, phase to neutral [V] *)
    U2 : REAL;
    U3 : REAL;
    I1 : REAL;                      (* RMS current [A] *)
    I2 : REAL;
    I3 : REAL;
    ActiveKW : REAL;                (* active power, positive from the network [kW] *)
    ReactiveKvar : REAL;            (* reactive power of the fundamental, positive inductive [kvar] *)
    ApparentKVA : REAL;             (* [kVA] *)
    PowerFactor : REAL := 1.0;      (* active over apparent power *)
    CosPhi : REAL := 1.0;           (* of the fundamental *)
    Frequency : REAL := 50.0;       (* [Hz] *)
    ThdU : REAL;                    (* the highest of the phases [%] *)
    ThdI : REAL;
    FifthU : REAL;                  (* fifth harmonic of the voltage, the highest [%] *)
    SeventhU : REAL;
    Unbalance : REAL;               (* negative over positive sequence voltage [%] *)
    Readings : UDINT;               (* counts up with each new set *)
END_STRUCT
END_TYPE
