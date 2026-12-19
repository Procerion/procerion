// Offline INT comparisons. No network, scheduler or physical I/O.
#include "generated.hpp"
#include <cstdint>
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    if (strucpp::locatedVarsCount != 0) return 1;
    const int16_t cases[][2] = {{20,22},{22,22},{-5,-2},{32767,-32768}};
    for (const auto& values : cases) {
        const auto a = values[0], b = values[1];
        g_config.MAININSTANCE.N1_B1_A = a;
        g_config.MAININSTANCE.N1_B2_B = b;
        g_config.MAININSTANCE.run();
        if (static_cast<bool>(g_config.MAININSTANCE.EQRESULT) != (a == b)) return 2;
        if (static_cast<bool>(g_config.MAININSTANCE.NERESULT) != (a != b)) return 3;
        if (static_cast<bool>(g_config.MAININSTANCE.LTRESULT) != (a < b)) return 4;
        if (static_cast<bool>(g_config.MAININSTANCE.LERESULT) != (a <= b)) return 5;
        if (static_cast<bool>(g_config.MAININSTANCE.GTRESULT) != (a > b)) return 6;
        if (static_cast<bool>(g_config.MAININSTANCE.GERESULT) != (a >= b)) return 7;
    }
    std::cout << "INT comparisons: all 6 operators passed 4 signed/equal/boundary cases\n";
}
