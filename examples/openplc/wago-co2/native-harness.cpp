#include "generated.hpp"
#include <cmath>
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    strucpp::FB_WAGO_750466_CO2 co2;
    co2.TRANSPORTHEALTHY=true;
    for (int raw=-32768;raw<=32767;++raw) {
        co2.RAW=raw;co2();
        const bool expected=raw>=0&&raw<=32760&&(raw%8)==0;
        if(bool(co2.SIGNALVALID)!=expected||bool(co2.VALID)!=expected)return 1;
        if(expected){
            const float ppm=float(raw)*2000.0f/32760.0f;
            if(std::fabs(float(co2.PPM)-ppm)>0.001f)return 2;
            if(std::fabs(float(co2.CURRENT_MA)-(4.0f+16.0f*float(raw)/32760.0f))>0.00001f)return 3;
        } else if(float(co2.PPM)!=0||float(co2.CURRENT_MA)!=0)return 4;
    }
    co2.RAW=3;co2();if(!bool(co2.UNDERRANGE)||bool(co2.VALID))return 5;
    co2.RAW=32761;co2();if(!bool(co2.OVERRANGE)||bool(co2.VALID))return 6;
    co2.RAW=32760;co2();if(std::fabs(float(co2.PPM)-2000)>0.001)return 7;
    co2.TRANSPORTHEALTHY=false;co2();if(bool(co2.VALID)||!bool(co2.SIGNALVALID)||float(co2.PPM)!=0)return 8;
    co2.RAW=0;co2.TRANSPORTHEALTHY=true;co2();if(!bool(co2.VALID)||float(co2.PPM)!=0||float(co2.CURRENT_MA)!=4)return 9;
    co2.RAW=16384;co2();if(std::fabs(float(co2.PPM)-1000.2442f)>0.001)return 10;
    std::cout<<"PASS: all 65536 INT words, standard endpoints, midpoint, status faults, transport gate, no stale output\n";
}
