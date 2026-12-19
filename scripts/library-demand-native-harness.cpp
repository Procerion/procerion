// Offline interval-demand tests, no wall clock, network or physical meter.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_DEMAND_TRACKER;
    if(strucpp::locatedVarsCount!=0)return 1;
    auto near=[](float a,float b){return std::abs(a-b)<=0.0001f;};
    FB_DEMAND_TRACKER d;d.GRIDPOWERKW=120;d.FORECASTPOWERKW=80;d.CYCLETIMES=900;d();
    if(!near(d.IMPORTENERGYKWH,30)||float(d.ELAPSEDS)!=900||float(d.AVERAGEDEMANDKW)!=120
        ||float(d.PROJECTEDDEMANDKW)!=90||bool(d.PERIODCOMPLETE)||!bool(d.VALID))return 2;
    d.GRIDPOWERKW=80;d();d();d();
    if(!near(d.IMPORTENERGYKWH,90)||float(d.ELAPSEDS)!=3600||float(d.AVERAGEDEMANDKW)!=90
        ||float(d.PROJECTEDDEMANDKW)!=90||!bool(d.PERIODCOMPLETE))return 3;
    d.GRIDPOWERKW=999;d();if(!near(d.IMPORTENERGYKWH,90)||float(d.ELAPSEDS)!=3600)return 4;
    d.RESET=true;d();if(float(d.ELAPSEDS)!=0||float(d.IMPORTENERGYKWH)!=0||bool(d.PERIODCOMPLETE))return 5;
    d();if(float(d.ELAPSEDS)!=0)return 6;
    d.RESET=false;d.PERIODS=10;d.CYCLETIMES=6;d.GRIDPOWERKW=3600;d.FORECASTPOWERKW=0;d();
    if(!near(d.IMPORTENERGYKWH,6)||float(d.PROJECTEDDEMANDKW)!=2160)return 7;
    d.CYCLETIMES=100;d();if(!near(d.IMPORTENERGYKWH,10)||float(d.ELAPSEDS)!=10||!bool(d.PERIODCOMPLETE))return 8;
    d.PERIODS=20;d();if(bool(d.VALID)||float(d.ELAPSEDS)!=10)return 9;
    d.RESET=true;d();d.RESET=false;d.ENABLE=false;d();
    if(!bool(d.VALID)||float(d.ELAPSEDS)!=0)return 10;
    d.ENABLE=true;d.GRIDPOWERKW=-100;d.FORECASTPOWERKW=-50;d.CYCLETIMES=5;d();
    if(float(d.IMPORTENERGYKWH)!=0||float(d.PROJECTEDDEMANDKW)!=0||float(d.ELAPSEDS)!=5)return 11;
    d.GRIDPOWERKW=3600;d.FORECASTPOWERKW=3600;d();
    if(!near(d.IMPORTENERGYKWH,5)||float(d.AVERAGEDEMANDKW)!=1800||float(d.PROJECTEDDEMANDKW)!=2700)return 12;
    d.ENABLE=false;d.FORECASTPOWERKW=0;d();
    if(float(d.ELAPSEDS)!=10||float(d.PROJECTEDDEMANDKW)!=2700)return 13;
    d.ENABLE=true;
    const float bad[]={std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<4;field++)for(float value:bad){
        d.GRIDPOWERKW=3600;d.FORECASTPOWERKW=0;d.PERIODS=20;d.CYCLETIMES=5;
        if(field==0)d.GRIDPOWERKW=value;else if(field==1)d.FORECASTPOWERKW=value;
        else if(field==2)d.PERIODS=value;else d.CYCLETIMES=value;
        d();if(bool(d.VALID)||float(d.ELAPSEDS)!=10||!near(d.IMPORTENERGYKWH,5))return 14;
    }
    d.GRIDPOWERKW=3600;d.FORECASTPOWERKW=0;d.PERIODS=20;
    for(float value:{0.0f,-1.0f}){d.CYCLETIMES=value;d();if(bool(d.VALID)||float(d.ELAPSEDS)!=10)return 15;}
    d.CYCLETIMES=5;
    for(float value:{0.0f,0.5f,86401.0f}){d.PERIODS=value;d();if(bool(d.VALID))return 16;}
    d.PERIODS=20;d();if(!bool(d.VALID)||float(d.ELAPSEDS)!=15||!near(d.IMPORTENERGYKWH,10))return 17;
    FB_DEMAND_TRACKER overflow;overflow.PERIODS=86400;overflow.CYCLETIMES=86400;
    overflow.GRIDPOWERKW=std::numeric_limits<float>::max();overflow();
    if(bool(overflow.VALID)||float(overflow.ELAPSEDS)!=0||float(overflow.IMPORTENERGYKWH)!=0)return 18;
    overflow.GRIDPOWERKW=1;overflow();if(!bool(overflow.VALID)||!near(overflow.IMPORTENERGYKWH,24))return 19;
    FB_DEMAND_TRACKER fractional;fractional.PERIODS=100;fractional.CYCLETIMES=0.001f;fractional.GRIDPOWERKW=36;
    for(int i=0;i<99999;i++){fractional();if(bool(fractional.PERIODCOMPLETE))return 20;}
    fractional();if(!bool(fractional.PERIODCOMPLETE)||float(fractional.ELAPSEDS)!=100||!near(fractional.IMPORTENERGYKWH,1))return 21;
    FB_DEMAND_TRACKER independent;independent.ENABLE=false;independent();
    if(float(independent.IMPORTENERGYKWH)!=0||bool(independent.PERIODCOMPLETE))return 22;
    auto &main=g_config.MAININSTANCE;main.run();
    if(float(main.IMPORTENERGYKWH)!=30||float(main.PROJECTEDDEMANDKW)!=90||!bool(main.CALCULATIONVALID))return 23;
    main.GRIDPOWERKW=80;main.run();main.run();main.run();
    if(float(main.AVERAGEDEMANDKW)!=90||!bool(main.PERIODFINISHED))return 24;
    std::cout << "Demand tracker passed: energy, averages, forecasts, period boundaries, pause/reset, invalid/recovery, overflow and independent instances\n";
}
