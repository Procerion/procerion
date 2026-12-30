(* What a train does, in words. *)
FUNCTION FC_TrainText : STRING[40]
VAR_INPUT
    Train : ST_Train;
    Good : BOOL;
END_VAR
IF NOT Train.Placed THEN
    FC_TrainText := 'Nobody knows where it is';
ELSIF NOT Good THEN
    FC_TrainText := 'Stands without power';
ELSIF Train.Obstacle THEN
    FC_TrainText := 'Something is in the way';
ELSIF Train.Home THEN
    FC_TrainText := 'Is at home';
ELSIF Train.InStation THEN
    FC_TrainText := 'At the platform';
ELSIF Train.Waiting THEN
    FC_TrainText := 'Waits for the next block';
ELSIF Train.ByHand THEN
    FC_TrainText := 'Driven with the handset';
ELSE
    FC_TrainText := 'Drives';
END_IF;
END_FUNCTION
