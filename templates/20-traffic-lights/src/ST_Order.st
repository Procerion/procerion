(* What the sequences want: Mode the first ones, Stage the last three. *)
TYPE ST_Order :
STRUCT
    Flash : BOOL;                   (* yellow that flashes: give way as the signs say *)
    AllYellow : BOOL;               (* a warning before the signals begin *)
    Run : BOOL;
    Close : BOOL;                   (* everything to red, and then flash *)
    Main : BOOL;                    (* the main road, and people across the side road *)
    Left : BOOL;                    (* left turns from the main road *)
    Side : BOOL;                    (* the side road, and people across the main road *)
END_STRUCT
END_TYPE
