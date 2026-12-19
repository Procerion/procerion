// Offline mixed ST/FBD task test. No PLC connection, scheduler or physical I/O.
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
    const bool early = argc > 1 && std::strcmp(argv[1], "early-reader") == 0;
    require(strucpp::locatedVarsCount == 0, "Expected no physical I/O");
    require(g_config.get_resource_count() == 1, "Expected one resource");
    auto& resource = g_config.get_resources()[0];
    require(resource.task_count == 1, "Expected one task");
    auto& task = resource.tasks[0];
    require(task.program_count == 3, "Expected three calls");
    require(task.programs[0] == &g_config.WRITER, "Writer must be first");
    require(task.programs[1] == (early ? static_cast<strucpp::ProgramBase*>(&g_config.READER) : static_cast<strucpp::ProgramBase*>(&g_config.LOGIC)), "Incorrect second call");
    for (int scan = 0; scan < 6; ++scan) {
        for (std::size_t call = 0; call < task.program_count; ++call) task.programs[call]->run();
        const bool output = scan % 2 == 1;
        const bool observed = early ? (scan > 0 && scan % 2 == 0) : output;
        require(static_cast<int32_t>(g_config.WRITER.RUNS) == scan + 1, "ST writer must execute every scan");
        require(static_cast<bool>(g_config.LOGIC.N1_B3_LAMP) == output, "FBD NOT output is incorrect");
        require(static_cast<bool>(g_config.READER.SEEN) == observed, "ST reader did not observe expected FBD value");
        require(static_cast<int32_t>(g_config.READER.TRUECOUNT) == (early ? scan / 2 : (scan + 1) / 2), "Incorrect reader true count");
    }
    std::cout << "{\"scans\":6,\"mixed_fbd\":true,\"early_reader\":" << (early ? "true" : "false") << "}\n";
}
