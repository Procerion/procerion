#include "generated.hpp"
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_LEAD_LAG;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_LEAD_LAG p;p();if(!bool(p.VALID)||bool(p.RUNA)||bool(p.RUNB)||!bool(p.LEADA))return 2;
    p.DEMAND=1;p();if(!bool(p.RUNA)||bool(p.RUNB)||int(p.COMMANDEDCOUNT)!=1)return 3;
    p.AVAILABLEA=false;p();if(bool(p.RUNA)||!bool(p.RUNB)||bool(p.UNMETDEMAND))return 4;
    p.AVAILABLEA=true;p();if(bool(p.RUNA)||!bool(p.RUNB))return 5;
    p.AVAILABLEB=false;p();if(!bool(p.RUNA)||bool(p.RUNB))return 6;
    p.AVAILABLEA=false;p();if(bool(p.RUNA)||bool(p.RUNB)||!bool(p.UNMETDEMAND)||int(p.COMMANDEDCOUNT))return 7;
    p.AVAILABLEA=true;p.AVAILABLEB=true;p.DEMAND=2;p();if(!bool(p.RUNA)||!bool(p.RUNB)||int(p.COMMANDEDCOUNT)!=2)return 8;
    p.AVAILABLEB=false;p();if(!bool(p.RUNA)||bool(p.RUNB)||!bool(p.UNMETDEMAND)||int(p.COMMANDEDCOUNT)!=1)return 9;
    p.AVAILABLEB=true;p.DEMAND=1;p.ROTATE=true;p();if(!bool(p.LEADA)||!bool(p.ROTATIONPENDING)||!bool(p.RUNA))return 10;
    p();if(!bool(p.LEADA))return 11;
    p.DEMAND=0;p();if(bool(p.LEADA)||bool(p.ROTATIONPENDING)||bool(p.RUNA)||bool(p.RUNB))return 12;
    p();if(bool(p.LEADA))return 13;
    p.ROTATE=false;p();p.ROTATE=true;p();if(!bool(p.LEADA))return 14;
    p.ROTATE=false;p.AUTOALTERNATE=true;
    for(int i=0;i<1000;i++){bool lead=bool(p.LEADA);p.DEMAND=1;p();if(bool(p.RUNA)!=lead||bool(p.RUNB)==lead)return 15;p.DEMAND=0;p();if(bool(p.LEADA)==lead)return 16;}
    p.DEMAND=1;p.ROTATE=true;p();p.ENABLE=false;p();if(bool(p.RUNA)||bool(p.RUNB)||bool(p.ROTATIONPENDING))return 17;
    bool lead=bool(p.LEADA);p.ENABLE=true;p.DEMAND=0;p();if(bool(p.LEADA)!=lead)return 18;
    for(int bad : {-1,3,32767}){p.DEMAND=bad;p();if(bool(p.VALID)||bool(p.RUNA)||bool(p.RUNB)||bool(p.UNMETDEMAND))return 19;}
    p.DEMAND=1;p.INITIALLEADA=false;p.RESET=true;p();if(bool(p.LEADA)||bool(p.RUNA)||bool(p.RUNB)||!bool(p.VALID))return 20;
    p.RESET=false;p();if(bool(p.ROTATIONPENDING)||bool(p.RUNA)||!bool(p.RUNB))return 21;
    FB_LEAD_LAG other;other.DEMAND=1;other();if(!bool(other.RUNA)||!bool(other.LEADA)||bool(p.LEADA))return 22;
    auto &main=g_config.MAININSTANCE;main.run();if(!bool(main.COMMANDA)||bool(main.COMMANDB)||!bool(main.REQUESTVALID))return 23;
    main.PUMPAAVAILABLE=false;main.run();if(bool(main.COMMANDA)||!bool(main.COMMANDB)||bool(main.CAPACITYMISSING))return 24;
    main.PUMPBAVAILABLE=false;main.run();if(!bool(main.CAPACITYMISSING)||bool(main.COMMANDA)||bool(main.COMMANDB))return 25;
    std::cout<<"Lead lag passed: staged demand, sticky fallback, unavailable capacity, deferred/edge rotation, 1000 cycles, disable/reset, invalid requests, isolation and Main example\n";
}
