#include "generated.hpp"
#include <iostream>
#include <limits>
#include <cmath>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_STATE_MACHINE;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_STATE_MACHINE s;s.TIMEOUTS=0.3f;s.CYCLETIMES=0.1f;s.MAXSTATE=7;
    s();if(!bool(s.VALID)||!bool(s.ENTERED)||int(s.STATE)!=0||float(s.ELAPSEDS)!=0)return 2;
    s();s();if(bool(s.TIMEDOUT)||bool(s.ENTERED))return 3;
    s();if(!bool(s.TIMEDOUT)||std::abs(float(s.ELAPSEDS)-0.3f)>0.00001f)return 4;
    s.REQUEST=true;s.REQUESTEDSTATE=1;s.ALLOWED=false;s();if(!bool(s.REJECTED)||int(s.STATE)!=0)return 5;
    s.ALLOWED=true;s();if(bool(s.REJECTED)||int(s.STATE)!=0)return 6;
    s.REQUEST=false;s();s.REQUEST=true;s();if(!bool(s.ENTERED)||int(s.STATE)!=1||bool(s.TIMEDOUT)||float(s.ELAPSEDS)!=0)return 7;
    s.REQUESTEDSTATE=2;s();if(bool(s.ENTERED)||int(s.STATE)!=1)return 8;
    s.REQUEST=false;s();s.REQUEST=true;s();if(int(s.STATE)!=2||!bool(s.ENTERED))return 9;
    s.REQUEST=false;s();s.REQUEST=true;s();if(bool(s.ENTERED)||std::abs(float(s.ELAPSEDS)-0.2f)>0.00001f)return 10;
    float before=float(s.ELAPSEDS);s.ENABLE=false;s.REQUEST=false;s();s.REQUEST=true;s();
    if(float(s.ELAPSEDS)!=before||bool(s.ENTERED)||bool(s.REJECTED))return 11;
    s.ENABLE=true;s.REQUESTEDSTATE=3;s();if(int(s.STATE)!=2||bool(s.ENTERED))return 12;
    s.INITIALSTATE=4;s.RESET=true;s();if(int(s.STATE)!=4||!bool(s.ENTERED)||float(s.ELAPSEDS)!=0||bool(s.TIMEDOUT))return 13;
    s.MAXSTATE=3;s();if(bool(s.VALID)||int(s.STATE)!=4||bool(s.ENTERED))return 14;
    s.INITIALSTATE=0;s();if(!bool(s.VALID)||int(s.STATE)!=0||!bool(s.ENTERED))return 15;
    s.RESET=false;s.REQUEST=false;s();s.REQUEST=true;s.REQUESTEDSTATE=-1;s();if(!bool(s.REJECTED)||!bool(s.VALID)||int(s.STATE)!=0)return 16;
    before=float(s.ELAPSEDS);
    for(float bad : {0.0f,-1.0f,std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        s.CYCLETIMES=bad;s();if(bool(s.VALID)||float(s.ELAPSEDS)!=before||bool(s.ENTERED)||bool(s.REJECTED))return 17;
    }
    s.CYCLETIMES=0.1f;s.TIMEOUTS=0;s();if(!bool(s.VALID)||bool(s.TIMEDOUT))return 18;
    s.TIMEOUTS=-1;s();if(bool(s.VALID))return 19;
    FB_STATE_MACHINE extreme;extreme.CYCLETIMES=std::numeric_limits<float>::max();extreme.TIMEOUTS=std::numeric_limits<float>::max();
    extreme();extreme();extreme();if(!bool(extreme.VALID)||!bool(extreme.TIMEDOUT)||!std::isfinite(float(extreme.ELAPSEDS)))return 20;
    FB_STATE_MACHINE tiny;tiny.CYCLETIMES=1e30f;tiny();tiny();float huge=float(tiny.ELAPSEDS);tiny.CYCLETIMES=1e-30f;tiny();if(bool(tiny.VALID)||float(tiny.ELAPSEDS)!=huge)return 21;
    FB_STATE_MACHINE other;other.INITIALSTATE=5;other.ENABLE=false;other();if(bool(other.ENTERED)||int(other.STATE)!=0)return 22;
    other.RESET=true;other();if(!bool(other.ENTERED)||int(other.STATE)!=5||int(s.STATE)!=0)return 23;
    auto &main=g_config.MAININSTANCE;main.run();if(!bool(main.STATEVALID)||int(main.CURRENTSTATE)!=0||!bool(main.STATEENTERED))return 24;
    main.TRANSITIONCOMMAND=true;main.run();if(int(main.CURRENTSTATE)!=1||!bool(main.STATEENTERED))return 25;
    main.run();main.run();main.run();if(!bool(main.STATETIMEDOUT)||int(main.CURRENTSTATE)!=1)return 26;
    std::cout<<"State machine passed: entry, guarded/edge requests, same-state no-op, timeout, pause/reset, bounds, invalid timing, precision, saturation, isolation and Main example\n";
}
