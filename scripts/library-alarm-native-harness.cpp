// Offline alarm state-machine tests, no network, clock or physical I/O.
#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_ALARM;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_ALARM a;a.DELAYS=0.03f;
    auto state=[&](bool active,bool latched,bool unack,bool pending,bool valid) {
        return bool(a.ACTIVE)==active && bool(a.LATCHED)==latched
            && bool(a.UNACKNOWLEDGED)==unack && bool(a.PENDING)==pending
            && bool(a.VALID)==valid;
    };
    a();if(!state(false,false,false,false,true)) return 2;
    a.CONDITION=true;a();a();if(!state(false,false,false,true,true)) return 3;
    a.CONDITION=false;a();if(!state(false,false,false,false,true)) return 4;
    a.CONDITION=true;a();a();if(bool(a.ACTIVE)) return 5;
    a();if(!state(true,true,true,false,true)) return 6;
    a.RESET=true;a();if(!state(true,true,true,false,true)) return 7;
    a.ACKNOWLEDGE=true;a();if(!state(true,true,false,false,true)) return 8;
    a.CONDITION=false;a();if(!state(false,false,false,false,true)) return 9;
    // Held acknowledge/reset cannot hide a subsequent activation.
    a.CONDITION=true;a();a();a();if(!state(true,true,true,false,true)) return 10;
    a.CONDITION=false;a();if(!state(false,true,true,false,true)) return 11;
    a.ACKNOWLEDGE=false;a();a.ACKNOWLEDGE=true;a();
    if(!state(false,false,false,false,true)) return 12;
    // Simultaneous acknowledgement and zero-delay activation: activation wins.
    a.ACKNOWLEDGE=false;a.RESET=false;a();a.DELAYS=0.0f;
    a.CONDITION=true;a.ACKNOWLEDGE=true;a();
    if(!state(true,true,true,false,true)) return 13;
    a.ENABLE=false;a();if(!state(false,true,true,false,true)) return 14;
    a.ACKNOWLEDGE=false;a();a.ACKNOWLEDGE=true;a();
    if(!state(false,true,false,false,true)) return 15;
    a.RESET=true;a();if(!state(false,false,false,false,true)) return 16;
    a.ENABLE=true;a.DELAYS=0.03f;a();a();
    if(!state(false,false,false,true,true)) return 17;
    a.ENABLE=false;a();a.ENABLE=true;a();a();
    if(bool(a.ACTIVE)) return 18;
    a();if(!state(true,true,true,false,true)) return 19;
    const float bad[]={-1.0f,std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<2;field++) for(float v:bad) {
        a.DELAYS=0.03f;a.CYCLETIMES=0.01f;a.ACKNOWLEDGE=false;a.RESET=false;a();
        if(field==0)a.DELAYS=v;else a.CYCLETIMES=v;
        a.CONDITION=false;a.ACKNOWLEDGE=true;a.RESET=true;a();
        if(!state(true,true,true,false,false)) return 20;
        a.DELAYS=0.03f;a.CYCLETIMES=0.01f;a();
        if(!state(false,true,true,false,true)) return 21;
        a.ACKNOWLEDGE=false;a();a.ACKNOWLEDGE=true;a();
        if(!state(false,false,false,false,true)) return 22;
        a.CONDITION=true;a();a();a();
        if(!state(true,true,true,false,true)) return 23;
    }
    a.CYCLETIMES=0.0f;a();if(!state(true,true,true,false,false)) return 24;
    FB_ALARM pending;pending.CONDITION=true;pending.DELAYS=0.03f;pending();pending();
    pending.CYCLETIMES=0.0f;pending();
    if(bool(pending.ACTIVE)||bool(pending.PENDING)||bool(pending.VALID)) return 25;
    pending.CYCLETIMES=0.01f;pending();pending();if(bool(pending.ACTIVE)) return 26;
    pending();if(!bool(pending.ACTIVE)) return 27;
    FB_ALARM longWait;longWait.CONDITION=true;longWait.DELAYS=100.0f;longWait.CYCLETIMES=0.001f;
    for(int i=0;i<99999;i++){longWait();if(bool(longWait.ACTIVE))return 28;}
    longWait();if(!bool(longWait.ACTIVE))return 29;
    FB_ALARM variable;variable.CONDITION=true;variable.DELAYS=0.3f;variable.CYCLETIMES=0.1f;variable();
    variable.CYCLETIMES=0.05f;variable();if(bool(variable.ACTIVE))return 30;
    variable.CYCLETIMES=0.15f;variable();if(!bool(variable.ACTIVE))return 31;
    FB_ALARM independent;independent();if(bool(independent.LATCHED))return 32;
    auto &main=g_config.MAININSTANCE;main.FAULT=true;
    main.run();main.run();if(bool(main.FAULTACTIVE))return 33;
    main.run();if(!bool(main.FAULTACTIVE)||!bool(main.NEEDSACKNOWLEDGEMENT))return 34;
    main.ACKBUTTON=true;main.run();if(!bool(main.FAULTACTIVE)||bool(main.NEEDSACKNOWLEDGEMENT))return 35;
    main.FAULT=false;main.RESETBUTTON=true;main.run();
    if(bool(main.FAULTLATCHED)||!bool(main.ALARMVALID))return 36;
    std::cout << "Alarm passed: delay, cancellation, acknowledgement, reset, disable, invalid timing/recovery, simultaneous events and independent instances\n";
}
