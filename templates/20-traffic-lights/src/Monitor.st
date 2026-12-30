(* Watches the lamps, apart from the programs that light them. 100 ms, and last. *)
PROGRAM Monitor
VAR
    Greens : FB_ConflictMonitor;
    Dark : TON;                     (* a lamp needs a moment *)
END_VAR
Greens(Main := Sens.Lit.MainGreen, Left := Sens.Lit.LeftGreen, Side := Sens.Lit.SideGreen, WalkSide := Sens.Lit.WalkSideGreen, WalkMain := Sens.Lit.WalkMainGreen);
GreenConflict := Greens.Conflict;
Dark(IN := Out.MainRed AND NOT Sens.Lit.MainRed OR Out.LeftRed AND NOT Sens.Lit.LeftRed OR Out.SideRed AND NOT Sens.Lit.SideRed
    OR Out.WalkSideRed AND NOT Sens.Lit.WalkSideRed OR Out.WalkMainRed AND NOT Sens.Lit.WalkMainRed, PT := T#1s);
RedMissing := Dark.Q;
END_PROGRAM
