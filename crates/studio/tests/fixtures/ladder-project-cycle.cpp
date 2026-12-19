// Verify the generated task's actual call order and shared GVL over three cycles.
#include "generated.hpp"
#include <cassert>
#include <cstdint>
#include <iostream>
int main() {
  strucpp::Configuration_CONFIG0 config;
  assert(config.task_programs_storage[0]==&config.STIMULUSINSTANCE);
  assert(config.task_programs_storage[1]==&config.LOGICINSTANCE);
  assert(config.task_programs_storage[2]==&config.OBSERVEINSTANCE);
  assert(strucpp::locatedVarsCount==0);
  for (int scan=0;scan<60;++scan) {
    strucpp::__CURRENT_TIME_NS=static_cast<int64_t>(scan)*100000000LL;
    config.task_programs_storage[0]->run();
    config.task_programs_storage[1]->run();
    config.task_programs_storage[2]->run();
    const int phase=scan%20;
    const int expected_count=phase==0?0:(phase<3?1:2);
    assert(static_cast<int16_t>(strucpp::PHASE)==phase+1);
    assert(static_cast<int16_t>(strucpp::COUNTVALUE)==expected_count);
    assert(static_cast<bool>(strucpp::LAMP)==(phase>=4));
    assert(static_cast<int64_t>(strucpp::ELAPSED)==(phase>=4?100000000LL:0LL));
    assert(static_cast<int16_t>(strucpp::MEASURED)==((phase==1||phase==3)?10:9));
    assert(static_cast<bool>(strucpp::ENABLE)==(phase!=0));
    assert(static_cast<bool>(strucpp::RESETCOUNT)==(phase==0));
    assert(static_cast<int16_t>(config.OBSERVEINSTANCE.WATCHPHASE)==phase+1);
    assert(static_cast<int16_t>(config.OBSERVEINSTANCE.WATCHCOUNT)==expected_count);
    assert(static_cast<bool>(config.OBSERVEINSTANCE.WATCHLAMP)==(phase>=4));
    assert(static_cast<int64_t>(config.OBSERVEINSTANCE.WATCHELAPSED)==(phase>=4?100000000LL:0LL));
  }
  std::cout << "Passed 60 ordered scans, 660 signal assertions, no located I/O\n";
}
