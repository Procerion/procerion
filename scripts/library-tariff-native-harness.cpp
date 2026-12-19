// Offline generic tariff arithmetic; illustrative rates, no external price data.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_TARIFF_ENGINE;
    if(strucpp::locatedVarsCount!=0)return 1;
    FB_TARIFF_ENGINE t;
    auto near=[](float a,float b){return std::abs(a-b)<=0.0001f;};
    auto state=[&](float import,float credit,float net,float demand,float fixed,float total,bool valid){
        return near(t.IMPORTCOST,import)&&near(t.EXPORTCREDIT,credit)&&near(t.NETENERGYCOST,net)
            &&near(t.DEMANDCOST,demand)&&near(t.APPLIEDFIXEDCHARGE,fixed)&&near(t.TOTALCOST,total)
            &&bool(t.VALID)==valid;
    };
    auto configure=[&](){t.ENABLE=true;t.IMPORTENERGYKWH=60;t.EXPORTENERGYKWH=10;
        t.IMPORTPRICEPERKWH=1.2f;t.EXPORTPRICEPERKWH=0.5f;t.DEMANDKW=110;t.DEMANDPRICEPERKW=2;t.FIXEDCHARGE=10;};
    t();if(!state(0,0,0,0,0,0,true))return 2;
    configure();t();if(!state(72,5,67,220,10,297,true))return 3;
    for(int i=0;i<100;i++)t();if(!state(72,5,67,220,10,297,true))return 4;
    t.IMPORTPRICEPERKWH=-0.5f;t();if(!state(-30,5,-35,220,10,195,true))return 5;
    t.EXPORTPRICEPERKWH=-0.5f;t();if(!state(-30,-5,-25,220,10,205,true))return 6;
    t.DEMANDKW=0;t.FIXEDCHARGE=0;t();if(!state(-30,-5,-25,0,0,-25,true))return 7;
    t.ENABLE=false;t();if(!state(0,0,0,0,0,0,true))return 8;
    const float bad[]={std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()};
    for(int field=0;field<7;field++)for(float v:bad){configure();
        switch(field){case 0:t.IMPORTENERGYKWH=v;break;case 1:t.EXPORTENERGYKWH=v;break;
        case 2:t.IMPORTPRICEPERKWH=v;break;case 3:t.EXPORTPRICEPERKWH=v;break;case 4:t.DEMANDKW=v;break;
        case 5:t.DEMANDPRICEPERKW=v;break;case 6:t.FIXEDCHARGE=v;break;}
        t();if(!state(0,0,0,0,0,0,false))return 9;
        t.ENABLE=false;t();if(!state(0,0,0,0,0,0,false))return 10;
    }
    for(int field=0;field<5;field++){configure();
        switch(field){case 0:t.IMPORTENERGYKWH=-1;break;case 1:t.EXPORTENERGYKWH=-1;break;
        case 2:t.DEMANDKW=-1;break;case 3:t.DEMANDPRICEPERKW=-1;break;case 4:t.FIXEDCHARGE=-1;break;}
        t();if(!state(0,0,0,0,0,0,false))return 11;
    }
    configure();t();if(!state(72,5,67,220,10,297,true))return 12;
    const float maximum=std::numeric_limits<float>::max();
    t.IMPORTENERGYKWH=maximum;t.IMPORTPRICEPERKWH=2;t();if(bool(t.VALID)||float(t.TOTALCOST)!=0)return 13;
    t.EXPORTENERGYKWH=maximum;t.EXPORTPRICEPERKWH=2;t();
    if(bool(t.VALID)||float(t.NETENERGYCOST)!=0)return 14;
    // Individually representable costs may still overflow the net or total.
    t.IMPORTPRICEPERKWH=1;t.EXPORTPRICEPERKWH=-1;t();if(bool(t.VALID))return 15;
    t.EXPORTENERGYKWH=0;t.DEMANDKW=maximum;t.DEMANDPRICEPERKW=1;t();if(bool(t.VALID))return 16;
    t.IMPORTENERGYKWH=0;t.DEMANDPRICEPERKW=2;t();if(bool(t.VALID))return 17;
    t.ENABLE=false;t();if(!state(0,0,0,0,0,0,true))return 18;
    t.ENABLE=true;t.DEMANDKW=0;t.FIXEDCHARGE=maximum;t();
    if(!bool(t.VALID)||float(t.TOTALCOST)!=maximum)return 19;
    FB_TARIFF_ENGINE independent;independent();if(!bool(independent.VALID)||float(independent.TOTALCOST)!=0)return 20;
    // Negative-price combinations and exact binary fractions across a scenario sweep.
    for(int imported=0;imported<=20;imported++)for(int exported=0;exported<=20;exported++)
    for(int price=-4;price<=4;price++){
        configure();t.IMPORTENERGYKWH=imported;t.EXPORTENERGYKWH=exported;
        t.IMPORTPRICEPERKWH=price*0.25f;t.EXPORTPRICEPERKWH=-price*0.125f;t();
        float expectedImport=imported*price*0.25f,expectedCredit=exported*(-price)*0.125f;
        if(!state(expectedImport,expectedCredit,expectedImport-expectedCredit,220,10,expectedImport-expectedCredit+230,true))return 21;
    }
    auto &main=g_config.MAININSTANCE;main.run();
    if(!bool(main.CALCULATIONVALID)||!near(main.ENERGYCOST,67)||!near(main.DEMANDCOST,220)||!near(main.TOTALCOST,297))return 22;
    main.IMPORTPRICEPERKWH=-0.5f;main.run();if(!near(main.TOTALCOST,195))return 23;
    std::cout<<"Tariff engine passed: components, signed energy prices, disable, invalid/recovery, overflow and deterministic snapshots\n";
}
