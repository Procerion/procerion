(* @fields 50 *)
PROGRAM Main
VAR
(* @declare *)
    Take : BOOL;
    Refill : BOOL;
    Empty : BOOL;
    Stock : CTD;
(* @end *)
END_VAR
(* @insert *)
Stock(CD := Take, LD := Refill, PV := 50);
Empty := Stock.Q;
(* @end *)
END_PROGRAM
