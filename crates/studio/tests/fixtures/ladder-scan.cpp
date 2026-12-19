// Standalone scan check for the mixed_ladder_task fixture, with no physical I/O.
#include "generated.hpp"
#include <cassert>
#include <iostream>
int main() {
  for (bool enable : {false,true}) for (bool stop : {false,true}) for (bool held : {false,true}) {
    strucpp::Program_LADDER p;
    p.ENABLE=enable; p.STOP=stop; p.HELDLAMP=held;
    p.run();
    bool condition=(enable && !stop) || enable;
    assert(static_cast<bool>(p.LAMP)==enable);
    assert(static_cast<bool>(p.HELDLAMP)==(condition ? false : held));
    assert(static_cast<bool>(p.NEGLAMP)==!condition);
  }
  strucpp::Program_LADDER sequence;
  const bool enable[] = {false,false,true,true,false,false,true,false};
  const bool stop[] = {false,true,false,true,true,true,true,true};
  bool previous=false;
  for (int scan=0; scan<8; ++scan) {
    sequence.ENABLE=enable[scan]; sequence.STOP=stop[scan]; sequence.run();
    bool rising=enable[scan] && !previous;
    bool falling=previous && !enable[scan];
    assert(static_cast<bool>(sequence.RISEPULSE)==rising);
    assert(static_cast<bool>(sequence.FALLPULSE)==falling);
    assert(static_cast<bool>(sequence.GATEDRISE)==(stop[scan] && rising));
    previous=enable[scan];
  }
  strucpp::Program_LADDER first, second;
  first.ENABLE=true; first.run();
  assert(static_cast<bool>(first.RISEPULSE));
  assert(!static_cast<bool>(first.FALLPULSE));
  second.ENABLE=true; second.run();
  assert(static_cast<bool>(second.RISEPULSE));
  first.run(); assert(!static_cast<bool>(first.RISEPULSE));
  strucpp::Program_LADDER timers;
  const int times[] = {0,50,149,150,200,299,300,350,375,449,450,475};
  const bool inputs[] = {false,true,true,true,false,false,false,true,false,false,false,false};
  const bool ton[] = {false,false,false,true,false,false,false,false,false,false,false,false};
  const bool tof[] = {false,true,true,true,true,true,false,true,true,true,true,false};
  const bool tp[] = {false,true,true,false,false,false,false,true,true,true,false,false};
  const int ton_et[] = {0,0,99,100,0,0,0,0,0,0,0,0};
  const int tof_et[] = {0,0,0,0,0,99,100,0,0,74,75,100};
  const int tp_et[] = {0,0,99,100,0,0,0,0,25,99,0,0};
  for (int scan=0; scan<12; ++scan) {
    strucpp::__CURRENT_TIME_NS=static_cast<int64_t>(times[scan])*1000000LL;
    timers.ENABLE=inputs[scan]; timers.run();
    assert(static_cast<bool>(timers.ONDELAY)==ton[scan]);
    assert(static_cast<bool>(timers.OFFDELAY)==tof[scan]);
    assert(static_cast<bool>(timers.TIMEDPULSE)==tp[scan]);
    assert(static_cast<int64_t>(timers.ONDELAYELAPSED)==static_cast<int64_t>(ton_et[scan])*1000000LL);
    assert(static_cast<int64_t>(timers.OFFDELAYELAPSED)==static_cast<int64_t>(tof_et[scan])*1000000LL);
    assert(static_cast<int64_t>(timers.TIMEDPULSEELAPSED)==static_cast<int64_t>(tp_et[scan])*1000000LL);
  }
  strucpp::Program_LADDER timer_a, timer_b;
  strucpp::__CURRENT_TIME_NS=50000000LL; timer_a.ENABLE=true; timer_a.run();
  strucpp::__CURRENT_TIME_NS=75000000LL; timer_b.ENABLE=true; timer_b.run();
  strucpp::__CURRENT_TIME_NS=150000000LL; timer_a.run(); timer_b.run();
  assert(static_cast<bool>(timer_a.ONDELAY)); assert(!static_cast<bool>(timer_b.ONDELAY));
  strucpp::__CURRENT_TIME_NS=175000000LL; timer_b.run(); assert(static_cast<bool>(timer_b.ONDELAY));
  strucpp::Program_LADDER counts;
  const bool count_inputs[] = {false,true,true,false,true,false,true,true,true,false,true,false,true,false,true,false,true};
  const int up[] = {0,1,1,1,2,2,3,0,0,0,1,1,2,2,3,3,3};
  const int down[] = {3,2,2,2,1,1,0,3,3,3,2,2,1,1,0,0,0};
  strucpp::__CURRENT_TIME_NS=0;
  for(int scan=0; scan<17; ++scan) {
    counts.ENABLE=count_inputs[scan]; counts.RESETCOUNT=(scan==7); counts.LOADCOUNT=(scan==0 || scan==7); counts.run();
    assert(static_cast<int16_t>(counts.COUNTUPVALUE)==up[scan]);
    assert(static_cast<int16_t>(counts.COUNTDOWNVALUE)==down[scan]);
    assert(static_cast<bool>(counts.COUNTREACHED)==(up[scan]>=3));
    assert(static_cast<bool>(counts.COUNTDOWNDONE)==(down[scan]<=0));
  }
  strucpp::Program_LADDER priorities;
  priorities.ENABLE=true; priorities.RESETCOUNT=true; priorities.LOADCOUNT=true; priorities.run();
  assert(static_cast<int16_t>(priorities.COUNTUPVALUE)==0);
  assert(static_cast<int16_t>(priorities.COUNTDOWNVALUE)==3);
  priorities.RESETCOUNT=false; priorities.LOADCOUNT=false; priorities.run();
  assert(static_cast<int16_t>(priorities.COUNTUPVALUE)==0);
  assert(static_cast<int16_t>(priorities.COUNTDOWNVALUE)==3);
  strucpp::Program_LADDER count_a, count_b;
  count_a.ENABLE=true; count_a.run(); count_a.ENABLE=false; count_a.run(); count_a.ENABLE=true; count_a.run();
  count_b.ENABLE=true; count_b.run();
  assert(static_cast<int16_t>(count_a.COUNTUPVALUE)==2);
  assert(static_cast<int16_t>(count_b.COUNTUPVALUE)==1);
  strucpp::Program_LADDER combined;
  auto combined_scan=[&](int ms,bool enable,bool reset) {
    strucpp::__CURRENT_TIME_NS=static_cast<int64_t>(ms)*1000000LL;
    combined.ENABLE=enable; combined.RESETCOUNT=reset; combined.run();
  };
  combined_scan(0,false,false); combined_scan(10,true,false); combined_scan(20,false,false); combined_scan(30,true,false);
  assert(!static_cast<bool>(combined.COUNTWITHDELAY));
  combined_scan(129,true,false); assert(!static_cast<bool>(combined.COUNTWITHDELAY));
  combined_scan(130,true,false); assert(static_cast<bool>(combined.COUNTWITHDELAY));
  combined_scan(140,true,true); assert(!static_cast<bool>(combined.COUNTWITHDELAY));
  strucpp::Program_LADDER both;
  auto scan_both=[&](bool up,bool down,bool reset=false,bool load=false) {
    both.ENABLE=up; both.DOWN=down; both.RESETBOTH=reset; both.LOADBOTH=load; both.run();
  };
  auto check_both=[&](int value) {
    assert(static_cast<int16_t>(both.BOTHVALUE)==value);
    assert(static_cast<bool>(both.UPPERBOTH)==(value>=3));
    assert(static_cast<bool>(both.LOWERBOTH)==(value<=0));
  };
  scan_both(false,false); check_both(0);
  scan_both(true,false); check_both(1);
  scan_both(true,false); check_both(1);
  scan_both(false,false);
  scan_both(true,true); check_both(1); // Simultaneous rising edges cancel.
  scan_both(true,false); scan_both(true,true); check_both(0);
  scan_both(false,false); scan_both(false,true); check_both(0);
  scan_both(false,false,false,true); check_both(3);
  scan_both(true,false); check_both(3);
  scan_both(true,true,true,true); check_both(0); // Reset wins over Load.
  scan_both(true,true); check_both(0); // Held edges are consumed during Reset.
  scan_both(false,false,false,true); check_both(3);
  scan_both(false,true); check_both(2);
  strucpp::Program_LADDER separate_both;
  separate_both.run(); assert(static_cast<int16_t>(separate_both.BOTHVALUE)==0);
  std::cout << "Ladder generated C++: 8 coil cases, 8 edge scans, 12 timer scans with 36 ET checks, 17 counter scans, CTUD up/down/reset/load/output cases, counter/timer chaining and independent instances passed\n";
}
