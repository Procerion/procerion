// Offline package execution; no network, runtime deploy or physical I/O.
#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    auto& controller=g_config.MAININSTANCE.CONTROLLER;
    if(strucpp::locatedVarsCount!=0) return 1;
    const float values[]={25,30,25,20,25,31,19};
    const bool expected[]={false,true,true,false,false,true,false};
    for(int i=0;i<7;i++) {
        g_config.MAININSTANCE.MEASUREMENT=values[i];
        g_config.MAININSTANCE.run();
        if(static_cast<bool>(g_config.MAININSTANCE.ACTIVE)!=expected[i]
            || !static_cast<bool>(g_config.MAININSTANCE.VALID)) return 2;
    }
    controller.VALUE=40;controller.LOWER=20;controller.UPPER=30;
    controller.RESET=true;controller();
    if(static_cast<bool>(controller.Q)||!static_cast<bool>(controller.VALID)) return 3;
    controller.RESET=false;controller();
    if(!static_cast<bool>(controller.Q)) return 4;
    controller.LOWER=30;controller.UPPER=30;controller();
    if(static_cast<bool>(controller.Q)||static_cast<bool>(controller.VALID)) return 5;
    controller.LOWER=31;controller();
    if(static_cast<bool>(controller.Q)||static_cast<bool>(controller.VALID)) return 6;
    controller.LOWER=20;controller.UPPER=30;
    controller.VALUE=std::numeric_limits<float>::quiet_NaN();controller();
    if(static_cast<bool>(controller.Q)||static_cast<bool>(controller.VALID)) return 7;
    strucpp::FB_HYSTERESIS second;
    second.VALUE=25;second();
    if(static_cast<bool>(second.Q)||!static_cast<bool>(second.VALID)) return 8;
    std::cout<<"Hysteresis passed: band boundaries, held state, reset, invalid bounds, NaN and independent instance\n";
}
