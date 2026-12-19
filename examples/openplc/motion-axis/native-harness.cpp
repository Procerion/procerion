#include "generated.hpp"
#include <cassert>
#include <iostream>
int main() {
    strucpp::Program_MOTIONAXIS axis;
    long long time = 0;
    const auto scan = [&] {
        strucpp::__CURRENT_TIME_NS = time;
        axis.run();
        time += 100000000;
        const int active = bool(axis.HOMECOMMAND) + bool(axis.MOVECOMMAND) + bool(axis.JOGCOMMAND);
        assert(active <= 1);
        assert(!bool(axis.STOPCOMMAND) || active == 0);
    };
    axis.AXISENABLE = true;
    axis.FEEDBACKVALID = true;
    axis.DRIVEREADY = true;
    axis.DRIVEIDLE = true;
    axis.DRIVESTOPPED = true;
    scan();
    axis.SELECTHOME = true; scan();
    axis.EXECUTEHOME = true; scan();
    assert(bool(axis.HOMECOMMAND));
    axis.DRIVEIDLE = false;
    axis.DRIVESTOPPED = false;
    axis.DRIVEBUSY = true; scan();
    axis.DRIVEBUSY = false;
    axis.DRIVEDONE = true;
    axis.DRIVEHOMED = true;
    axis.DRIVEIDLE = true;
    axis.DRIVESTOPPED = true; scan();
    assert(bool(axis.HOMING.DONE) && !bool(axis.HOMECOMMAND));
    axis.EXECUTEHOME = false;
    axis.SELECTHOME = false;
    axis.DRIVEDONE = false; scan(); scan();
    axis.SELECTMOVE = true; scan();
    axis.EXECUTEMOVE = true; scan();
    assert(bool(axis.MOVECOMMAND) && float(axis.VELOCITYCOMMAND) == 25.0f);
    axis.DRIVEIDLE = false;
    axis.DRIVESTOPPED = false;
    axis.DRIVEBUSY = true; scan();
    axis.STOPREQUEST = true; scan();
    assert(bool(axis.STOPCOMMAND) && bool(axis.POSITIONING.ABORTED));
    assert(float(axis.VELOCITYCOMMAND) == 0.0f);
    axis.STOPREQUEST = false; scan();
    assert(bool(axis.STOPCOMMAND));
    axis.DRIVESTOPPED = true;
    axis.DRIVEBUSY = false; scan();
    assert(!bool(axis.STOPCOMMAND) && !bool(axis.MOVECOMMAND));
    axis.DRIVEIDLE = true; scan();
    assert(!bool(axis.MOVECOMMAND));
    axis.EXECUTEMOVE = false;
    axis.SELECTMOVE = false; scan();
    axis.SELECTJOG = true; scan();
    axis.JOGFORWARD = true; scan();
    assert(bool(axis.JOGCOMMAND) && float(axis.VELOCITYCOMMAND) == 5.0f);
    axis.DRIVEIDLE = false;
    axis.DRIVESTOPPED = false;
    axis.SELECTMOVE = true; scan();
    assert(bool(axis.AXISMODE.CONFLICT) && !bool(axis.JOGCOMMAND));
    std::cout << "PASS: home, move, same-scan stop priority, no restart after stop and exclusive jog\n";
}
