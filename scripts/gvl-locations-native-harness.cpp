// Offline I/O-image proof: no PLC connection or physical output writes.
#include "generated.hpp"
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using namespace strucpp;
    if (locatedVarsCount != 2) return 1;
    if (locatedVars[0].pointer != PULSE.value.raw_ptr()) return 2;
    if (locatedVars[1].pointer != FEEDBACK.value.raw_ptr()) return 3;
    auto* output = static_cast<bool*>(locatedVars[0].pointer);
    auto* input = static_cast<bool*>(locatedVars[1].pointer);
    for (int scan = 0; scan < 6; ++scan) {
        *input = scan % 2 == 0;
        g_config.MAININSTANCE.run();
        if (*output != (scan % 2 == 0)) return 4;
        if (ENABLE.read() != *input) return 5;
    }
    std::cout << "GVL runtime binding passed: 6 scans, shared input/output storage\n";
}
