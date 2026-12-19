// Offline elapsed-time/checkpoint tests; no persistence backend or physical I/O.
#include "generated.hpp"
#include <cmath>
#include <iostream>
#include <limits>
strucpp::Configuration_CONFIG0 g_config;
int main() {
    using strucpp::FB_RUNTIME_COUNTER;
    if(strucpp::locatedVarsCount!=0) return 1;
    FB_RUNTIME_COUNTER c;
    c();if(int(c.TOTALSECONDS)!=0||!bool(c.VALID)||bool(c.RUNNING)) return 2;
    c.ENABLE=true;c.CYCLETIMES=0.25f;
    for(int i=0;i<3;i++) c();
    if(int(c.TOTALSECONDS)!=0||float(c.FRACTIONS)!=0.75f||!bool(c.RUNNING)) return 3;
    c();if(int(c.TOTALSECONDS)!=1||float(c.FRACTIONS)!=0.0f) return 4;
    c.ENABLE=false;for(int i=0;i<10;i++) c();
    if(int(c.TOTALSECONDS)!=1||bool(c.RUNNING)) return 5;
    c.RESTORE=true;c.SAVEDSECONDS=3600;c.SAVEDFRACTIONS=0.75f;c.ENABLE=true;c();
    if(int(c.TOTALSECONDS)!=3600||float(c.FRACTIONS)!=0.75f||bool(c.RUNNING)) return 6;
    if(std::abs(float(c.HOURS)-(3600.75f/3600.0f))>0.000001f) return 7;
    c.RESTORE=false;c();if(int(c.TOTALSECONDS)!=3601||float(c.FRACTIONS)!=0.0f) return 8;
    c.RESET=true;c.RESTORE=true;c.SAVEDSECONDS=-1;c();
    if(int(c.TOTALSECONDS)!=0||!bool(c.VALID)||bool(c.RUNNING)) return 9;
    c.RESET=false;c.SAVEDSECONDS=123;c.SAVEDFRACTIONS=0.5f;c();
    if(int(c.TOTALSECONDS)!=123||float(c.FRACTIONS)!=0.5f) return 10;
    for(float bad:{-0.1f,1.0f,std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        c.SAVEDFRACTIONS=bad;c();
        if(bool(c.VALID)||int(c.TOTALSECONDS)!=123||float(c.FRACTIONS)!=0.5f) return 11;
    }
    c.SAVEDFRACTIONS=0.5f;c.SAVEDSECONDS=-1;c();if(bool(c.VALID)) return 12;
    c.RESTORE=false;
    for(float bad:{0.0f,-1.0f,std::numeric_limits<float>::infinity(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()}) {
        c.CYCLETIMES=bad;c();
        if(bool(c.VALID)||bool(c.RUNNING)||int(c.TOTALSECONDS)!=123||float(c.FRACTIONS)!=0.5f) return 13;
    }
    c.CYCLETIMES=0.5f;c();if(!bool(c.VALID)||int(c.TOTALSECONDS)!=124) return 14;
    c.RESTORE=true;c.SAVEDSECONDS=2147483646;c.SAVEDFRACTIONS=0.75f;c();
    c.RESTORE=false;c.CYCLETIMES=0.25f;c();
    if(int(c.TOTALSECONDS)!=2147483647||bool(c.OVERFLOW)||!bool(c.VALID)) return 15;
    c.CYCLETIMES=1.0f;c();
    if(!bool(c.OVERFLOW)||bool(c.VALID)||bool(c.RUNNING)||int(c.TOTALSECONDS)!=2147483647) return 16;
    c.ENABLE=false;c();if(!bool(c.OVERFLOW)||bool(c.VALID)) return 17;
    c.RESTORE=true;c.SAVEDSECONDS=1000000000;c.SAVEDFRACTIONS=0.25f;c();
    if(bool(c.OVERFLOW)||!bool(c.VALID)) return 18;
    FB_RUNTIME_COUNTER restarted;
    restarted();if(int(restarted.TOTALSECONDS)!=0) return 19;
    restarted.RESTORE=true;restarted.SAVEDSECONDS=c.TOTALSECONDS;restarted.SAVEDFRACTIONS=c.FRACTIONS;restarted();
    restarted.RESTORE=false;restarted.ENABLE=true;restarted.CYCLETIMES=0.75f;restarted();
    if(int(restarted.TOTALSECONDS)!=1000000001||float(restarted.FRACTIONS)!=0.0f) return 20;
    if(int(c.TOTALSECONDS)!=1000000000) return 21;
    FB_RUNTIME_COUNTER longRun;longRun.ENABLE=true;longRun.CYCLETIMES=0.001f;
    for(int i=0;i<100000;i++) longRun();
    if(int(longRun.TOTALSECONDS)!=100||float(longRun.FRACTIONS)>0.00001f) return 22;
    FB_RUNTIME_COUNTER huge;huge.ENABLE=true;huge.CYCLETIMES=std::numeric_limits<float>::max();huge();
    if(!bool(huge.OVERFLOW)||bool(huge.VALID)) return 23;
    huge.RESET=true;huge();if(bool(huge.OVERFLOW)||int(huge.TOTALSECONDS)!=0) return 24;
    FB_RUNTIME_COUNTER near;near.RESTORE=true;near.SAVEDFRACTIONS=0.99999994f;near();
    near.RESTORE=false;near.ENABLE=true;near.CYCLETIMES=0.00000004f;near();
    if(!(float(near.FRACTIONS)<1.0f)||!bool(near.VALID)) return 25;
    auto &main=g_config.MAININSTANCE;
    main.RESTORECHECKPOINT=true;main.CHECKPOINTSECONDS=7200;main.CHECKPOINTFRACTIONS=0.5f;main.run();
    if(int(main.OPERATINGSECONDS)!=7200||!bool(main.COUNTERVALID)) return 26;
    main.RESTORECHECKPOINT=false;main.MOTORRUNNING=true;
    for(int i=0;i<100;i++) main.run();
    if(int(main.OPERATINGSECONDS)!=7201) return 27;
    std::cout << "Runtime counter passed: enable, carry, reset, restore, invalid inputs, overflow, large checkpoints and independent instances\n";
}
