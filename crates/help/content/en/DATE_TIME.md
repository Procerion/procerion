---
title: Date and time functions (CONCAT_DATE, SPLIT_DT …)
category: functions
keys: CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD, SPLIT_DT, DAY_OF_WEEK, ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME, SUB_DT_DT
---
These functions build dates and times from numbers, take them apart again and calculate with them. `ADD_TIME`, `SUB_TIME`, `MUL_TIME`, `DIV_TIME` and `CONCAT_DATE_TOD` are there as well.

## Building and taking apart

- `CONCAT_DATE(year, month, day)` gives a `DATE`, `CONCAT_TOD(hour, minute, second, millisecond)` a `TOD`, `CONCAT_DT(year, month, day, hour, minute, second, millisecond)` a `DT`.
- `SPLIT_DATE(date, year, month, day)`, `SPLIT_TOD(tod, hour, minute, second, millisecond)` and `SPLIT_DT(dt, year, month, day, hour, minute, second, millisecond)` write the parts to the variables after the first argument.
- `DAY_OF_WEEK(date)`: 0 is Sunday, 6 Saturday.

## Calculating

- `ADD_TOD_TIME`, `SUB_TOD_TIME`: a time of day plus or minus a `TIME`; past midnight it goes round.
- `ADD_DT_TIME`, `SUB_DT_TIME`: a date and time plus or minus a `TIME`.
- `SUB_DATE_DATE`, `SUB_TOD_TOD`, `SUB_DT_DT`: the `TIME` between two of the same kind.

## Example

{{example DATE_TIME}}

## Notes

- The numbers may be any integer type.
- The SPLIT_ functions take their outputs in order or by name (`YEAR => y`), and an output may be a global variable (Procerion Runtime v0.34.0 or later). Call them as a statement; with names, the outputs you do not need may be left out.
- These functions come with the Procerion Runtime (v0.32.1 or later); a build for OpenPLC does not have them.
