PROGRAM Main
VAR
(* @declare *)
    Day : DATE;
    Weekday : INT;
    Year, Month, DayOfMonth : INT;
    Start : DT := DT#2025-05-22-23:59:30;
    Later : DT;
    Seconds : DINT;
(* @end *)
END_VAR
(* @insert *)
Day := CONCAT_DATE(2025, 5, 22);
Weekday := DAY_OF_WEEK(Day);
SPLIT_DATE(IN := Day, YEAR => Year, MONTH => Month, DAY => DayOfMonth);
Later := ADD_DT_TIME(Start, T#90s);
Seconds := TIME_TO_DINT(SUB_DT_DT(Later, Start)) / 1000;
(* @end *)
END_PROGRAM
