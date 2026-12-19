// Offline scaling tests; no network, deployment or physical channels.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_ANALOG_SCALE;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_ANALOG_SCALE scale;
    auto valid=[&](float raw,float expected,bool below,bool above,bool clamped) {
        scale.RAW=raw;scale();
        return static_cast<bool>(scale.VALID)
            && std::fabs(static_cast<float>(scale.SCALED)-expected)<0.001f
            && static_cast<bool>(scale.UNDERRANGE)==below
            && static_cast<bool>(scale.OVERRANGE)==above
            && static_cast<bool>(scale.CLAMPED)==clamped;
    };
    auto invalid=[&]() {
        scale();return !static_cast<bool>(scale.VALID)
            && static_cast<float>(scale.SCALED)==0.0f
            && !static_cast<bool>(scale.UNDERRANGE)
            && !static_cast<bool>(scale.OVERRANGE)
            && !static_cast<bool>(scale.CLAMPED);
    };
    if(!valid(4,0,false,false,false)||!valid(12,50,false,false,false)
        ||!valid(20,100,false,false,false)) return 2;
    if(!valid(0,0,true,false,true)||!valid(24,100,false,true,true)) return 3;
    scale.CLAMP=false;
    if(!valid(0,-25,true,false,false)||!valid(24,125,false,true,false)) return 4;
    scale.OUTMIN=100;scale.OUTMAX=0;
    if(!valid(4,100,false,false,false)||!valid(12,50,false,false,false)
        ||!valid(20,0,false,false,false)) return 5;
    scale.OUTMIN=42;scale.OUTMAX=42;
    if(!valid(12,42,false,false,false)) return 6;
    scale.RAWMIN=20;scale.RAWMAX=20;if(!invalid()) return 7;
    scale.RAWMIN=21;if(!invalid()) return 8;
    scale.RAWMIN=4;scale.RAWMAX=20;scale.OUTMIN=0;scale.OUTMAX=100;
    scale.RAW=std::numeric_limits<float>::quiet_NaN();if(!invalid()) return 9;
    scale.RAW=std::numeric_limits<float>::infinity();if(!invalid()) return 10;
    scale.RAW=12;scale.OUTMAX=std::numeric_limits<float>::infinity();if(!invalid()) return 11;
    scale.OUTMAX=100;scale.RAWMIN=-std::numeric_limits<float>::max();scale.RAWMAX=std::numeric_limits<float>::max();if(!invalid()) return 12;
    scale.RAWMIN=0;scale.RAWMAX=1;scale.OUTMAX=std::numeric_limits<float>::max();scale.RAW=2;if(!invalid()) return 13;
    scale.RAWMIN=4;scale.RAWMAX=20;scale.OUTMAX=100;scale.CLAMP=true;
    if(!valid(12,50,false,false,false)) return 14;
    for(const auto raw:{4.0f,20.0f,12.0f,4.0f}) {
        g_config.MAININSTANCE.RAWCURRENT=raw;g_config.MAININSTANCE.run();
        if(!static_cast<bool>(g_config.MAININSTANCE.SIGNALVALID)) return 15;
    }
    if(static_cast<bool>(g_config.MAININSTANCE.ACTIVE)) return 16;
    FB_ANALOG_SCALE second;second.RAW=20;second();
    if(static_cast<float>(second.SCALED)!=100 || static_cast<float>(scale.SCALED)!=50) return 17;
    std::cout<<"Analog scale passed: endpoints, midpoint, clamp, extrapolation, descending/constant output, invalid ranges, non-finite values, overflow, recovery and ST composition\n";
}
