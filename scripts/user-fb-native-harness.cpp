// Offline two-instance ST FB execution from FBD. No network, scheduler or I/O.
#include "generated.hpp"
#include <cstdint>
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    if (strucpp::locatedVarsCount != 0) return 1;
    if (&g_config.MAININSTANCE.N1_B3_FIRST_INSTANCE == &g_config.MAININSTANCE.N1_B4_SECOND_INSTANCE) return 2;
    for (int scan=1; scan<=5; ++scan) {
        g_config.MAININSTANCE.run();
        if (static_cast<int16_t>(g_config.MAININSTANCE.FIRSTRESULT) != scan) return 3;
        if (static_cast<int16_t>(g_config.MAININSTANCE.SECONDRESULT) != 2*scan) return 4;
    }
    std::cout << "Two ST FB instances preserved independent state across 5 manual scans\n";
}
