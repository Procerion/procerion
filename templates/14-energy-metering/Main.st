(* Energy metering: three kinds of meters on three serial ports of the PLC.

   1. The electricity meter's HAN port (AMS) through a HAN level converter (for example Relay
      PW001G) on a USB adapter: receive only, 2400 baud 8E1 for Aidon and Kaifa, 2400 8N1 for
      Kamstrup. The meter sends power every 2 s and energy every hour.
   2. Heat, water and gas meters on M-Bus through a master level converter (for example Relay
      PW20) on a second USB adapter: 2400 baud 8E1, read every minute at primary addresses
      MbusAddresses[1..MbusCount].
   3. A Modbus RTU energy meter on the PLC's own RS-485 port: here the layout of an Eastron
      SDM630 (unit 1, 9600 baud 8N1, total power as a REAL at input register 52, imported energy
      at 72, high word first). Check the addresses and the word order in your meter's data sheet.

   4. An EV charger, here a Vestel EVC04 (also sold as Malmbergs EVC04, 1-phase 32 A) over Modbus
      TCP, charged with what GridLimitKW leaves after the rest of the house (from the HAN
      meter); FallbackKW only while the meter is quiet or the charger is offline. Set its
      address and turn on Modbus TCP in the charger. Only one Modbus master may talk to it.

   Set the port names to what the PLC has (Linux: /dev/serial, /dev/ttyUSB0 …; Windows: COM3 …)
   and the RS-485 mode of the PLC's own port in its web pages.

   Watch: GridPower, GridEnergy, HanOk, HeatEnergy, HeatPower, WaterVolume, MbusOk,
   SubPower, SubEnergy, SubOk, Charger.Online, Charger.CarConnected, Charger.State,
   Charger.PowerKW, Charger.WrittenA, Allocation.AvailableKW, and the blocks (Han, Mbus, Sub,
   Charger, Allocation) for the details. *)
PROGRAM Main
VAR
    (* 1. HAN *)
    HanPort : FB_SERIAL_PORT;
    HanFrame : FB_HAN_FRAME;
    Han : FB_HAN_DECODE;
    HanQuiet : TON;
    (* 2. M-Bus *)
    MbusPort : FB_SERIAL_PORT;
    Mbus : FB_MBUS_METERS;
    MbusAddresses : ARRAY[1..16] OF INT := [1, 2];
    MbusIds : ARRAY[1..16] OF DWORD;
    MbusCount : INT := 2;
    (* 3. Modbus energy meter *)
    SubPort : FB_SERIAL_PORT;
    Sub : FB_MODBUS_POLL;
    SubUnits : ARRAY[1..16] OF INT := [1, 1];
    SubFunctions : ARRAY[1..16] OF INT := [4, 4];
    SubAddresses : ARRAY[1..16] OF DINT := [52, 72];
    SubQuantities : ARRAY[1..16] OF INT := [2, 2];
    SubOffsets : ARRAY[1..16] OF INT := [0, 2];
    (* What the meters say *)
    GridPower : REAL;       (* W, imported minus exported *)
    GridEnergy : LREAL;     (* kWh imported *)
    HanOk : BOOL;
    HeatPower : LREAL;      (* kW, meter 1 *)
    HeatEnergy : LREAL;     (* kWh, meter 1 *)
    WaterVolume : LREAL;    (* m³, meter 2 *)
    MbusOk : BOOL;
    SubPower : REAL;        (* W *)
    SubEnergy : REAL;       (* kWh *)
    SubOk : BOOL;
    (* 4. EV charger *)
    Charger : FB_VESTEL_EVC04;
    Allocation : FB_EV_POWER_ALLOCATION;
    GridLimitKW : REAL := 13.0;   (* what the main fuse allows, with a margin *)
    CarConnected : ARRAY[1..8] OF BOOL;
    ChargerKW : ARRAY[1..8] OF REAL;
    ChargerPhases : ARRAY[1..8] OF INT := [1];
    ChargerMinA : ARRAY[1..8] OF REAL;
    ChargerMaxA : ARRAY[1..8] OF REAL := [32.0];
    ChargerPriority : ARRAY[1..8] OF INT;
