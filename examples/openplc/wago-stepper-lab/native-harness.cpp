#include "generated.hpp"
#include <cassert>
#include <cstdint>
#include <iostream>

int main() {
    strucpp::FB_LAB_STEPPER_PULSES sequence;
    std::int64_t time = 0;
    const auto scan = [&] {
        strucpp::__CURRENT_TIME_NS = time;
        sequence();
        time += 100000000;
    };

    sequence.RUN = true;
    for (int i = 0; i < 30; ++i) scan();
    assert(!bool(sequence.BUSY) && !bool(sequence.STEP));

    sequence.RUN = false;
    scan();
    sequence.RUN = true;
    sequence.REVERSE = true;
    sequence.STEPS = 8;
    scan();
    assert(bool(sequence.BUSY) && bool(sequence.DIRECTION));
    sequence.REVERSE = false;
    sequence.STEPS = 1;

    int rising = 0;
    int falling = 0;
    int last_edge_scan = 0;
    bool previous = false;
    for (int i = 1; i <= 250; ++i) {
        scan();
        const bool level = bool(sequence.STEP);
        assert(bool(sequence.DIRECTION));
        if (previous != level) {
            assert(i - last_edge_scan >= 10);
            last_edge_scan = i;
            if (level) ++rising;
            else ++falling;
        }
        previous = level;
    }
    assert(rising == 8 && falling == 8);
    assert(int(sequence.COMMANDEDSTEPS) == 8);
    assert(bool(sequence.DONE) && !bool(sequence.BUSY) && !bool(sequence.STEP));

    sequence.RUN = false;
    scan();
    assert(!bool(sequence.DIRECTION));
    sequence.RUN = true;
    sequence.STEPS = 0;
    scan();
    assert(bool(sequence.INVALIDSTEPS) && !bool(sequence.BUSY) && !bool(sequence.STEP));

    sequence.RUN = false;
    scan();
    sequence.RUN = true;
    sequence.STEPS = 33;
    scan();
    assert(bool(sequence.INVALIDSTEPS) && !bool(sequence.BUSY) && !bool(sequence.STEP));

    sequence.RUN = false;
    scan();
    sequence.RUN = true;
    sequence.STEPS = 32;
    scan();
    for (int i = 0; i < 20 && !bool(sequence.STEP); ++i) scan();
    assert(bool(sequence.STEP) && int(sequence.COMMANDEDSTEPS) == 1);
    sequence.RUN = false;
    scan();
    assert(bool(sequence.ABORTED) && !bool(sequence.DONE) && !bool(sequence.STEP));
    assert(!bool(sequence.BUSY) && int(sequence.COMMANDEDSTEPS) == 1);

    sequence.RUN = true;
    sequence.STEPS = 1;
    scan();
    assert(!bool(sequence.ABORTED) && !bool(sequence.INVALIDSTEPS));
    for (int i = 0; i < 30; ++i) scan();
    assert(bool(sequence.DONE) && int(sequence.COMMANDEDSTEPS) == 1);
    std::cout << "PASS: startup, eight pulses, timing, latched inputs, count bounds, abort and restart\n";
}
