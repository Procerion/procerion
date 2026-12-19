// Offline period-budget/dispatch tests, no grid, battery or physical I/O.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_PEAK_SHAVING;
    if(strucpp::locatedVarsCount!=0)return 1;
    auto near=[](float a,float b){return std::abs(a-b)<0.0002f;};
    FB_PEAK_SHAVING p;
    auto configure=[&](){p.ENABLE=true;p.BASEGRIDPOWERKW=120;p.IMPORTLIMITKW=110;
        p.TARGETDEMANDKW=100;p.IMPORTENERGYKWH=60;p.ELAPSEDS=1800;p.PERIODS=3600;
        p.SOCPERCENT=50;p.MINSOCPERCENT=20;p.MAXDISCHARGEKW=30;};
    configure();p();
    if(!bool(p.VALID)||float(p.ALLOWEDIMPORTKW)!=80||float(p.REQUIREDDISCHARGEKW)!=40
        ||float(p.SETPOINTKW)!=30||float(p.PREDICTEDGRIDPOWERKW)!=90||float(p.PROJECTEDDEMANDKW)!=105
        ||!bool(p.LIMITED)||!bool(p.DEMANDUNREACHABLE)||float(p.REMAININGINSTANTOVERLOADKW)!=0)return 2;
    p.MAXDISCHARGEKW=50;p();
    if(float(p.SETPOINTKW)!=40||float(p.PROJECTEDDEMANDKW)!=100||bool(p.LIMITED)||bool(p.DEMANDUNREACHABLE))return 3;
    p.IMPORTLIMITKW=70;p();if(float(p.SETPOINTKW)!=50||float(p.PROJECTEDDEMANDKW)!=95||float(p.ALLOWEDIMPORTKW)!=70)return 4;
    configure();p.ENABLE=false;p();if(float(p.SETPOINTKW)!=0||!bool(p.LIMITED)
        ||float(p.PROJECTEDDEMANDKW)!=120||float(p.REMAININGINSTANTOVERLOADKW)!=10)return 5;
    configure();p.SOCPERCENT=20;p();if(float(p.SETPOINTKW)!=0||!bool(p.DEMANDUNREACHABLE))return 6;
    configure();p.IMPORTENERGYKWH=110;p();
    if(float(p.ALLOWEDIMPORTKW)!=0||float(p.SETPOINTKW)!=30||!bool(p.DEMANDUNREACHABLE)||float(p.PROJECTEDDEMANDKW)!=155)return 7;
    p.BASEGRIDPOWERKW=-50;p();if(float(p.SETPOINTKW)!=0||float(p.PROJECTEDDEMANDKW)!=110||!bool(p.DEMANDUNREACHABLE))return 8;
    configure();p.ELAPSEDS=3600;p.IMPORTENERGYKWH=90;p();
    if(!bool(p.PERIODCOMPLETE)||float(p.SETPOINTKW)!=0||float(p.PROJECTEDDEMANDKW)!=90||bool(p.DEMANDUNREACHABLE))return 9;
    p.IMPORTENERGYKWH=110;p();if(!bool(p.DEMANDUNREACHABLE)||float(p.SETPOINTKW)!=0)return 10;
    configure();p.ELAPSEDS=0;p.IMPORTENERGYKWH=0;p();
    if(float(p.ALLOWEDIMPORTKW)!=100||float(p.SETPOINTKW)!=20||float(p.PROJECTEDDEMANDKW)!=100)return 11;
    p.TARGETDEMANDKW=0;p();if(float(p.ALLOWEDIMPORTKW)!=0||float(p.SETPOINTKW)!=30||!bool(p.DEMANDUNREACHABLE))return 12;
    configure();p.BASEGRIDPOWERKW=-50;p();if(float(p.SETPOINTKW)!=0||float(p.PROJECTEDDEMANDKW)!=60||bool(p.DEMANDUNREACHABLE))return 13;
    const float bad[]={std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<9;field++)for(float v:bad){configure();
        switch(field){case 0:p.BASEGRIDPOWERKW=v;break;case 1:p.IMPORTLIMITKW=v;break;
        case 2:p.TARGETDEMANDKW=v;break;case 3:p.IMPORTENERGYKWH=v;break;case 4:p.ELAPSEDS=v;break;
        case 5:p.PERIODS=v;break;case 6:p.SOCPERCENT=v;break;case 7:p.MINSOCPERCENT=v;break;case 8:p.MAXDISCHARGEKW=v;break;}
        p();if(bool(p.VALID)||float(p.SETPOINTKW)!=0||float(p.PROJECTEDDEMANDKW)!=0||bool(p.PERIODCOMPLETE))return 14;
    }
    for(int field=0;field<8;field++){configure();
        switch(field){case 0:p.IMPORTLIMITKW=-1;break;case 1:p.TARGETDEMANDKW=-1;break;
        case 2:p.IMPORTENERGYKWH=-1;break;case 3:p.ELAPSEDS=-1;break;case 4:p.PERIODS=86401;break;
        case 5:p.SOCPERCENT=101;break;case 6:p.MINSOCPERCENT=100;break;case 7:p.MAXDISCHARGEKW=-1;break;}
        p();if(bool(p.VALID))return 15;
    }
    configure();p.ELAPSEDS=3601;p();if(bool(p.VALID))return 16;
    configure();p.ELAPSEDS=0;p();if(bool(p.VALID))return 17;
    configure();p.PERIODS=1;p.ELAPSEDS=1;p.IMPORTENERGYKWH=std::numeric_limits<float>::max();p();
    if(bool(p.VALID)||float(p.SETPOINTKW)!=0)return 18;
    configure();p();if(!bool(p.VALID)||float(p.SETPOINTKW)!=30)return 19;
    p.IMPORTLIMITKW=0;p.MAXDISCHARGEKW=120;p();
    if(float(p.SETPOINTKW)!=120||float(p.PREDICTEDGRIDPOWERKW)!=0||bool(p.DEMANDUNREACHABLE))return 20;
    // End-of-period tiny remaining interval: finite caps, no divide-by-zero.
    configure();p.ELAPSEDS=3599.9998f;p.IMPORTENERGYKWH=99;p();
    if(!bool(p.VALID)||float(p.ALLOWEDIMPORTKW)!=110||float(p.SETPOINTKW)!=10)return 21;
    FB_PEAK_SHAVING other;other();if(!bool(other.VALID)||float(other.SETPOINTKW)!=0)return 22;
    auto &main=g_config.MAININSTANCE;main.run();
    if(!bool(main.CALCULATIONVALID)||float(main.BATTERYSETPOINTKW)!=30
        ||float(main.ALLOWEDIMPORTKW)!=80||!near(main.PROJECTEDDEMANDKW,105)||!bool(main.DEMANDUNREACHABLE))return 23;
    main.ACTUALBATTERYKW=30;main.MEASUREDGRIDKW=90;main.run();
    if(!bool(main.PEAK.PERIODCOMPLETE)||float(main.BATTERYSETPOINTKW)!=0||!near(main.PROJECTEDDEMANDKW,105))return 24;
    main.NEWPERIOD=true;main.MEASUREDGRIDKW=120;main.ACTUALBATTERYKW=0;main.run();
    if(!bool(main.CALCULATIONVALID)||float(main.BATTERYSETPOINTKW)!=20||!near(main.PROJECTEDDEMANDKW,100))return 25;
    std::cout<<"Peak shaving passed: remaining budget, instant limits, SOC/capacity, completion, invalid/recovery and demand/dispatch composition\n";
}
