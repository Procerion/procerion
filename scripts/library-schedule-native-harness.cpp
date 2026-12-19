#include "generated.hpp"
#include <iostream>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_SCHEDULE;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_SCHEDULE s;s();if(bool(s.VALID)||bool(s.ACTIVE)||!bool(s.TIMEFAULT)||int(s.MINUTESTOCHANGE)!=-1)return 2;
    s.TIMEVALID=true;s.WEEKDAY=1;s.MINUTEOFDAY=479;s();if(!bool(s.VALID)||bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=1)return 3;
    s.MINUTEOFDAY=480;s();if(!bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=540)return 4;
    s.MINUTEOFDAY=1020;s();if(bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=900)return 5;
    s.WEEKDAY=5;s();if(bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=3780)return 6;
    int active=0;for(int minute=0;minute<10080;minute++){
        s.WEEKDAY=minute/1440+1;s.MINUTEOFDAY=minute%1440;s();
        bool expected=minute/1440<5 && minute%1440>=480 && minute%1440<1020;
        if(bool(s.ACTIVE)!=expected||!bool(s.VALID)||int(s.MINUTESTOCHANGE)<1)return 7;
        active+=bool(s.ACTIVE);
    }
    if(active!=2700)return 8;
    s.DAYSMASK=64;s.STARTMINUTE=1320;s.ENDMINUTE=360;s.WEEKDAY=7;s.MINUTEOFDAY=1320;s();
    if(!bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=480)return 9;
    s.WEEKDAY=1;s.MINUTEOFDAY=120;s();if(!bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=240)return 10;
    s.MINUTEOFDAY=360;s();if(bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=9600)return 11;
    s.DAYSMASK=0;s();if(!bool(s.VALID)||bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=-1)return 12;
    s.DAYSMASK=127;s.STARTMINUTE=360;s.ENDMINUTE=360;s();if(bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=-1)return 13;
    s.STARTMINUTE=0;s.ENDMINUTE=1439;s.MINUTEOFDAY=1439;s();if(bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=1)return 14;
    s.ENABLE=false;s();if(!bool(s.VALID)||bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=-1)return 15;
    s.ENABLE=true;s.TIMEVALID=false;s();if(bool(s.VALID)||!bool(s.TIMEFAULT)||bool(s.ACTIVE))return 16;
    s.TIMEVALID=true;s.WEEKDAY=8;s();if(bool(s.VALID)||!bool(s.CONFIGURATIONERROR)||bool(s.ACTIVE)||int(s.MINUTESTOCHANGE)!=-1)return 17;
    s.WEEKDAY=1;s.MINUTEOFDAY=1440;s();if(!bool(s.CONFIGURATIONERROR))return 18;
    s.MINUTEOFDAY=0;s.DAYSMASK=128;s();if(!bool(s.CONFIGURATIONERROR))return 19;
    s.DAYSMASK=127;s.STARTMINUTE=-1;s();if(!bool(s.CONFIGURATIONERROR))return 20;
    s.STARTMINUTE=0;s.ENDMINUTE=1440;s();if(!bool(s.CONFIGURATIONERROR))return 21;
    s.ENDMINUTE=1439;s();if(!bool(s.VALID)||!bool(s.ACTIVE)||bool(s.CONFIGURATIONERROR)||bool(s.TIMEFAULT))return 22;
    FB_SCHEDULE other;other();if(bool(other.VALID)||!bool(s.VALID))return 23;
    auto &main=g_config.MAININSTANCE;main.run();if(bool(main.SCHEDULEVALID)||bool(main.SCHEDULED)||int(main.NEXTCHANGEMINUTES)!=-1)return 24;
    main.CLOCKVALID=true;main.run();if(!bool(main.SCHEDULEVALID)||!bool(main.SCHEDULED)||int(main.NEXTCHANGEMINUTES)!=510)return 25;
    main.CURRENTWEEKDAY=6;main.run();if(bool(main.SCHEDULED))return 26;
    std::cout<<"Schedule passed: all 10080 weekly minutes, exact boundaries, next-change countdown, overnight/week wrap, empty schedules, clock quality, disable, invalid inputs, recovery and isolation\n";
}
