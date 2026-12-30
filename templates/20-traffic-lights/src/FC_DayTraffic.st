(* How much of the busiest hour's traffic there is at a time of day, 0 to 1. Only for the model. *)
FUNCTION FC_DayTraffic : REAL
VAR_INPUT
    Hour : REAL;
END_VAR
IF Hour < 5.0 THEN
    FC_DayTraffic := 0.05;
ELSIF Hour < 7.5 THEN
    FC_DayTraffic := 0.05 + 0.95 * (Hour - 5.0) / 2.5;
ELSIF Hour < 8.5 THEN
    FC_DayTraffic := 1.0;
ELSIF Hour < 10.0 THEN
    FC_DayTraffic := 1.0 - 0.45 * (Hour - 8.5) / 1.5;
ELSIF Hour < 14.5 THEN
    FC_DayTraffic := 0.55;
ELSIF Hour < 16.0 THEN
    FC_DayTraffic := 0.55 + 0.45 * (Hour - 14.5) / 1.5;
ELSIF Hour < 17.0 THEN
    FC_DayTraffic := 1.0;
ELSE
    FC_DayTraffic := MAX(0.05, 1.0 - 0.95 * (Hour - 17.0) / 6.0);
END_IF;
END_FUNCTION
