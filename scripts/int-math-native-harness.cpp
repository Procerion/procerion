// Offline execution of generated INT arithmetic. No scheduler, network or I/O.
#include "generated.hpp"
#include <cstdint>
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    if (strucpp::locatedVarsCount != 0) return 1;
    for (int scan = 0; scan < 3; ++scan) {
        g_config.MAININSTANCE.run();
        if (static_cast<int16_t>(g_config.MAININSTANCE.RESULT) != 120) return 2;
    }
    std::cout << "INT math: (20 + 22 - 2) * 3 = 120 across 3 manual scans\n";
}
