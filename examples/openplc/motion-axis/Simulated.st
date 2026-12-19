(* Unmapped axis integration example. A drive adapter supplies feedback and
   consumes the selected command. Keep operation inputs neutral during mode changes. *)
PROGRAM MotionAxisSim
VAR
    AxisEnable, StopRequest, Reset : BOOL;
    SelectHome, SelectMove, SelectJog : BOOL;
    ExecuteHome, ExecuteMove, JogForward, JogReverse : BOOL;
    FeedbackValid, DriveReady, DriveHomed : BOOL;
    DriveIdle, DriveStopped : BOOL := TRUE;
    DriveBusy, DriveDone, DriveFault : BOOL;
    ActualPosition : REAL := 20.0;
    AxisStage, DemoPhase, PhaseScans, StopScans : INT;
    DemoFault : BOOL;
    TargetPosition : REAL := 100.0;
    MoveSpeed : REAL := 25.0;
    JogSpeed : REAL := 5.0;
    MinimumPosition : REAL := 0.0;
    MaximumPosition : REAL := 300.0;
    MaximumSpeed : REAL := 50.0;
    PositionTolerance : REAL := 0.1;

    StopAxis : FB_AXIS_STOP_COMMAND;
    AxisMode : FB_AXIS_MODE_ARBITER;
    Homing : FB_AXIS_HOME_COMMAND;
    Positioning : FB_AXIS_MOVE_ABSOLUTE;
    Jogging : FB_AXIS_JOG_COMMAND;

    StopCommand, HomeCommand, MoveCommand, JogCommand : BOOL;
    ReverseJog : BOOL;
    PositionCommand, VelocityCommand : REAL;
END_VAR

(* Repeat the demo automatically. All I/O is simulated in this program. *)
AxisEnable := NOT DemoFault;
FeedbackValid := TRUE;
DriveReady := TRUE;
SelectHome := FALSE;
SelectMove := FALSE;
SelectJog := FALSE;
ExecuteHome := FALSE;
ExecuteMove := FALSE;
JogForward := FALSE;
StopRequest := FALSE;
AxisStage := 0;

CASE DemoPhase OF
    0:
        PhaseScans := PhaseScans + 1;
        IF PhaseScans >= 15 THEN DemoPhase := 1; END_IF;
    1:
        AxisStage := 1;
        SelectHome := TRUE;
        IF AxisMode.HomePermit THEN DemoPhase := 2; END_IF;
    2:
        AxisStage := 1;
        SelectHome := TRUE;
        ExecuteHome := TRUE;
        IF Homing.Done THEN DemoPhase := 3; END_IF;
    3:
        IF AxisMode.Ready THEN DemoPhase := 4; END_IF;
    4:
        AxisStage := 2;
        SelectMove := TRUE;
        IF AxisMode.MovePermit THEN DemoPhase := 5; END_IF;
    5:
        AxisStage := 2;
        SelectMove := TRUE;
        ExecuteMove := TRUE;
        IF Positioning.Done THEN DemoPhase := 6; END_IF;
    6:
        IF AxisMode.Ready THEN DemoPhase := 7; END_IF;
    7:
        AxisStage := 3;
        SelectJog := TRUE;
        IF AxisMode.JogPermit THEN DemoPhase := 8; END_IF;
    8:
        AxisStage := 3;
        SelectJog := TRUE;
        JogForward := TRUE;
        IF ActualPosition >= 115.0 THEN
            PhaseScans := 0;
            DemoPhase := 9;
        END_IF;
    9:
        AxisStage := 4;
        StopRequest := TRUE;
        IF StopAxis.Stopped THEN
            PhaseScans := PhaseScans + 1;
            IF PhaseScans >= 15 THEN
                PhaseScans := 0;
                DemoPhase := 10;
            END_IF;
        END_IF;
    10:
        AxisStage := 5;
        PhaseScans := PhaseScans + 1;
        IF PhaseScans >= 40 THEN
            PhaseScans := 0;
            DemoPhase := 0;
        END_IF;
END_CASE;

StopAxis(StopRequest := StopRequest, Reset := Reset, FeedbackValid := FeedbackValid,
         DriveStopped := DriveStopped, DriveFault := DriveFault);
