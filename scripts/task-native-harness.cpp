// Offline execution test. This process never connects to a PLC or binds I/O.
#include "generated.hpp"
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <iostream>

strucpp::Configuration_CONFIG0 g_config;
static void require(bool condition, const char* message) {
    if (!condition) { std::cerr << message << "\n"; std::exit(1); }
}
int main(int argc, char** argv) {
    const bool reverse = argc > 1 && std::strcmp(argv[1], "reverse") == 0;
    require(strucpp::locatedVarsCount == 0, "Offline test must have no physical I/O");
    require(g_config.get_resource_count() == 1, "Expected one resource");
    auto* resources = g_config.get_resources();
    require(resources[0].task_count == 1, "Expected one task");
    auto& task = resources[0].tasks[0];
    require(task.program_count == 4, "Expected four program calls");
    require(task.interval_ns == 100000000LL, "Expected configured interval metadata");
    require(task.programs[0] == &g_config.RESETCYCLE, "Reset must be first");
    require(task.programs[1] == (reverse ? &g_config.LAST : &g_config.FIRST), "Incorrect first call");
    require(task.programs[2] == &g_config.MIDDLE, "Incorrect middle call");
    require(task.programs[3] == (reverse ? &g_config.FIRST : &g_config.LAST), "Incorrect last call");
    require(&g_config.FIRST != &g_config.LAST, "Program instances must be distinct");
    // Deterministic scan stepping, not an OS scheduler or a real-time timing test.
    for (int scan = 0; scan < 6; ++scan) {
        for (std::size_t call = 0; call < task.program_count; ++call) task.programs[call]->run();
        require(static_cast<int32_t>(g_config.FIRST.RUNS) == scan + 1, "First instance scan count");
        require(static_cast<int32_t>(g_config.LAST.RUNS) == scan + 1, "Last instance scan count");
        require(static_cast<int32_t>(g_config.RESETCYCLE.RUNS) == scan + 1, "Reset scan count");
        require(static_cast<int32_t>(g_config.MIDDLE.OBSERVED) == 12, "Middle must observe first append");
        require(static_cast<int32_t>(g_config.FIRST.OBSERVED) == (reverse ? 121 : 1), "First observation does not match call order");
        require(static_cast<int32_t>(g_config.LAST.OBSERVED) == (reverse ? 1 : 121), "Last observation does not match call order");
    }
    g_config.FIRST.run();
    require(static_cast<int32_t>(g_config.FIRST.RUNS) == 7, "First instance should advance independently");
    require(static_cast<int32_t>(g_config.LAST.RUNS) == 6, "Last instance state must stay independent");
    std::cout << "{\"scans\":6,\"first_runs\":7,\"last_runs\":6,\"reverse\":" << (reverse ? "true" : "false") << "}\n";
}
