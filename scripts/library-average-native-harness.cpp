#include "generated.hpp"
#include <iostream>
#include <limits>
#include <cmath>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_MOVING_AVERAGE;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_MOVING_AVERAGE f;f.WINDOWSIZE=4;
    auto sample=[&](float input,float expected,int count,bool full){f.INPUT=input;f();return bool(f.VALID)&&int(f.SAMPLES)==count&&bool(f.FULL)==full&&std::abs(float(f.VALUE)-expected)<0.001f;};
    if(!sample(2,2,1,false)||!sample(4,3,2,false)||!sample(6,4,3,false)||!sample(8,5,4,true)||!sample(10,7,4,true))return 2;
    f.RESET=true;f();if(bool(f.VALID)||bool(f.FULL)||int(f.SAMPLES)||float(f.VALUE)!=0)return 3;
    f.RESET=false;if(!sample(-4,-4,1,false))return 4;
    f.WINDOWSIZE=1;if(!sample(23,23,1,true))return 5;
    f.ENABLE=false;f();if(bool(f.VALID)||int(f.SAMPLES))return 6;
    f.ENABLE=true;f.WINDOWSIZE=64;for(int i=1;i<=64;i++)if(!sample(float(i),float(i+1)/2,i,i==64))return 7;
    for(int i=65;i<=10000;i++)if(!sample(float(i),float(i)-31.5f,64,true))return 8;
    for(int window : {0,-1,65,32767}) {f.WINDOWSIZE=window;f();if(bool(f.VALID)||int(f.SAMPLES)||float(f.VALUE)!=0)return 9;}
    f.WINDOWSIZE=4;
    for(float invalid : {std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        f.INPUT=invalid;f();if(bool(f.VALID)||int(f.SAMPLES)||bool(f.FULL))return 10;
        if(!sample(5,5,1,false))return 11;
    }
    f.RESET=true;f();f.RESET=false;f.INPUT=std::numeric_limits<float>::max();
    for(int i=0;i<100;i++){f();if(!bool(f.VALID)||!std::isfinite(float(f.VALUE))||float(f.VALUE)!=std::numeric_limits<float>::max())return 12;}
    FB_MOVING_AVERAGE other;other.INPUT=-8;other();if(float(other.VALUE)!=-8||int(other.SAMPLES)!=1)return 13;
    auto &main=g_config.MAININSTANCE;main.run();if(float(main.SMOOTHED)!=10||!bool(main.FILTERVALID)||bool(main.WINDOWFULL))return 14;
    main.MEASUREMENT=20;main.run();if(float(main.SMOOTHED)!=15)return 15;
    std::cout<<"Average passed: warm-up, full window, wraparound, 10000 samples, reset/disable, resizing, invalid input/window, finite extremes, instance isolation and Main example\n";
}
