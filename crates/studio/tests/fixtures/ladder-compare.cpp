// Native comparison checks against independently evaluated expected results.
#include "generated.hpp"
#include <cassert>
#include <cstdint>
#include <iostream>
int main() {
  strucpp::Program_COMPARE program;
  int cases=0;
  for (bool gate : {false,true}) for (int16_t measured : {int16_t(-32768),int16_t(-1),int16_t(0),int16_t(1),int16_t(32767)})
    for (int16_t limit : {int16_t(-32768),int16_t(-1),int16_t(0),int16_t(1),int16_t(32767)}) {
      program.GATE=gate; program.MEASURED=measured; program.LIMIT=limit; program.run();
      assert(static_cast<bool>(program.RESULTEQ)==(gate && measured==limit));
      assert(static_cast<bool>(program.RESULTNE)==(gate && measured!=limit));
      assert(static_cast<bool>(program.RESULTLT)==(gate && measured<limit));
      assert(static_cast<bool>(program.RESULTLE)==(gate && measured<=limit));
      assert(static_cast<bool>(program.RESULTGT)==(gate && measured>limit));
      assert(static_cast<bool>(program.RESULTGE)==(gate && measured>=limit));
      assert(static_cast<bool>(program.CONSTANTRANGE)==gate);
      ++cases;
    }
  std::cout << "Passed " << cases << " scans, 350 comparison assertions\n";
}