AxisMode(Enable := AxisEnable AND NOT StopAxis.MotionInhibit,
         FeedbackValid := FeedbackValid, DriveIdle := DriveIdle, DriveFault := DriveFault,
         HomeRequest := SelectHome, MoveRequest := SelectMove, JogRequest := SelectJog);

Homing(Enable := AxisMode.HomePermit, Execute := ExecuteHome, Reset := Reset,
       FeedbackValid := FeedbackValid, DriveReady := DriveReady, DriveBusy := DriveBusy,
       DriveDone := DriveDone, DriveFault := DriveFault);
Positioning(Enable := AxisMode.MovePermit, Execute := ExecuteMove, Reset := Reset,
            Position := TargetPosition, Velocity := MoveSpeed,
            MinPosition := MinimumPosition, MaxPosition := MaximumPosition,
            MaxVelocity := MaximumSpeed, Tolerance := PositionTolerance,
            FeedbackValid := FeedbackValid, DriveReady := DriveReady,
            DriveHomed := DriveHomed, DriveBusy := DriveBusy, DriveDone := DriveDone,
            DriveFault := DriveFault, ActualPosition := ActualPosition);
Jogging(Enable := AxisMode.JogPermit, JogForward := JogForward, JogReverse := JogReverse,
        FeedbackValid := FeedbackValid, DriveReady := DriveReady, DriveHomed := DriveHomed,
        DriveStopped := DriveStopped, DriveFault := DriveFault, ActualPosition := ActualPosition,
        MinPosition := MinimumPosition, MaxPosition := MaximumPosition,
        Velocity := JogSpeed, MaxVelocity := MaximumSpeed);

StopCommand := StopAxis.StopCommand;
HomeCommand := Homing.HomeCommand;
MoveCommand := Positioning.MoveCommand;
JogCommand := Jogging.JogCommand;
ReverseJog := Jogging.ReverseCommand;
PositionCommand := Positioning.PositionCommand;
VelocityCommand := 0.0;
IF MoveCommand THEN
    VelocityCommand := Positioning.VelocityCommand;
ELSIF JogCommand THEN
    VelocityCommand := Jogging.VelocityCommand;
END_IF;

(* Simulated drive feedback for the next 100 ms scan. *)
IF StopCommand THEN
    DriveBusy := FALSE;
    DriveDone := FALSE;
    IF NOT DriveStopped THEN
        StopScans := StopScans + 1;
        IF StopScans >= 8 THEN DriveStopped := TRUE; END_IF;
    END_IF;
ELSIF HomeCommand OR MoveCommand THEN
    StopScans := 0;
    IF NOT DriveDone THEN
        DriveBusy := TRUE;
        DriveStopped := FALSE;
        IF HomeCommand THEN
            ActualPosition := MAX(0.0, ActualPosition - 2.0);
            IF ActualPosition = 0.0 THEN DriveHomed := TRUE; END_IF;
        ELSE
            ActualPosition := MIN(PositionCommand, ActualPosition + VelocityCommand * 0.1);
        END_IF;
        IF (HomeCommand AND DriveHomed AND (ActualPosition = 0.0))
            OR (MoveCommand AND (ActualPosition = PositionCommand)) THEN
            DriveBusy := FALSE;
            DriveDone := TRUE;
            DriveStopped := TRUE;
        END_IF;
    END_IF;
ELSIF JogCommand THEN
    StopScans := 0;
    DriveStopped := FALSE;
    ActualPosition := ActualPosition + VelocityCommand * 0.1;
ELSE
    StopScans := 0;
    DriveDone := FALSE;
    DriveBusy := FALSE;
    DriveStopped := TRUE;
END_IF;
DriveIdle := DriveStopped AND NOT HomeCommand AND NOT MoveCommand AND NOT JogCommand AND NOT StopCommand;
DemoFault := StopAxis.Error OR Homing.Error OR Positioning.Error OR Jogging.Error OR AxisMode.Conflict;
IF DemoFault THEN
    AxisStage := 6;
END_IF;
END_PROGRAM
