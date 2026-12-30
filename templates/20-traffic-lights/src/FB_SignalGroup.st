(* The lights of one signal group. Cars: red, red and yellow, green, yellow, red. People: red, green,
   green that flashes, red. It begins only when MayStart says that everyone who crosses has left. *)
FUNCTION_BLOCK FB_SignalGroup
VAR_INPUT
    Reset : BOOL;                   (* red at once *)
    Wanted : BOOL;                  (* green; for people: one green is given *)
    MayStart : BOOL;
    Walk : BOOL;                    (* people *)
    MinGreen : REAL := 6.0;         (* [s] *)
    EndTime : REAL := 3.0;          (* yellow, or green that flashes: enough to get across [s] *)
    Seconds : REAL := 0.1;          (* since the last call *)
END_VAR
VAR_OUTPUT
    State : INT;                    (* 0 red, 1 red and yellow, 2 green, 3 ends *)
    Red : BOOL := TRUE;
    Yellow : BOOL;
    Green : BOOL;                   (* flashes by itself for people *)
    GreenFor : REAL;                (* [s] *)
    RedFor : REAL;                  (* [s] *)
END_VAR
VAR
    T : REAL;                       (* in this state [s] *)
    Before : INT;
END_VAR
T := T + Seconds;
IF Reset THEN
    State := 0;
    RedFor := 0.0;
ELSE
    CASE State OF
        0: IF Wanted AND MayStart THEN
               State := SEL(Walk, 1, 2);
           END_IF;
        1: IF T >= 0.95 THEN
               State := 2;
           END_IF;
        2: IF T >= MinGreen - 0.05 AND (Walk OR NOT Wanted) THEN
               State := 3;
           END_IF;
        3: IF T >= EndTime - 0.05 THEN
               State := 0;
           END_IF;
    ELSE
        State := 0;
    END_CASE;
END_IF;
IF State <> Before THEN
    T := 0.0;
    Before := State;
END_IF;
RedFor := SEL(State = 0, 0.0, RedFor + Seconds);
GreenFor := SEL(State = 2, 0.0, T);
Red := State <= 1;
Yellow := NOT Walk AND (State = 1 OR State = 3);
Green := State = 2 OR Walk AND State = 3 AND REAL_TO_INT(T * 10.0) MOD 10 < 5;
END_FUNCTION_BLOCK
