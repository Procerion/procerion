#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_PULSE_GENERATOR;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_PULSE_GENERATOR p; p.ONTIMES=0.03f;p.OFFTIMES=0.02f;p.CYCLETIMES=0.01f;
    p(); if(bool(p.Q)||bool(p.RUNNING)||!bool(p.VALID))return 2;
    p.ENABLE=true;p();if(!bool(p.Q)||!bool(p.RISING)||!bool(p.RUNNING))return 3;
    for(int round=0;round<1000;round++) {
        p();if(!bool(p.Q)||bool(p.RISING)||bool(p.FALLING))return 4;
        p();if(!bool(p.Q))return 5;
        p();if(bool(p.Q)||!bool(p.FALLING))return 6;
        p();if(bool(p.Q)||bool(p.FALLING))return 7;
        p();if(!bool(p.Q)||!bool(p.RISING))return 8;
    }
    p.RESET=true;p();if(bool(p.Q)||bool(p.FALLING)||bool(p.RUNNING)||!bool(p.VALID))return 9;
    p.RESET=false;p();if(!bool(p.RISING))return 10;
    p.ENABLE=false;p();if(bool(p.Q)||bool(p.FALLING))return 11;
    p.ENABLE=true;p();if(!bool(p.RISING))return 12;
    for(float bad : {0.0f,-1.0f,std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        p.ONTIMES=bad;p();if(bool(p.VALID)||bool(p.Q)||bool(p.RISING)||bool(p.RUNNING))return 13;
    }
    p.ONTIMES=0.03f;p.CYCLETIMES=0.04f;p();if(bool(p.VALID))return 14;
    p.CYCLETIMES=0.01f;p();if(!bool(p.VALID)||!bool(p.RISING))return 15;
    p();p.ONTIMES=0.05f;p();if(!bool(p.Q)||bool(p.RISING))return 16;
    FB_PULSE_GENERATOR other;other();if(bool(other.Q)||bool(other.RUNNING))return 17;
    FB_PULSE_GENERATOR fraction;fraction.ENABLE=true;fraction.ONTIMES=0.025f;fraction.OFFTIMES=0.025f;fraction.CYCLETIMES=0.01f;
    fraction();int edges=0;for(int i=0;i<1000;i++){fraction();if(bool(fraction.RISING)||bool(fraction.FALLING))edges++;}
    if(edges!=400)return 18;
    auto &main=g_config.MAININSTANCE;main.run();if(!bool(main.LAMP)||!bool(main.TIMINGVALID))return 19;
    main.run();main.run();main.run();if(bool(main.LAMP))return 20;
    main.RESETBLINK=true;main.run();if(bool(main.LAMP))return 21;
    std::cout<<"Pulse passed: phases, 1000 periods, remainder, edges, enable/reset, invalid timing, recovery, parameter changes, isolation and Main example\n";
}
