// Offline signed-kW dispatch tests and idealized meter feedback, no physical I/O.
#include "generated.hpp"
#include <algorithm>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_BATTERY_DISPATCH;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_BATTERY_DISPATCH b;b.MAXCHARGEKW=10;b.MAXDISCHARGEKW=15;
    auto state=[&](float setpoint,float unserved,float charge,float discharge,bool limited,bool blocked,bool valid){
        return float(b.SETPOINTKW)==setpoint && float(b.UNSERVEDKW)==unserved
            && float(b.AVAILABLECHARGEKW)==charge && float(b.AVAILABLEDISCHARGEKW)==discharge
            && bool(b.LIMITED)==limited && bool(b.SOCBLOCKED)==blocked && bool(b.VALID)==valid;
    };
    b();if(!state(0,0,10,15,false,false,true))return 2;
    b.REQUESTKW=20;b();if(!state(15,5,10,15,true,false,true))return 3;
    b.REQUESTKW=-20;b();if(!state(-10,-10,10,15,true,false,true))return 4;
    b.REQUESTKW=5;b();if(!state(5,0,10,15,false,false,true))return 5;
    b.SOCPERCENT=20;b();if(!state(0,5,10,0,true,true,true))return 6;
    b.SOCPERCENT=0;b.REQUESTKW=-5;b();if(!state(-5,0,10,0,false,false,true))return 7;
    b.SOCPERCENT=90;b();if(!state(0,-5,0,15,true,true,true))return 8;
    b.SOCPERCENT=100;b.REQUESTKW=5;b();if(!state(5,0,0,15,false,false,true))return 9;
    b.ENABLE=false;b();if(!state(0,5,0,0,true,false,true))return 10;
    b.REQUESTKW=0;b();if(!state(0,0,0,0,false,false,true))return 11;
    b.ENABLE=true;b.SOCPERCENT=50;b.MAXCHARGEKW=0;b.MAXDISCHARGEKW=0;b.REQUESTKW=1;b();
    if(!state(0,1,0,0,true,false,true))return 12;
    const float bad[]={std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<6;field++)for(float v:bad){
        b.REQUESTKW=20;b.SOCPERCENT=50;b.MINSOCPERCENT=20;b.MAXSOCPERCENT=90;b.MAXCHARGEKW=10;b.MAXDISCHARGEKW=15;
        switch(field){case 0:b.REQUESTKW=v;break;case 1:b.SOCPERCENT=v;break;case 2:b.MINSOCPERCENT=v;break;case 3:b.MAXSOCPERCENT=v;break;case 4:b.MAXCHARGEKW=v;break;case 5:b.MAXDISCHARGEKW=v;break;}
        b();if(!state(0,0,0,0,false,false,false))return 13;
        b.ENABLE=false;b();if(bool(b.VALID))return 14;b.ENABLE=true;
    }
    b.REQUESTKW=20;b.SOCPERCENT=50;b.MINSOCPERCENT=20;b.MAXSOCPERCENT=90;b.MAXCHARGEKW=10;b.MAXDISCHARGEKW=15;
    for(float soc:{-1.0f,101.0f}){b.SOCPERCENT=soc;b();if(bool(b.VALID))return 15;}
    b.SOCPERCENT=50;b.MINSOCPERCENT=90;b();if(bool(b.VALID))return 16;
    b.MINSOCPERCENT=95;b();if(bool(b.VALID))return 17;
    b.MINSOCPERCENT=-1;b();if(bool(b.VALID))return 18;
    b.MINSOCPERCENT=20;b.MAXSOCPERCENT=101;b();if(bool(b.VALID))return 19;
    b.MAXSOCPERCENT=90;b.MAXCHARGEKW=-1;b();if(bool(b.VALID))return 20;
    b.MAXCHARGEKW=10;b.MAXDISCHARGEKW=-1;b();if(bool(b.VALID))return 21;
    b.MAXDISCHARGEKW=15;b();if(!state(15,5,10,15,true,false,true))return 22;
    float maximum=std::numeric_limits<float>::max();b.MAXCHARGEKW=maximum;b.MAXDISCHARGEKW=maximum;
    b.REQUESTKW=maximum;b();if(!state(maximum,0,maximum,maximum,false,false,true))return 23;
    b.REQUESTKW=-maximum;b();if(!state(-maximum,0,maximum,maximum,false,false,true))return 24;
    // Sweep SOC boundaries, both request signs and capability caps.
    b.MAXCHARGEKW=10;b.MAXDISCHARGEKW=15;
    for(int soc=0;soc<=100;soc++)for(int request=-30;request<=30;request++){
        b.SOCPERCENT=soc;b.REQUESTKW=request;b();
        float charge=soc<90?10:0,discharge=soc>20?15:0;
        float expected=std::min(std::max(float(request),-charge),discharge);
        if(!state(expected,request-expected,charge,discharge,expected!=request,
            (request>0&&soc<=20)||(request<0&&soc>=90),true))return 25;
    }
    FB_BATTERY_DISPATCH other;other();if(float(other.SETPOINTKW)!=0||!bool(other.VALID))return 26;
    auto &main=g_config.MAININSTANCE;main.run();
    if(float(main.BATTERYSETPOINTKW)!=15||float(main.PREDICTEDGRIDKW)!=105
        ||float(main.REMAININGOVERLOADKW)!=5||!bool(main.CALCULATIONVALID))return 27;
    for(int i=0;i<100;i++){
        main.ACTUALBATTERYKW=main.BATTERYSETPOINTKW;
        main.MEASUREDGRIDKW=120-float(main.ACTUALBATTERYKW);main.run();
        if(float(main.BATTERYSETPOINTKW)!=15||float(main.PREDICTEDGRIDKW)!=105)return 28;
    }
    main.SOCPERCENT=20;main.run();
    if(float(main.BATTERYSETPOINTKW)!=0||float(main.PREDICTEDGRIDKW)!=120
        ||float(main.REMAININGOVERLOADKW)!=20)return 29;
    main.SOCPERCENT=50;main.ACTUALBATTERYKW=-10;main.MEASUREDGRIDKW=130;main.run();
    if(float(main.BATTERYSETPOINTKW)!=15||float(main.PREDICTEDGRIDKW)!=105)return 30;
    main.ACTUALBATTERYKW=15;main.MEASUREDGRIDKW=65;main.run();
    if(float(main.BATTERYSETPOINTKW)!=0||float(main.PREDICTEDGRIDKW)!=80)return 31;
    main.MEASUREDGRIDKW=std::numeric_limits<float>::quiet_NaN();main.run();
    if(bool(main.CALCULATIONVALID)||float(main.BATTERYSETPOINTKW)!=0)return 32;
    std::cout<<"Battery dispatch passed: signed setpoints, SOC/capacity limits, disable, invalid/recovery and reconstructed-grid feedback\n";
}
