// Offline ramp state/time tests; no clock, network or physical I/O.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_RAMP;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_RAMP ramp;ramp.TARGET=100;ramp.CYCLETIMES=1;
    auto matches=[&](float value,bool valid,bool busy) {
        return std::fabs(static_cast<float>(ramp.VALUE)-value)<0.001f
            && static_cast<bool>(ramp.VALID)==valid && static_cast<bool>(ramp.BUSY)==busy;
    };
    for(int scan=1;scan<=10;scan++) {ramp();if(!matches(scan*10,true,scan<10)) return 2;}
    ramp.TARGET=-100;
    for(int scan=1;scan<=10;scan++) {ramp();if(!matches(100-scan*20,true,scan<10)) return 3;}
    ramp.TARGET=-95;ramp();if(!matches(-95,true,false)) return 4;
    ramp.TARGET=-105;ramp();if(!matches(-105,true,false)) return 5;
    ramp.UPTIMES=0;ramp.TARGET=100;ramp();if(!matches(100,true,false)) return 6;
    ramp.DOWNTIMES=0;ramp.TARGET=-50;ramp();if(!matches(-50,true,false)) return 7;
    ramp.UPTIMES=10;ramp.DOWNTIMES=5;ramp.TARGET=100;ramp.INITIALVALUE=25;ramp.RESET=true;
    for(int scan=0;scan<3;scan++) {ramp();if(!matches(25,true,false)) return 8;}
    ramp.RESET=false;ramp();if(!matches(35,true,true)) return 9;
    for(int field=0;field<6;field++) for(float bad:{std::numeric_limits<float>::quiet_NaN(),std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity()}) {
        ramp.TARGET=100;ramp.INITIALVALUE=0;ramp.SPAN=100;ramp.UPTIMES=10;ramp.DOWNTIMES=5;ramp.CYCLETIMES=1;
        switch(field) {case 0:ramp.TARGET=bad;break;case 1:ramp.INITIALVALUE=bad;break;case 2:ramp.SPAN=bad;break;case 3:ramp.UPTIMES=bad;break;case 4:ramp.DOWNTIMES=bad;break;case 5:ramp.CYCLETIMES=bad;break;}
        ramp();if(!matches(35,false,false)) return 10;
    }
    ramp.TARGET=100;ramp.INITIALVALUE=0;ramp.SPAN=100;ramp.UPTIMES=10;ramp.DOWNTIMES=5;
    for(float bad:{0.0f,-1.0f}) {ramp.CYCLETIMES=bad;ramp();if(!matches(35,false,false)) return 11;}
    ramp.CYCLETIMES=1;
    for(float bad:{0.0f,-1.0f}) {ramp.SPAN=bad;ramp();if(!matches(35,false,false)) return 12;}
    ramp.SPAN=100;ramp.UPTIMES=-1;ramp();if(!matches(35,false,false)) return 13;
    ramp.UPTIMES=10;ramp.DOWNTIMES=-1;ramp();if(!matches(35,false,false)) return 14;
    ramp.DOWNTIMES=5;ramp.SPAN=std::numeric_limits<float>::max();ramp.UPTIMES=0.000001f;ramp();if(!matches(35,false,false)) return 15;
    ramp.SPAN=std::numeric_limits<float>::min();ramp.UPTIMES=std::numeric_limits<float>::max();ramp();if(!matches(35,false,false)) return 16;
    ramp.SPAN=100;ramp.UPTIMES=10;ramp();if(!matches(45,true,true)) return 17;
    FB_RAMP second;second.TARGET=100;second.CYCLETIMES=2;second();
    if(static_cast<float>(second.VALUE)!=20 || static_cast<float>(ramp.VALUE)!=45) return 18;
    second.CYCLETIMES=0.5f;second();if(static_cast<float>(second.VALUE)!=25) return 19;
    FB_RAMP precision;precision.INITIALVALUE=1e30f;precision.TARGET=2e30f;precision.SPAN=1;precision.UPTIMES=1;precision.CYCLETIMES=1;
    precision();if(static_cast<bool>(precision.VALID)||static_cast<float>(precision.VALUE)!=0) return 20;
    precision.RESET=true;precision();if(!static_cast<bool>(precision.VALID)||static_cast<float>(precision.VALUE)!=1e30f) return 21;
    precision.RESET=false;precision();if(static_cast<bool>(precision.VALID)||static_cast<float>(precision.VALUE)!=1e30f) return 22;
    FB_RAMP extreme;extreme.INITIALVALUE=std::numeric_limits<float>::max()/2;extreme.TARGET=std::numeric_limits<float>::max();extreme.SPAN=std::numeric_limits<float>::max();extreme.UPTIMES=1;extreme.CYCLETIMES=1;extreme();
    if(!static_cast<bool>(extreme.VALID)||static_cast<float>(extreme.VALUE)!=std::numeric_limits<float>::max()) return 23;
    g_config.MAININSTANCE.RAWCURRENT=20;
    for(int scan=0;scan<100;scan++) g_config.MAININSTANCE.run();
    if(std::fabs(static_cast<float>(g_config.MAININSTANCE.RAMPED)-100)>0.01f||!static_cast<bool>(g_config.MAININSTANCE.ACTIVE)||!static_cast<bool>(g_config.MAININSTANCE.SIGNALVALID)) return 24;
    g_config.MAININSTANCE.RAWCURRENT=4;
    for(int scan=0;scan<50;scan++) g_config.MAININSTANCE.run();
    if(std::fabs(static_cast<float>(g_config.MAININSTANCE.RAMPED))>0.01f||static_cast<bool>(g_config.MAININSTANCE.ACTIVE)) return 25;
    g_config.MAININSTANCE.RAWCURRENT=std::numeric_limits<float>::quiet_NaN();g_config.MAININSTANCE.run();
    if(static_cast<bool>(g_config.MAININSTANCE.SIGNALVALID)||static_cast<bool>(g_config.MAININSTANCE.ACTIVE)) return 26;
    std::cout<<"Ramp passed: separate rates, first step, reversal, no overshoot, zero-time jump, reset, cycle changes, non-finite/invalid inputs, overflow/underflow, precision, recovery and ST composition\n";
}
