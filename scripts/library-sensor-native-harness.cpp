#include "generated.hpp"
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_SENSOR_VALIDATION;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_SENSOR_VALIDATION s;
    auto healthy=[&](float value){s.INPUT=value;s();return bool(s.VALID)&&!bool(s.FAULT)&&float(s.VALUE)==value&&!bool(s.BELOWMIN)&&!bool(s.ABOVEMAX)&&!bool(s.NONFINITE)&&!bool(s.EXTERNALFAULT)&&!bool(s.CONFIGURATIONERROR);};
    if(!healthy(4)||!healthy(20)||!healthy(12))return 2;
    s.INPUT=3.99f;s();if(bool(s.VALID)||!bool(s.FAULT)||!bool(s.BELOWMIN)||bool(s.ABOVEMAX)||float(s.VALUE)!=0)return 3;
    s.INPUT=20.01f;s();if(bool(s.VALID)||!bool(s.ABOVEMAX)||bool(s.BELOWMIN)||float(s.VALUE)!=0)return 4;
    for(float invalid : {std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        s.INPUT=invalid;s();if(!bool(s.FAULT)||!bool(s.NONFINITE)||bool(s.VALID)||bool(s.BELOWMIN)||bool(s.ABOVEMAX)||float(s.VALUE)!=0)return 5;
        if(!healthy(10))return 6;
    }
    s.SENSORFAULT=true;s();if(!bool(s.EXTERNALFAULT)||!bool(s.FAULT)||bool(s.VALID)||float(s.VALUE)!=0)return 7;
    s.INPUT=0;s();if(!bool(s.EXTERNALFAULT)||!bool(s.BELOWMIN))return 8;
    s.ENABLE=false;s();if(bool(s.VALID)||bool(s.FAULT)||bool(s.EXTERNALFAULT)||bool(s.BELOWMIN)||bool(s.NONFINITE)||float(s.VALUE)!=0)return 9;
    s.ENABLE=true;s.SENSORFAULT=false;if(!healthy(12))return 10;
    s.MINVALID=20;s.MAXVALID=20;s();if(!bool(s.CONFIGURATIONERROR)||!bool(s.FAULT)||bool(s.VALID)||bool(s.BELOWMIN)||bool(s.ABOVEMAX))return 11;
    s.MINVALID=30;s();if(!bool(s.CONFIGURATIONERROR))return 12;
    s.MINVALID=std::numeric_limits<float>::quiet_NaN();s();if(!bool(s.CONFIGURATIONERROR))return 13;
    s.MINVALID=4;s.MAXVALID=std::numeric_limits<float>::infinity();s();if(!bool(s.CONFIGURATIONERROR))return 14;
    s.MAXVALID=20;if(!healthy(12))return 15;
    s.MINVALID=-std::numeric_limits<float>::max();s.MAXVALID=std::numeric_limits<float>::max();
    if(!healthy(-std::numeric_limits<float>::max())||!healthy(std::numeric_limits<float>::max()))return 16;
    FB_SENSOR_VALIDATION other;other.INPUT=0;other();if(!bool(other.FAULT)||!bool(s.VALID))return 17;
    auto &main=g_config.MAININSTANCE;main.run();if(!bool(main.MEASUREMENTVALID)||bool(main.SENSORERROR)||float(main.VALIDATEDCURRENTMA)!=12)return 18;
    main.MODULEFAULT=true;main.run();if(bool(main.MEASUREMENTVALID)||!bool(main.SENSORERROR)||float(main.VALIDATEDCURRENTMA)!=0)return 19;
    main.MODULEFAULT=false;main.CURRENTMA=0;main.run();if(bool(main.MEASUREMENTVALID)||!bool(main.SENSORERROR))return 20;
    main.CURRENTMA=16;main.run();if(!bool(main.MEASUREMENTVALID)||float(main.VALIDATEDCURRENTMA)!=16)return 21;
    std::cout<<"Sensor validation passed: inclusive limits, under/overrange, NaN/infinity, invalid ranges, external faults, disable, recovery, finite extremes, independent instances and Main example\n";
}
