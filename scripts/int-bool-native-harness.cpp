// Offline explicit BOOL/INT conversions. No network, scheduler or physical I/O.
#include "generated.hpp"
#include <cstdint>
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    if (strucpp::locatedVarsCount != 0) return 1;
    const int16_t values[] = {0,1,2,-1,-32768,32767};
    for (auto value : values) {
        g_config.MAININSTANCE.N1_B1_VALUE = value;
        g_config.MAININSTANCE.run();
        if (static_cast<bool>(g_config.MAININSTANCE.N1_B2_ASBOOL) != (value != 0)) return 2;
        if (static_cast<int16_t>(g_config.MAININSTANCE.RESULT) != (value != 0 ? 1 : 0)) return 3;
    }
    std::cout << "BOOL/INT conversions passed 6 zero/nonzero/signed/boundary cases\n";
}
