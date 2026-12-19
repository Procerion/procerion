// Predetermined scan sequence for INT comparison -> CTU -> TON -> coil.
#include "generated.hpp"
#include <cassert>
#include <cstdint>
#include <iostream>
struct Scan {int ms; bool enable; int measured; bool reset; int count; bool lamp; int elapsed_ms;};
int main() {
  strucpp::Program_COMPARECHAIN program;
  program.LIMIT=10;
  const Scan scans[] = {
    {0,false,0,false,0,false,0},
    {100,true,9,false,0,false,0},
    {200,true,10,false,1,false,0},
    {300,true,11,false,1,false,0},
    {400,true,9,false,1,false,0},
    {500,true,10,false,2,false,0},
    {550,true,5,false,2,false,50},
    {600,true,5,false,2,true,100},
    {650,true,10,true,0,false,0},
    {700,true,10,false,0,false,0},
    {750,true,0,false,0,false,0},
    {800,true,10,false,1,false,0},
    {850,true,0,false,1,false,0},
    {900,true,10,false,2,false,0},
    {1000,true,10,false,2,true,100},
  };
  for (const auto& scan : scans) {
    strucpp::__CURRENT_TIME_NS=static_cast<int64_t>(scan.ms)*1000000LL;
    program.ENABLE=scan.enable; program.MEASURED=scan.measured; program.RESETCOUNT=scan.reset;
    program.run();
    assert(static_cast<int16_t>(program.COUNTVALUE)==scan.count);
    assert(static_cast<bool>(program.LAMP)==scan.lamp);
    assert(static_cast<int64_t>(program.ELAPSED)==static_cast<int64_t>(scan.elapsed_ms)*1000000LL);
  }
  std::cout << "Passed 15 pipeline scans, 45 value assertions\n";
}
