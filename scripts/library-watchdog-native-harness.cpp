// Offline sampled heartbeat tests, without network or physical I/O.
#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_WATCHDOG;
    if (strucpp::locatedVarsCount != 0) return 1;
    FB_WATCHDOG w; w.TIMEOUTS=0.05f;
    auto state=[&](bool healthy,bool timed,bool valid,bool pulse) {
        return bool(w.HEALTHY)==healthy && bool(w.TIMEDOUT)==timed
            && bool(w.VALID)==valid && bool(w.PULSE)==pulse;
    };
    for(int i=0;i<4;i++) {w();if(!state(false,false,true,false)) return 2;}
    w();if(!state(false,true,true,false)) return 3;
    w();if(!state(false,true,true,false)) return 4;
    w.HEARTBEAT=true;w();if(!state(true,false,true,true)) return 5;
    for(int i=0;i<4;i++) {w();if(!state(true,false,true,false)) return 6;}
    // A falling edge on the deadline wins over timeout.
    w.HEARTBEAT=false;w();if(!state(true,false,true,true)) return 7;
    for(int i=0;i<5;i++) w();
    if(!state(false,true,true,false)) return 8;
    w.HEARTBEAT=true;w();if(!state(true,false,true,true)) return 9;
    w.RESET=true;w();if(!state(false,false,true,false)) return 10;
    for(int i=0;i<10;i++) w();
    if(!state(false,false,true,false)) return 11;
    w.RESET=false;w();if(!state(false,false,true,false)) return 12;
    w.HEARTBEAT=false;w();if(!state(true,false,true,true)) return 13;
    w.ENABLE=false;w();if(!state(false,false,true,false)) return 14;
    w.HEARTBEAT=true;w();w.ENABLE=true;w();
    if(!state(false,false,true,false)) return 15;
    w.HEARTBEAT=false;w();if(!state(true,false,true,true)) return 16;
    const float invalid[]={0.0f,-1.0f,std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<2;field++) for(float value:invalid) {
        w.TIMEOUTS=0.05f;w.CYCLETIMES=0.01f;
        if(field==0) w.TIMEOUTS=value;else w.CYCLETIMES=value;
        w();if(!state(false,false,false,false)) return 17;
        w.TIMEOUTS=0.05f;w.CYCLETIMES=0.01f;
        w.HEARTBEAT=!bool(w.HEARTBEAT);w();
        if(!state(false,false,true,false)) return 18;
        w.HEARTBEAT=!bool(w.HEARTBEAT);w();
        if(!state(true,false,true,true)) return 19;
    }
    FB_WATCHDOG high;high.HEARTBEAT=true;high.TIMEOUTS=0.01f;high();
    if(!bool(high.TIMEDOUT)||bool(high.HEALTHY)||bool(high.PULSE)) return 20;
    FB_WATCHDOG longWait;longWait.TIMEOUTS=100.0f;longWait.CYCLETIMES=0.001f;
    for(int i=0;i<99999;i++) {longWait();if(bool(longWait.TIMEDOUT)) return 21;}
    longWait();if(!bool(longWait.TIMEDOUT)) return 22;
    FB_WATCHDOG varying;varying.TIMEOUTS=0.3f;varying.CYCLETIMES=0.1f;varying();
    varying.CYCLETIMES=0.05f;varying();if(bool(varying.TIMEDOUT)) return 23;
    varying.CYCLETIMES=0.15f;varying();if(!bool(varying.TIMEDOUT)) return 24;
    varying.TIMEOUTS=1.0f;varying();if(bool(varying.TIMEDOUT)) return 25;
    varying.TIMEOUTS=0.1f;varying();if(!bool(varying.TIMEDOUT)) return 26;
    if(bool(w.TIMEDOUT)||!bool(w.HEALTHY)) return 27;
    auto &main=g_config.MAININSTANCE;
    for(int i=0;i<5;i++) main.run();
    if(!bool(main.CONNECTIONLOST)||bool(main.CONNECTIONHEALTHY)||!bool(main.TIMINGVALID)) return 28;
    main.REMOTEHEARTBEAT=true;main.run();
    if(bool(main.CONNECTIONLOST)||!bool(main.CONNECTIONHEALTHY)) return 29;
    std::cout << "Watchdog passed: startup, both edges, timeout, recovery, reset, disable, invalid timing, variable intervals and independent instances\n";
}