END_VAR

(* 1. HAN: frames out of the bytes, values out of the frames. *)
HanPort(Enable := TRUE, Port := '/dev/ttyUSB0', Baud := 2400, Parity := 2, DataBits := 8, StopBits := 1);
HanFrame(Data := HanPort.RxData, Count := HanPort.RxCount);
Han(Execute := HanFrame.FrameReady, Info := HanFrame.Info, InfoLength := HanFrame.InfoLength);
IF Han.Done THEN
    GridPower := Han.ActivePowerImport - Han.ActivePowerExport;
    IF Han.EnergyImport > 0.0 THEN
        GridEnergy := Han.EnergyImport;
    END_IF;
END_IF;
(* The meter is quiet when no message has come for 30 s. *)
HanQuiet(IN := NOT Han.Done, PT := T#30s);
HanOk := HanPort.Ready AND Han.Messages > 0 AND NOT HanQuiet.Q;

(* 2. M-Bus: the meters in turn, every minute. *)
MbusPort(Enable := TRUE, Port := '/dev/ttyUSB1', Baud := 2400, Parity := 2, DataBits := 8, StopBits := 1,
         Send := Mbus.Send, TxData := Mbus.TxData, TxCount := Mbus.TxCount);
Mbus(Enable := MbusPort.Ready, Count := MbusCount, Addresses := MbusAddresses, SecondaryIds := MbusIds,
     Interval := T#60s, RxData := MbusPort.RxData, RxCount := MbusPort.RxCount);
HeatPower := Mbus.Power[1];
HeatEnergy := Mbus.Energy[1];
WaterVolume := Mbus.Volume[2];
MbusOk := MbusPort.Ready AND NOT Mbus.Error AND Mbus.Rounds > 0;

(* 3. Modbus: power and energy every second. *)
SubPort(Enable := TRUE, Port := '/dev/serial', Baud := 9600, Parity := 0, DataBits := 8, StopBits := 1,
        Send := Sub.Send, TxData := Sub.TxData, TxCount := Sub.TxCount);
Sub(Enable := SubPort.Ready, Count := 2, Units := SubUnits, Functions := SubFunctions,
    Addresses := SubAddresses, Quantities := SubQuantities, Offsets := SubOffsets,
    Interval := T#1s, Baud := 9600, RxData := SubPort.RxData, RxCount := SubPort.RxCount);
IF Sub.Ok[1] THEN
    SubPower := MB_TO_REAL(Sub.In[0], Sub.In[1], FALSE);
END_IF;
IF Sub.Ok[2] THEN
    SubEnergy := MB_TO_REAL(Sub.In[2], Sub.In[3], FALSE);
END_IF;
SubOk := SubPort.Ready AND NOT Sub.Error AND Sub.Rounds > 0;

(* 4. EV charger: what the main fuse has left, the setpoint every second. *)
CarConnected[1] := Charger.CarConnected;
ChargerKW[1] := Charger.PowerKW;
Allocation(GridLimitKW := GridLimitKW, GridPowerKW := GridPower / 1000.0, GridValid := HanOk AND Charger.Online,
           FallbackKW := 3.7, Count := 1, Connected := CarConnected, ChargerKW := ChargerKW,
           Phases := ChargerPhases, MinCurrentA := ChargerMinA, MaxCurrentA := ChargerMaxA,
           Priority := ChargerPriority, RestartDelay := T#60s, CycleTime := T#100ms);  (* CycleTime = the task's cycle *)
Charger(Enable := TRUE, Address := 'tcp://192.0.2.50:502', CurrentA := Allocation.CurrentA[1],
        FailsafeCurrentA := 6, FailsafeTimeout := T#20s);
END_PROGRAM
