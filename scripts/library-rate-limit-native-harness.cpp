#include "generated.hpp"
#include <iostream>
#include <limits>
#include <cmath>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_RATE_LIMITER;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_RATE_LIMITER r;r.TARGET=10;r.RISEPERS=2;r.FALLPERS=4;r.CYCLETIMES=0.1f;
    auto value=[&](float expected){return bool(r.VALID)&&std::abs(float(r.VALUE)-expected)<0.0001f;};
    r();if(!value(0.2f)||!bool(r.BUSY))return 2;
    for(int i=0;i<49;i++)r();r();if(!value(10)||bool(r.BUSY))return 3;
    r.TARGET=0;r();if(!value(9.6f))return 4;
    r.CYCLETIMES=0.25f;r();if(!value(8.6f))return 5;
    r.ENABLE=false;r();if(!value(8.6f)||bool(r.BUSY))return 6;
    r.INITIALVALUE=3;r.RESET=true;r();if(!value(3)||bool(r.BUSY))return 7;
    r.RESET=false;r.ENABLE=true;r.FALLPERS=0;r();if(!value(3)||!bool(r.BUSY))return 8;
    r.FALLPERS=4;r();if(!value(2))return 9;
    for(float bad : {-1.0f,std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        r.RISEPERS=bad;r();if(bool(r.VALID)||bool(r.BUSY)||float(r.VALUE)!=2)return 10;
    }
    r.RISEPERS=2;r.CYCLETIMES=0;r();if(bool(r.VALID)||float(r.VALUE)!=2)return 11;
    r.CYCLETIMES=1;r();if(!value(0)||bool(r.BUSY))return 12;
    r.TARGET=1;r();if(!value(1)||bool(r.BUSY))return 13;
    r.TARGET=-1;r();if(!value(-1)||bool(r.BUSY))return 14;
    r.TARGET=std::numeric_limits<float>::quiet_NaN();r();if(bool(r.VALID)||float(r.VALUE)!=-1)return 21;
    r.TARGET=1;r.RISEPERS=0;r();if(!value(-1)||!bool(r.BUSY))return 22;
    r.FALLPERS=-1;r();if(bool(r.VALID)||float(r.VALUE)!=-1)return 23;
    r.FALLPERS=4;r.INITIALVALUE=std::numeric_limits<float>::infinity();r();if(bool(r.VALID)||float(r.VALUE)!=-1)return 24;
    r.INITIALVALUE=3;r.CYCLETIMES=std::numeric_limits<float>::quiet_NaN();r();if(bool(r.VALID)||float(r.VALUE)!=-1)return 25;
    FB_RATE_LIMITER extreme;extreme.INITIALVALUE=-std::numeric_limits<float>::max();extreme.TARGET=std::numeric_limits<float>::max();
    extreme.RISEPERS=std::numeric_limits<float>::max();extreme.FALLPERS=std::numeric_limits<float>::max();extreme.CYCLETIMES=std::numeric_limits<float>::max();
    extreme();if(!bool(extreme.VALID)||float(extreme.VALUE)!=std::numeric_limits<float>::max()||bool(extreme.BUSY))return 15;
    extreme.TARGET=-std::numeric_limits<float>::max();extreme();if(!bool(extreme.VALID)||float(extreme.VALUE)!=-std::numeric_limits<float>::max())return 16;
    FB_RATE_LIMITER tiny;tiny.INITIALVALUE=1000000;tiny.TARGET=1000001;tiny.RISEPERS=0.000001f;tiny.RESET=true;tiny();
    tiny.RESET=false;tiny();if(bool(tiny.VALID)||float(tiny.VALUE)!=1000000)return 17;
    FB_RATE_LIMITER independent;independent.INITIALVALUE=7;independent.ENABLE=false;independent();if(float(independent.VALUE)!=7||bool(independent.BUSY))return 18;
    auto &main=g_config.MAININSTANCE;main.run();if(!bool(main.LIMITVALID)||!bool(main.CHANGING)||std::abs(float(main.APPLIED)-10.2f)>0.0001f)return 19;
    main.RESETLIMIT=true;main.run();if(float(main.APPLIED)!=10||bool(main.CHANGING))return 20;
    std::cout<<"Rate limit passed: asymmetric rates, clamping, cycle changes, enable/reset, zero rates, invalid timing/rates, recovery, extreme values, sub-resolution steps and isolation\n";
}
