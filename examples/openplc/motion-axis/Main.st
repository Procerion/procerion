(* Unmapped axis integration example. A drive adapter supplies feedback and
   consumes the selected command. Keep operation inputs neutral during mode changes. *)
PROGRAM MotionAxis
VAR
    AxisEnable, StopRequest, Reset : BOOL;
    SelectHome, SelectMove, SelectJog : BOOL;
    ExecuteHome, ExecuteMove, JogForward, JogReverse : BOOL;
    FeedbackValid, DriveReady, DriveHomed : BOOL;
    DriveIdle, DriveStopped, DriveBusy, DriveDone, DriveFault : BOOL;
    ActualPosition : REAL;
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
END_PROGRAM
