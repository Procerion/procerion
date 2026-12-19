// Offline kW calculation tests; no battery, load or grid connection.
#include "generated.hpp"
#include <algorithm>
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_GRID_POWER_LIMIT;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_GRID_POWER_LIMIT f;
    auto state=[&](float required,float request,float unserved,float predicted,bool over,bool capped,bool valid) {
        return float(f.REQUIREDREDUCTIONKW)==required && float(f.REDUCTIONREQUESTKW)==request
            && float(f.UNSERVEDREDUCTIONKW)==unserved && float(f.PREDICTEDGRIDPOWERKW)==predicted
            && bool(f.OVERLIMIT)==over && bool(f.CAPACITYLIMITED)==capped && bool(f.VALID)==valid;
    };
    f();if(!state(0,0,0,0,false,false,true)) return 2;
    f.GRIDPOWERKW=120;f.IMPORTLIMITKW=100;f.AVAILABLEREDUCTIONKW=15;f();
    if(!state(20,15,5,105,true,true,true)) return 3;
    f.AVAILABLEREDUCTIONKW=25;f();if(!state(20,20,0,100,true,false,true)) return 4;
    f.AVAILABLEREDUCTIONKW=20;f();if(!state(20,20,0,100,true,false,true)) return 5;
    f.AVAILABLEREDUCTIONKW=0;f();if(!state(20,0,20,120,true,true,true)) return 6;
    f.AVAILABLEREDUCTIONKW=15;f.ENABLE=false;f();if(!state(20,0,20,120,true,false,true)) return 7;
    f.ENABLE=true;f.GRIDPOWERKW=100;f();if(!state(0,0,0,100,false,false,true)) return 8;
    f.GRIDPOWERKW=50;f();if(!state(0,0,0,50,false,false,true)) return 9;
    f.GRIDPOWERKW=-50;f();if(!state(0,0,0,-50,false,false,true)) return 10;
    f.IMPORTLIMITKW=0;f.GRIDPOWERKW=15;f();if(!state(15,15,0,0,true,false,true)) return 11;
    const float invalid[]={std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<3;field++) for(float value:invalid) {
        f.GRIDPOWERKW=120;f.IMPORTLIMITKW=100;f.AVAILABLEREDUCTIONKW=15;
        if(field==0)f.GRIDPOWERKW=value;
        else if(field==1)f.IMPORTLIMITKW=value;else f.AVAILABLEREDUCTIONKW=value;
        f();if(!state(0,0,0,0,false,false,false)) return 12;
        f.ENABLE=false;f();if(!state(0,0,0,0,false,false,false)) return 13;
        f.ENABLE=true;
    }
    f.GRIDPOWERKW=120;f.IMPORTLIMITKW=-1;f.AVAILABLEREDUCTIONKW=15;f();
    if(bool(f.VALID))return 14;
    f.IMPORTLIMITKW=100;f.AVAILABLEREDUCTIONKW=-1;f();if(bool(f.VALID))return 15;
    f.AVAILABLEREDUCTIONKW=15;f();if(!state(20,15,5,105,true,true,true)) return 16;
    const float maximum=std::numeric_limits<float>::max();
    f.GRIDPOWERKW=maximum;f.IMPORTLIMITKW=0;f.AVAILABLEREDUCTIONKW=maximum;f();
    if(!state(maximum,maximum,0,0,true,false,true))return 17;
    f.GRIDPOWERKW=-maximum;f.IMPORTLIMITKW=maximum;f();
    if(!state(0,0,0,-maximum,false,false,true))return 18;
    // Invariants across signed measurements, limits, capacities and enable states.
    for(int power=-20;power<=100;power++) for(int limit=0;limit<=40;limit+=5)
    for(int capacity=0;capacity<=60;capacity+=5) for(int enabled=0;enabled<2;enabled++) {
        f.GRIDPOWERKW=power*0.25f;f.IMPORTLIMITKW=limit*0.25f;
        f.AVAILABLEREDUCTIONKW=capacity*0.25f;f.ENABLE=enabled!=0;f();
        float required=std::max((power-limit)*0.25f,0.0f);
        float request=enabled?std::min(required,capacity*0.25f):0.0f;
        if(!state(required,request,required-request,power*0.25f-request,
            power>limit,enabled && required>capacity*0.25f,true))return 19;
    }
    FB_GRID_POWER_LIMIT other;other();if(float(other.REDUCTIONREQUESTKW)!=0||!bool(other.VALID))return 20;
    auto &main=g_config.MAININSTANCE;main.run();
    if(float(main.REDUCTIONREQUESTKW)!=15||float(main.REMAININGOVERLOADKW)!=5
        ||float(main.PREDICTEDGRIDPOWERKW)!=105||!bool(main.CALCULATIONVALID))return 21;
    main.GRIDPOWERKW=-10;main.run();
    if(float(main.REDUCTIONREQUESTKW)!=0||float(main.PREDICTEDGRIDPOWERKW)!=-10)return 22;
    std::cout << "Grid power limit passed: signed kW, capacity limits, disable, invalid/recovery, extreme values and scenario sweep\n";
}
