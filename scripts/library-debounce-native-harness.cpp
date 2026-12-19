// Offline sampled-input tests; no real clock, network or physical input.
#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_DEBOUNCE;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_DEBOUNCE filter;filter.INPUT=true;filter.OFFDELAYS=0.02f;
    auto state=[&](bool q,bool valid,bool busy,bool rise,bool fall) {
        return static_cast<bool>(filter.Q)==q && static_cast<bool>(filter.VALID)==valid
            && static_cast<bool>(filter.BUSY)==busy && static_cast<bool>(filter.RISING)==rise
            && static_cast<bool>(filter.FALLING)==fall;
    };
    for(int call=0;call<4;call++) {filter();if(!state(false,true,true,false,false)) return 2;}
    filter();if(!state(true,true,false,true,false)) return 3;
    filter();if(!state(true,true,false,false,false)) return 4;
    filter.INPUT=false;filter();if(!state(true,true,true,false,false)) return 5;
    filter();if(!state(false,true,false,false,true)) return 6;
    filter();if(!state(false,true,false,false,false)) return 7;
    filter.ONDELAYS=0.03f;filter.INPUT=true;filter();filter();
    filter.INPUT=false;filter();if(!state(false,true,false,false,false)) return 8;
    filter.INPUT=true;filter();filter();if(!state(false,true,true,false,false)) return 9;
    filter();if(!state(true,true,false,true,false)) return 10;
    filter.RESET=true;filter();if(!state(false,true,false,false,false)) return 11;
    filter();if(!state(false,true,false,false,false)) return 12;
    filter.RESET=false;filter();filter();if(!state(false,true,true,false,false)) return 13;
    filter();if(!state(true,true,false,true,false)) return 14;
    for(int field=0;field<3;field++) for(float bad:{-1.0f,std::numeric_limits<float>::quiet_NaN(),std::numeric_limits<float>::infinity()}) {
        filter.ONDELAYS=0.03f;filter.OFFDELAYS=0.02f;filter.CYCLETIMES=0.01f;
        if(field==0)filter.ONDELAYS=bad;else if(field==1)filter.OFFDELAYS=bad;else filter.CYCLETIMES=bad;
        filter();if(!state(true,false,false,false,false)) return 15;
    }
    filter.ONDELAYS=0.03f;filter.OFFDELAYS=0.02f;filter.CYCLETIMES=0;
    filter.RESET=true;filter();if(!state(true,false,false,false,false)) return 16;
    filter.CYCLETIMES=0.01f;filter();if(!state(false,true,false,false,false)) return 17;
    filter.RESET=false;filter();filter();filter.CYCLETIMES=0;filter();
    filter.CYCLETIMES=0.01f;filter();filter();if(!state(false,true,true,false,false)) return 18;
    filter();if(!state(true,true,false,true,false)) return 19;
    filter.ONDELAYS=0;filter.OFFDELAYS=0;filter.INPUT=false;filter();if(!state(false,true,false,false,true)) return 20;
    filter.INPUT=true;filter();if(!state(true,true,false,true,false)) return 21;
    FB_DEBOUNCE changing;changing.INPUT=true;changing.ONDELAYS=0.3f;changing.CYCLETIMES=0.1f;changing();
    changing.CYCLETIMES=0.05f;changing();if(static_cast<bool>(changing.Q)) return 22;
    changing.CYCLETIMES=0.15f;changing();if(!static_cast<bool>(changing.Q)) return 23;
    FB_DEBOUNCE long_run;long_run.INPUT=true;long_run.ONDELAYS=100;long_run.CYCLETIMES=0.001f;
    for(int call=0;call<99999;call++) {long_run();if(static_cast<bool>(long_run.Q)) return 24;}
    long_run();if(!static_cast<bool>(long_run.Q)) return 25;
    FB_DEBOUNCE other;other.INPUT=true;other();if(static_cast<bool>(other.Q)||!static_cast<bool>(filter.Q)) return 26;
    g_config.MAININSTANCE.RAWSWITCH=true;
    for(int call=0;call<4;call++) {g_config.MAININSTANCE.run();if(static_cast<bool>(g_config.MAININSTANCE.CLEANSWITCH)) return 27;}
    g_config.MAININSTANCE.run();if(!static_cast<bool>(g_config.MAININSTANCE.CLEANSWITCH)||!static_cast<bool>(g_config.MAININSTANCE.CHANGEDON)) return 28;
    g_config.MAININSTANCE.RAWSWITCH=false;g_config.MAININSTANCE.run();g_config.MAININSTANCE.run();
    if(static_cast<bool>(g_config.MAININSTANCE.CLEANSWITCH)||!static_cast<bool>(g_config.MAININSTANCE.CHANGEDOFF)||!static_cast<bool>(g_config.MAININSTANCE.SIGNALVALID)) return 29;
    std::cout<<"Debounce passed: asymmetric delays, pulses, bounce cancellation, reset, invalid timing/recovery, zero delays, variable intervals, 100000-call accumulation and independent instances\n";
}
