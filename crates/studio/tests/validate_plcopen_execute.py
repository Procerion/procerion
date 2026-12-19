"""Offline linking/execution of selected PLCopen interoperability fixtures.

Requires current Beremiz, ST-to-C++ and native-object reports. This tests direct
program calls on the host, not PLC scheduling, physical I/O or device deployment.
"""
import argparse
import json
import os
import re
import xml.etree.ElementTree as ET
from pathlib import Path
import subprocess
from validate_plcopen_native import sha256


TIMER_ORACLE = r'''struct TimerOracle {
 int kind;bool previous=false,active=false,ready=true,q=false;int64_t start=0,et=0;
 void step(bool input,int64_t now,int64_t pt){
  if(kind==0){if(!input){active=false;q=false;et=0;}else{if(!active){active=true;start=now;}et=std::min<int64_t>(now-start,pt);q=et==pt;}}
  if(kind==1){if(input){active=false;q=true;et=0;}else{if(previous){active=true;start=now;}if(active){et=std::min<int64_t>(now-start,pt);if(et==pt){active=false;q=false;}}}}
  if(kind==2){if(active){et=std::min<int64_t>(now-start,pt);if(et==pt){active=false;ready=!input;}}if(!active&&!input){ready=true;et=0;}if(ready&&input&&!previous){active=true;ready=false;start=now;et=0;}q=active;}
  previous=input;
 }
};
'''


HARNESSES = {
    'arithmetic-add-native': r'''#include "generated.hpp"
#include <iostream>
int main() {
 float cases[][4]={{0,0,0,0},{1.5f,2.25f,-0.5f,3.25f},{16777216,1,-16777216,0},{-16777216,16777216,1,1},{-3,-4,-5,-12}};
 for(auto& c:cases) {
  strucpp::Program_ARITHMETIC p; p.LEFT=c[0];p.RIGHT=c[1];p.THIRD=c[2];p.run();
  if(float(p.LAMP)!=c[3])return 1;
 }
 std::cout<<"5 REAL cases passed\n";
}''',
    'ld-rising': r'''#include "generated.hpp"
#include <iostream>
int main() {
 for(unsigned sequence=0;sequence<65536;++sequence) {
  strucpp::Program_NATIVELADDER p; bool previous=false,latched=false;
  for(unsigned scan=0;scan<4;++scan) {
   unsigned v=(sequence>>(scan*4))&15;
   bool a=v&1,b=v&2,c=v&4,ack=v&8;
   bool output=(a&&b&&!previous)||c; previous=b;
   if(output)latched=true; if(ack)latched=false;
   p.A=a;p.B=b;p.C=c;p.ACK=ack;p.run();
   if(bool(p.OUTPUT)!=output||bool(p.LATCHED)!=latched||bool(p.NEGOUT))return 2;
  }
 }
 std::cout<<"262144 LD scans across 65536 sequences passed\n";
}''',
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cl', type=Path, required=True)
    parser.add_argument('--vcvars', type=Path, required=True)
    parser.add_argument('--runtime-include', type=Path, required=True)
    parser.add_argument("--stateful", action="store_true", help="Use separate SR/RS fixture evidence directories")
    parser.add_argument("--timers", action="store_true", help="Execute fixed-preset timer fixtures with a controlled scan clock")
    parser.add_argument("--dynamic-pt", action="store_true", help="Use explicit runtime-defined dynamic TIME PT evidence")
    parser.add_argument("--fbd-ctud-chain", action="store_true", help="Use FBD CTUD/timer/numeric consumer evidence")
    parser.add_argument("--fbd-ctud", action="store_true", help="Use FBD CTUD core ST evidence")
    parser.add_argument("--ctud-cascade", action="store_true", help="Use two-network CTUD/timer cascade evidence")
    parser.add_argument("--ctud-timers", action="store_true", help="Use CTUD to timer evidence")
    parser.add_argument("--counters", action="store_true", help="Execute CTU/CTD programs across count/edge/reset states")
    parser.add_argument("--timer-et", action="store_true", help="Use connected TIME ET timer fixtures")
    parser.add_argument("--timer-zero", action="store_true", help="Verify explicit zero-time ST export")
    parser.add_argument("--time-selectors", action="store_true", help="Use TIME SEL/MUX fixtures")
    parser.add_argument("--time-selector-st", action="store_true", help="Use TIME SEL/MUX ST-export fixtures")
    parser.add_argument("--scalar-mux", action="store_true", help="Use BOOL/INT/DINT/REAL MUX fixtures")
    parser.add_argument("--timer-zero-native", action="store_true", help="Use portable native zero-time timer graphs")
    parser.add_argument("--dynamic-counters", action="store_true", help="Use counters with wired INT PV")
    parser.add_argument("--time-comparisons", action="store_true", help="Verify typed TIME comparisons")
    parser.add_argument("--falling-edge", action="store_true", help="Verify portable falling-edge exports")
    parser.add_argument("--ld-timer-et", action="store_true", help="Use native LD timer ET fixtures")
    args = parser.parse_args()
    if args.ld_timer_et:
        args.timer_et = True
    if sum([args.dynamic_pt, args.fbd_ctud_chain, args.fbd_ctud, args.ctud_cascade, args.ctud_timers, args.falling_edge, args.time_comparisons, args.stateful, args.timers, args.counters, args.timer_et, args.timer_zero, args.time_selectors, args.time_selector_st, args.scalar_mux, args.timer_zero_native, args.dynamic_counters]) > 1:
        parser.error("Select one fixture set")
    prefix = "fbd-dynamic-pt" if args.dynamic_pt else "fbd-ctud-chain" if args.fbd_ctud_chain else "fbd-ctud-core" if args.fbd_ctud else "ld-ctud-cascade" if args.ctud_cascade else "ld-ctud-timer" if args.ctud_timers else "ld-timer-et" if args.ld_timer_et else "fbd-falling" if args.falling_edge else "fbd-time-comparison" if args.time_comparisons else "fbd-dynamic-counter" if args.dynamic_counters else "fbd-timer-zero-native" if args.timer_zero_native else "fbd-scalar-mux" if args.scalar_mux else "fbd-time-selector-st" if args.time_selector_st else "fbd-time-selector" if args.time_selectors else "fbd-timer-zero" if args.timer_zero else "fbd-timer-et" if args.timer_et else "plcopen-counter" if args.counters else "plcopen-timer" if args.timers else "plcopen-stateful" if args.stateful else "plcopen"
    cl, vcvars, includes = (p.resolve() for p in (args.cl, args.vcvars, args.runtime_include))
    if vcvars.suffix.lower() != '.bat' or any(c in str(vcvars) for c in '&|<>"^%!\r\n'):
        parser.error('Expected a plain local vcvars batch path')
    root = Path(__file__).resolve().parents[1] / 'target'
    native_dir, cpp_dir, consumer_dir = (root / n for n in (f'{prefix}-native', f'{prefix}-compile', f'{prefix}-beremiz'))
    native = json.loads((native_dir / 'report.json').read_text(encoding='utf-8'))
    compiled = json.loads((cpp_dir / 'report.json').read_text(encoding='utf-8'))
    consumer = json.loads((consumer_dir / 'report.json').read_text(encoding='utf-8'))
    if (consumer.get('commit') != '09bc6831d0d42fafc4c10c04c3678d57f12cb95b'
            or compiled.get('commit') != consumer['commit'] or compiled.get('version') != '0.7.0'):
        parser.error('Expected pinned consumer/compiler reports')
    if sha256(cl) != native['cl_sha256'] or sha256(vcvars) != native['vcvars_sha256']:
        parser.error('Toolchain changed; rerun native compilation')
    headers = {p.relative_to(includes).as_posix(): sha256(p)
               for p in sorted(includes.rglob('*')) if p.is_file()}
    if not headers or headers != native['runtime_headers']:
        parser.error('Runtime headers changed; rerun native compilation')
    harnesses = HARNESSES
    if args.stateful:
        harnesses = {}
        for kind, formula in [("sr", "set || (state && !reset)"), ("rs", "(state || set) && !reset")]:
            harnesses[kind] = r'''#include "generated.hpp"
#include <iostream>
int main() {
 for(unsigned sequence=0;sequence<65536;++sequence) {
  strucpp::Program_IMPORTEDLOGIC p; bool state=false;
  for(unsigned scan=0;scan<8;++scan) {
   bool set=(sequence>>(scan*2))&1, reset=(sequence>>(scan*2+1))&1;
   state=FORMULA;
   p.ENABLE=set; p.RIGHT=reset; p.run();
   if(bool(p.LAMP)!=state)return 1;
  }
 }
 std::cout<<"524288 latch scans across 65536 sequences passed\n";
}
'''.replace("FORMULA", formula)
        for name,first,second in [('sr-rs-cascade','set || (left && !reset)','(right || left) && !reset'),('rs-sr-cascade','(left || set) && !reset','left || (right && !reset)')]:
            source=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_IMPORTEDLOGIC p;bool left=false,right=false;
  for(unsigned scan=0;scan<8;++scan){
   bool set=(sequence>>(scan*2))&1,reset=(sequence>>(scan*2+1))&1;
   left=FIRST;right=SECOND;
   p.ENABLE=set;p.RIGHT=reset;p.run();
   if(bool(p.LAMP)!=left||bool(p.RIGHT)!=right){std::cerr<<"cascade mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"524288 independent latch cascade scans passed\n";
}
'''.replace('FIRST',first).replace('SECOND',second)
            harnesses[name]=source;harnesses[name+'-import-st']=source
        for pair,left_kind,right_kind in [('ton-ton',0,0),('tof-tof',1,1),('tp-tp',2,2),('ton-tof',0,1),('tof-ton',1,0)]:
            source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
int main(){
 const int64_t schedule[]={0,0,1000,1499,1500,2000,2500,4000};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_TIMERCASCADE p;TimerOracle left{LEFT_KIND},right{RIGHT_KIND};
  for(unsigned scan=0;scan<8;++scan){
   bool enable=(sequence>>(scan*2))&1,gate=(sequence>>(scan*2+1))&1;
   int64_t now=base+schedule[scan];left.step(enable,now,1500);right.step(left.q&&gate,now,1000);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.ENABLE=enable;p.GATE=gate;p.run();
   if(bool(p.STAGE)!=left.q||bool(p.LAMP)!=right.q||int64_t(p.ELAPSED1)!=left.et*1000000||int64_t(p.ELAPSED2)!=right.et*1000000){std::cerr<<"timer cascade mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1048576 independent timer cascade scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('LEFT_KIND',str(left_kind)).replace('RIGHT_KIND',str(right_kind))
            for suffix in ['', '-st', '-import-st']:
                harnesses[f'ld-{pair}-cascade{suffix}']=source
            generated=(consumer_dir / f'ld-{pair}-cascade.st').read_text(encoding='utf-8')
            calls=[re.search(r'\bPLCopenLdTimer_'+str(i)+r'\s*\(',generated,re.I) for i in [1,2]]
            stage=re.search(r'Stage\s*:=\s*PLCopenLdTimer_1\.Q\s*;',generated,re.I)
            if not all(calls) or not stage or not calls[0].start()<stage.start()<calls[1].start():
                parser.error('Timer cascade must publish upstream Q before downstream call')
            for i in [1,2]:
                if len(re.findall(r'\bPLCopenLdTimer_'+str(i)+r'\s*\(',generated,re.I))!=1:
                    parser.error('Each native timer instance must be called exactly once')
        timer_oracle=source[source.index('struct TimerOracle'):source.index('int main(){')]
        combined_cases=[(f"{kind_name}-{coil_name}",kind,coil,False)
                        for kind,kind_name in enumerate(["ton","tof","tp"])
                        for coil,coil_name in enumerate(["normal","negated","set","reset"])]
        combined_cases.append(("tp-initial-pulse-normal",2,0,True))
        for label,kind,coil,initial in combined_cases:
            combined=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
ORACLE
int main(){
 const int64_t schedule[]={0,0,1000,1499,1500,3000};
 const int pairs[][2]={{-32768,32767},{32767,-32768},{-1,0},{0,-1},{32767,32767},{-32768,-32768}};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(unsigned sequence=0;sequence<262144;++sequence){
  strucpp::Program_TIMERCOMBINED p;TimerOracle timer{KIND};
  bool previous_a=false,previous_b=INITIAL,lamp=(sequence&1)!=0;p.LAMP=lamp;
  for(unsigned scan=0;scan<6;++scan){
   bool a=(sequence>>(scan*3))&1,b=(sequence>>(scan*3+1))&1,gate=(sequence>>(scan*3+2))&1;
   const auto &pair=pairs[(sequence+scan)%6];bool power=((gate&&a&&!previous_a)||(previous_b&&!b))&&(pair[0]>=pair[1]);
   previous_a=a;previous_b=b;int64_t now=base+schedule[scan];timer.step(power,now,1500);
   if(COIL==0)lamp=timer.q;if(COIL==1)lamp=!timer.q;if(COIL==2&&timer.q)lamp=true;if(COIL==3&&timer.q)lamp=false;
   strucpp::__CURRENT_TIME_NS=now*1000000;p.A=a;p.B=b;p.GATE=gate;p.LEFT=pair[0];p.RIGHT=pair[1];p.run();
   if(bool(p.LAMP)!=lamp||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"combined timer mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"3145728 combined edge/comparison/timer scans passed\n";
}
'''.replace('ORACLE',timer_oracle).replace('KIND',str(kind)).replace('COIL',str(coil)).replace('INITIAL',str(initial).lower())
            for suffix in ['', '-st', '-import-st']:
                harnesses[f'ld-combined-{label}{suffix}']=combined
        harnesses['rising'] = r'''#include "generated.hpp"
#include <iostream>
int main() {
 for(unsigned sequence=0;sequence<65536;++sequence) {
  strucpp::Program_IMPORTEDLOGIC p; bool previous=false;
  for(unsigned scan=0;scan<16;++scan) {
   bool clock=(sequence>>scan)&1;
   bool expected=clock&&!previous; previous=clock;
   p.ENABLE=clock; p.run();
   if(bool(p.LAMP)!=expected)return 1;
  }
 }
 std::cout<<"1048576 rising-edge scans passed\n";
}
'''
    if args.timers:
        harnesses = {}
        for kind in ["ton", "tof", "tp"]:
            harnesses[kind] = r'''#include "generated.hpp"
#include <iostream>
#include <cstdint>
int main() {
 const int64_t schedule[]={0,0,1,1499,1500,1501,2999,3000,3001,4500,4501,6000,7500,9000,10500,12000};
 for(int64_t base: {int64_t(0),int64_t(86400000)}) {
  for(unsigned sequence=0;sequence<65536;++sequence) {
   strucpp::Program_IMPORTEDLOGIC p;
   bool previous=false, active=false, ready=true, output=false;
   int64_t start=0;
   for(unsigned scan=0;scan<16;++scan) {
    bool input=(sequence>>scan)&1;
    int64_t now=base+schedule[scan];
    ORACLE
    previous=input;
    strucpp::__CURRENT_TIME_NS=now*1000000;
    p.ENABLE=input; p.run();
    if(bool(p.LAMP)!=output) {
     std::cerr<<"KIND sequence="<<sequence<<" scan="<<scan<<" time="<<now<<" expected="<<output<<" actual="<<bool(p.LAMP)<<"\n";
     return 1;
    }
   }
  }
 }
 std::cout<<"2097152 timed scans passed\n";
}
'''
            oracle = {
                "ton": "if(!input){active=false;output=false;} else {if(!active){active=true;start=now;} output=(now-start)>=1500;}",
                "tof": "if(input){active=false;output=true;} else {if(previous){active=true;start=now;} if(active && now-start>=1500){active=false;output=false;}}",
                "tp": "if(active && now-start>=1500){active=false;ready=!input;} if(!active && !input)ready=true; if(ready && input && !previous){active=true;ready=false;start=now;} output=active;",
            }[kind]
            harnesses[kind] = harnesses[kind].replace("ORACLE", oracle).replace("KIND",kind)
            harnesses['ld-'+kind]=harnesses[kind]
            harnesses['ld-'+kind+'-st']=harnesses[kind]
    if args.dynamic_counters:
        harnesses={}
        for kind in ["ctu","ctd"]:
            harnesses[kind]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 const int limits[]={-32768,-1,0,1,10,32767};
 for(int seed:{0,10})for(unsigned phase=0;phase<6;++phase)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_DYNAMICCOUNTER p;
  p.LIMIT=seed;p.CLOCK=false;p.CONTROL=true;p.run();p.CONTROL=false;
  SETUP
  if(int(p.COUNT)!=seed)return 2;
  int value=seed;bool previous=false;
  for(unsigned scan=0;scan<8;++scan){
   bool clock=(sequence>>(scan*2))&1,control=(sequence>>(scan*2+1))&1;
   int limit=limits[(phase+scan)%6];
   ORACLE
   previous=clock;
   p.LIMIT=limit;p.CLOCK=clock;p.CONTROL=control;p.run();
   if(int(p.COUNT)!=value||bool(p.Q)!=(EXPECTED)){std::cerr<<"KIND seed="<<seed<<" sequence="<<sequence<<" scan="<<scan<<" PV="<<limit<<" expected CV="<<value<<" actual CV="<<int(p.COUNT)<<"\n";return 1;}
  }
 }
 std::cout<<"6291456 dynamic PV counter scans passed\n";
}
'''.replace("SETUP","p.LIMIT=32767;for(int i=0;i<seed;++i){p.CLOCK=true;p.run();p.CLOCK=false;p.run();}" if kind=="ctu" else "").replace("ORACLE","if(control)value=0;else if(clock&&!previous&&value<limit)++value;" if kind=="ctu" else "if(control)value=limit;else if(clock&&!previous&&value>0)--value;").replace("EXPECTED","value>=limit" if kind=="ctu" else "value<=0").replace("KIND",kind)
    if args.scalar_mux:
        harnesses={}
        types={
            "bool":("bool","false,true"),
            "int":("int16_t","-32768,-1,0,1,32767"),
            "dint":("int32_t","-2147483648,-1,0,1,2147483647"),
            "real":("float","-std::numeric_limits<float>::max(),-0.0f,0.0f,std::numeric_limits<float>::denorm_min(),1.25f,std::numeric_limits<float>::max(),-std::numeric_limits<float>::infinity(),std::numeric_limits<float>::infinity(),std::numeric_limits<float>::quiet_NaN()"),
        }
        for ty,(cpp,values) in types.items():
            for count in [2,16]:
                fixture=f"{ty}-{count}"
                harnesses[fixture]=r'''#include "generated.hpp"
#include <cstdint>
#include <cstring>
#include <limits>
#include <iostream>
template<typename T> bool same(T a,T b){return a==b;}
template<> bool same<float>(float a,float b){uint32_t x,y;std::memcpy(&x,&a,4);std::memcpy(&y,&b,4);return x==y;}
int main(){
 using Value=VALUE;
 const Value values[]={VALUES};
 strucpp::Program_SCALARMUX p;
 uint64_t checks=0;
 for(Value left:values)for(Value right:values)for(int index=-32768;index<=32767;++index){
  p.LEFT=left;p.RIGHT=right;p.INDEX=index;
  Value expected=(index>=0&&index<COUNT)?(index%2?right:left):Value{};
  p.run();Value actual=p.LAMP;
  if(!same(actual,expected)){std::cerr<<"FIXTURE index="<<index<<" expected="<<expected<<" actual="<<actual<<"\n";return 1;}
  ++checks;
 }
 std::cout<<checks<<" exact scalar MUX checks passed\n";
}
'''.replace("VALUES",values).replace("VALUE",cpp).replace("COUNT",str(count)).replace("FIXTURE",fixture)
    if args.time_selectors or args.time_selector_st:
        harnesses = {}
        for kind in ["sel","mux","mux16"]:
            harnesses[kind] = r'''#include "generated.hpp"
#include <cstdint>
#include <iostream>
int main() {
 const int64_t values[]={0,1,999999,1000000,1500000000,86400000000000};
 strucpp::Program_TIMESELECT p;
 uint64_t checks=0;
 for(int64_t left:values)for(int64_t right:values) {
  for(int index=FIRST;index<=LAST;++index) {
   p.LEFT=left;p.RIGHT=right;CONTROL;
   int64_t expected=EXPECTED;
   p.run();
   if(int64_t(p.LAMP)!=expected){std::cerr<<"KIND index="<<index<<" expected="<<expected<<" actual="<<int64_t(p.LAMP)<<"\n";return 1;}
   ++checks;
  }
 }
 std::cout<<checks<<" exact TIME selector checks passed\n";
}
'''.replace("FIRST","0" if kind=="sel" else "-32768").replace("LAST","1" if kind=="sel" else "32767").replace("CONTROL","p.GATE=bool(index)" if kind=="sel" else "p.INDEX=index").replace("EXPECTED","index?right:left" if kind=="sel" else ("(index>=0&&index<16)?(index%2?right:left):0" if kind=="mux16" else "index==0?left:index==1?right:0")).replace("KIND",kind)
    if args.timer_zero or args.timer_zero_native:
        harnesses = {}
        for kind in ["ton","tof","tp"]:
            harnesses[kind] = r'''#include "generated.hpp"
#include <cstdint>
#include <iostream>
int main() {
 for(int64_t base: {int64_t(0),int64_t(86400000)}) {
  for(unsigned sequence=0;sequence<65536;++sequence) {
   strucpp::Program_TIMERET p;
   for(unsigned scan=0;scan<16;++scan) {
    bool input=(sequence>>scan)&1;
    strucpp::__CURRENT_TIME_NS=(base+scan)*1000000;
    p.ENABLE=input;p.run();
    if(bool(p.LAMP)!=(EXPECTED)||int64_t(p.ELAPSED)!=0)return 1;
   }
  }
 }
 std::cout<<"2097152 explicit zero-time Q/ET scans passed\n";
}
'''.replace("EXPECTED","false" if kind=="tp" else "input")
    if args.timer_et:
        harnesses = {}
        for fixture in sorted(p.stem for p in (root / f"{prefix}-tests").glob("*.xml")):
            kind = fixture.split("-pt")[0]
            if kind not in ("ton", "tof", "tp"):
                parser.error("Unexpected timer ET fixture")
            preset_fixture=fixture.removesuffix("-import-st") if args.ld_timer_et and fixture.endswith("-import-st") else fixture[:-3] if args.ld_timer_et and fixture.endswith("-st") else fixture
            tree = ET.parse(root / f"{prefix}-tests" / (preset_fixture + ".xml"))
            ns = {"p": "http://www.plcopen.org/xml/tc6_0201"}
            blocks = [b for b in tree.findall(".//p:block", ns) if b.get("typeName", "").lower() == kind]
            if len(blocks) != 1:
                parser.error("Expected one standard timer")
            if args.ld_timer_et and not fixture.endswith("-st"):
                instance=blocks[0].get("instanceName", "")
                generated=(consumer_dir / (fixture+".st")).read_text(encoding="utf-8")
                if not instance or len(re.findall(r"\b"+re.escape(instance)+r"\s*\(",generated,re.I)) != 1:
                    parser.error("Native LD must call its timer exactly once")
                et=re.search(r"Elapsed\s*:=\s*"+re.escape(instance)+r"\.ET\s*;",generated,re.I)
                q=re.search(r"Lamp\s*:=\s*"+re.escape(instance)+r"\.Q\s*;",generated,re.I)
                if not et or not q or et.start()>=q.start():
                    parser.error("Native LD must copy ET before the Q coil assignment")
            # Each fixture retains its fixed PT; no generated ST is rewritten.
            preset_refs = blocks[0].findall("./p:inputVariables/p:variable[@formalParameter='PT']/p:connectionPointIn/p:connection", ns)
            if len(preset_refs) != 1:
                parser.error("Expected a fixed PT connection")
            presets = [v for v in tree.findall(".//p:inVariable", ns) if v.get("localId") == preset_refs[0].get("refLocalId")]
            literal = presets[0].findtext("p:expression", namespaces=ns) if len(presets) == 1 else ""
            match = re.fullmatch(r"T#([0-9]+)MS", literal.upper())
            if not match or int(match[1]) not in (0,1,1500,3600000,86400000):
                parser.error("Expected a declared boundary-test preset")
            preset = int(match[1])
            schedule = sorted([0,0,1,max(preset-1,0),preset,preset+1,max(2*preset-1,0),2*preset,2*preset+1,3*preset,3*preset+1,4*preset,5*preset,6*preset,7*preset,8*preset])
            oracle = {
                "ton": "if(!input){active=false;output=false;elapsed=0;} else {if(!active){active=true;start=now;} elapsed=std::min<int64_t>(now-start,PRESET);output=elapsed==PRESET;}",
                "tof": "if(input){active=false;output=true;elapsed=0;} else {if(previous){active=true;start=now;} if(active){elapsed=std::min<int64_t>(now-start,PRESET);if(elapsed==PRESET){active=false;output=false;}}}",
                "tp": "if(active){elapsed=std::min<int64_t>(now-start,PRESET);if(elapsed==PRESET){active=false;ready=!input;}} if(!active&&!input){ready=true;elapsed=0;} if(ready&&input&&!previous){active=true;ready=false;start=now;elapsed=0;} output=active;",
            }[kind]
            # Explicit zero-delay expectation, separate from positive-preset state rules.
            zero_output = "false" if kind == "tp" else "input"
            oracle = f"if(PRESET==0){{output={zero_output};elapsed=0;}}else{{{oracle}}}"
            harnesses[fixture] = r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
int main() {
 const int64_t schedule[]={SCHEDULE};
 for(int64_t base: {int64_t(0),int64_t(86400000)}) {
  for(unsigned sequence=0;sequence<65536;++sequence) {
   strucpp::Program_TIMERET p;
   if(bool(p.LAMP)||int64_t(p.ELAPSED)!=0)return 2;
   bool previous=false,active=false,ready=true,output=false;
   int64_t start=0,elapsed=0;
   for(unsigned scan=0;scan<16;++scan) {
    bool input=(sequence>>scan)&1;
    int64_t now=base+schedule[scan];
    ORACLE
    previous=input;
    strucpp::__CURRENT_TIME_NS=now*1000000;
    p.ENABLE=input;p.run();
    if(bool(p.LAMP)!=output || int64_t(p.ELAPSED)!=elapsed*1000000) {
     std::cerr<<"KIND sequence="<<sequence<<" scan="<<scan<<" time="<<now<<" expected Q="<<output<<" actual Q="<<bool(p.LAMP)<<" expected ET(ms)="<<elapsed<<" actual ET(ns)="<<int64_t(p.ELAPSED)<<"\n";
     return 1;
    }
   }
  }
 }
 std::cout<<"2097152 wired ET and Q timed scans passed\n";
}
'''.replace("ORACLE",oracle).replace("KIND",fixture).replace("PRESET",str(preset)).replace("SCHEDULE", ",".join(map(str,schedule)))
    if args.counters:
        harnesses = {}
        for kind in ["ctu", "ctd"]:
            tree = ET.parse(root / f"{prefix}-tests" / (kind + ".xml"))
            blocks = [n for n in tree.findall(".//{http://www.plcopen.org/xml/tc6_0201}block") if n.get("typeName", "").lower() == kind]
            if len(blocks) != 1 or not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", blocks[0].get("instanceName", "")):
                parser.error("Expected one named standard counter")
            instance = blocks[0].get("instanceName").upper()
            harnesses[kind] = r'''#include "generated.hpp"
#include <iostream>
int main() {
 for(unsigned seed=0;seed<=10;++seed) {
  for(unsigned sequence=0;sequence<65536;++sequence) {
   strucpp::Program_IMPORTEDLOGIC p;
   p.ENABLE=false;p.RIGHT=true;p.run();
   p.RIGHT=false;
   unsigned pulses=SEEDPULSES;
   for(unsigned i=0;i<pulses;++i){p.ENABLE=true;p.run();p.ENABLE=false;p.run();}
   if(int(p.INSTANCE.CV)!=int(seed))return 2;
   int value=seed;bool previous=false;
   for(unsigned scan=0;scan<8;++scan) {
    bool clock=(sequence>>(scan*2))&1, control=(sequence>>(scan*2+1))&1;
    ORACLE
    previous=clock;
    p.ENABLE=clock;p.RIGHT=control;p.run();
    if(int(p.INSTANCE.CV)!=value || bool(p.LAMP)!=(OUTPUT)) {
     std::cerr<<"KIND seed="<<seed<<" sequence="<<sequence<<" scan="<<scan<<" expected CV="<<value<<" actual="<<int(p.INSTANCE.CV)<<"\n";
     return 1;
    }
   }
  }
 }
 std::cout<<"5767168 counter verification scans passed\n";
}
'''
            harnesses[kind] = harnesses[kind].replace("INSTANCE", instance).replace("KIND",kind).replace("SEEDPULSES", "seed" if kind=="ctu" else "10-seed").replace("OUTPUT", "value>=10" if kind=="ctu" else "value<=0").replace("ORACLE", "if(control)value=0;else if(clock&&!previous&&value<10)++value;" if kind=="ctu" else "if(control)value=10;else if(clock&&!previous&&value>0)--value;")
            for suffix in ['', '-st', '-import-st']:
                fixture=f'ld-{kind}{suffix}'
                # Check the wired public CV, independent of generated instance names.
                harnesses[fixture]=harnesses[kind].replace(f'p.{instance}.CV','p.COUNT')
            generated=(consumer_dir / f'ld-{kind}.st').read_text(encoding='utf-8')
            if len(re.findall(r'\bPLCopenLdCounter_1\s*\(',generated,re.I))!=1:
                parser.error('Each native LD counter instance must be called exactly once')
            call=re.search(r'\bPLCopenLdCounter_1\s*\(',generated,re.I)
            cv=re.search(r'Count\s*:=\s*PLCopenLdCounter_1\.CV\s*;',generated,re.I)
            coil=re.search(r'Lamp\s*:=\s*PLCopenLdCounter_1\.Q\s*;',generated,re.I)
            if not call or not cv or not coil or not call.start()<cv.start()<coil.start():
                parser.error('Native LD counter must publish CV and Q in source order')
        for counter in ['ctu','ctd']:
            for timer_kind,timer_name in enumerate(['ton','tof','tp']):
                fixture=f'ld-{counter}-{timer_name}'
                source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
int main(){
 const int64_t schedule[]={0,0,1000,1499,1500,2000,2500,4000};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_COUNTERTIMER p;TimerOracle timer{TIMER_KIND};int value=0;bool previous=false;
  for(unsigned scan=0;scan<8;++scan){
   bool clock=(sequence>>(scan*2))&1,control=(sequence>>(scan*2+1))&1;
   COUNTER_UPDATE
   previous=clock;int64_t now=base+schedule[scan];timer.step(COUNTER_OUTPUT,now,1500);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.ENABLE=clock;p.RIGHT=control;p.run();
   if(int(p.COUNT)!=value||bool(p.LAMP)!=timer.q||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"counter/timer mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1048576 independent counter/timer scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('TIMER_KIND',str(timer_kind)).replace('COUNTER_UPDATE','if(control)value=0;else if(clock&&!previous&&value<2)++value;' if counter=='ctu' else 'if(control)value=2;else if(clock&&!previous&&value>0)--value;').replace('COUNTER_OUTPUT','value>=2' if counter=='ctu' else 'value<=0')
                for suffix in ['', '-st', '-import-st']:
                    harnesses[fixture+suffix]=source
                generated=(consumer_dir / (fixture+'.st')).read_text(encoding='utf-8')
                patterns=[r'\bPLCopenLdCounter_1\s*\(',r'Count\s*:=\s*PLCopenLdCounter_1\.CV\s*;',r'\bPLCopenLdTimer_1\s*\(',r'Elapsed\s*:=\s*PLCopenLdTimer_1\.ET\s*;',r'Lamp\s*:=\s*PLCopenLdTimer_1\.Q\s*;']
                matches=[re.search(pattern,generated,re.I) for pattern in patterns]
                if not all(matches) or [m.start() for m in matches]!=sorted(m.start() for m in matches):
                    parser.error('Counter call/CV and timer call/ET/coil must follow source order')
                if any(len(re.findall(patterns[i],generated,re.I))!=1 for i in [0,2]):
                    parser.error('Each mixed-network instance must be called exactly once')
        for counter in ['ctu','ctd']:
            fixture=f'ld-{counter}-cv-compare'
            source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
int main(){
 const int64_t schedule[]={0,0,1000,1499,1500,3000};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(unsigned sequence=0;sequence<262144;++sequence){
  strucpp::Program_COUNTERCOMPARE p;TimerOracle timer{0};int value=0;bool previous=false;
  for(unsigned scan=0;scan<6;++scan){
   bool clock=(sequence>>(scan*3))&1,control=(sequence>>(scan*3+1))&1,gate=(sequence>>(scan*3+2))&1;
   COUNTER_UPDATE
   previous=clock;int64_t now=base+schedule[scan];timer.step(gate&&value>=1,now,1500);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.ENABLE=clock;p.RIGHT=control;p.GATE=gate;p.run();
   if(int(p.COUNT)!=value||bool(p.STAGE)!=(COUNTER_OUTPUT)||bool(p.LAMP)!=timer.q||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"prior CV comparison mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"3145728 prior CV comparison scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('COUNTER_UPDATE','if(control)value=0;else if(clock&&!previous&&value<2)++value;' if counter=='ctu' else 'if(control)value=2;else if(clock&&!previous&&value>0)--value;').replace('COUNTER_OUTPUT','value>=2' if counter=='ctu' else 'value<=0')
            for suffix in ['', '-st', '-import-st']:
                harnesses[fixture+suffix]=source
            generated=(consumer_dir / (fixture+'.st')).read_text(encoding='utf-8')
            cv=re.search(r'Count\s*:=\s*PLCopenLdCounter_1\.CV\s*;',generated,re.I)
            comparison=re.search(r'GE\s*\(Count,\s*1\)',generated,re.I)
            timer=re.search(r'\bPLCopenLdTimer_1\s*\(',generated,re.I)
            if not cv or not comparison or not timer or not cv.start()<comparison.start()<timer.start():
                parser.error('Later comparison must read current earlier-network CV')
        for output in ['qu','qd']:
            fixture=f'ld-ctud-{output}'
            source=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned seed=0;seed<=2;++seed)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_UPDOWNCOUNTER p;
  p.ENABLE=false;p.DOWN=false;p.RIGHT=true;p.LOAD=false;p.run();p.RIGHT=false;
  for(unsigned i=0;i<seed;++i){p.ENABLE=true;p.run();p.ENABLE=false;p.run();}
  if(int(p.COUNT)!=int(seed))return 2;
  int value=seed;bool previous_up=false,previous_down=false;
  for(unsigned scan=0;scan<4;++scan){
   unsigned bits=(sequence>>(scan*4))&15;bool up=bits&1,down=bits&2,reset=bits&4,load=bits&8;
   bool rising_up=up&&!previous_up,rising_down=down&&!previous_down;
   if(reset)value=0;else if(load)value=2;else if(!(rising_up&&rising_down)){if(rising_up&&value<2)++value;else if(rising_down&&value>0)--value;}
   previous_up=up;previous_down=down;
   p.ENABLE=up;p.DOWN=down;p.RIGHT=reset;p.LOAD=load;p.run();
   if(int(p.COUNT)!=value||bool(p.LAMP)!=(OUTPUT)){std::cerr<<"CTUD mismatch seed="<<seed<<" sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"786432 CTUD verification scans passed\n";
}
'''.replace('OUTPUT','value>=2' if output=='qu' else 'value<=0')
            for suffix in ['', '-st', '-import-st']:
                harnesses[fixture+suffix]=source
            generated=(consumer_dir / (fixture+'.st')).read_text(encoding='utf-8')
            call=re.search(r'\bPLCopenLdCounter_1\s*\(',generated,re.I)
            cv=re.search(r'Count\s*:=\s*PLCopenLdCounter_1\.CV\s*;',generated,re.I)
            coil=re.search(r'Lamp\s*:=\s*PLCopenLdCounter_1\.'+output+r'\s*;',generated,re.I)
            if not call or not cv or not coil or not call.start()<cv.start()<coil.start():
                parser.error('CTUD call, CV and selected QU/QD must follow source order')
            if len(re.findall(r'\bPLCopenLdCounter_1\s*\(',generated,re.I))!=1:
                parser.error('CTUD must be called exactly once per network')
    if args.dynamic_pt:
        harnesses={}
        for kind,name in enumerate(['ton','tof','tp']):
            source=r'''#include "generated.hpp"
#include <cstdint>
#include <iostream>
struct Reference {
 enum Phase {Ready,Timing,Done};Phase phase=Ready;
 bool previous=false,q=false;int64_t start=0,et=0;
 void advance(int64_t now,int64_t pt,bool completed_q){
  if(now-start>=pt){phase=Done;et=pt;q=completed_q;}else et=now-start;
 }
 void call(bool input,int64_t pt,int64_t now){
  if(KIND==0){
   if(phase==Ready&&!previous&&input){phase=Timing;start=now;q=false;}
   else if(!input){phase=Ready;et=0;q=false;}
   else if(phase==Timing)advance(now,pt,true);
  }
  if(KIND==1){
   if(phase==Ready&&previous&&!input){phase=Timing;start=now;}
   else if(input){phase=Ready;et=0;q=true;}
   else if(phase==Timing){advance(now,pt,false);if(phase==Timing)q=true;}
  }
  if(KIND==2){
   if(phase==Ready&&!previous&&input){phase=Timing;start=now;q=true;}
   else if(phase==Timing)advance(now,pt,false);
   if(!input&&phase==Done){phase=Ready;et=0;}
  }
  previous=input;
 }
};
int main(){
 const int64_t presets[]={-1500000000LL,-1000000LL,0,1000000LL,1500000000LL,3000000000LL};
 const int64_t schedules[2][6]={{0,0,1000,1500,2500,4000},{0,1000,1500,3000,4000,6000}};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(auto &schedule:schedules)for(unsigned durations=0;durations<1296;++durations)for(unsigned inputs=0;inputs<16;++inputs){
  strucpp::Program_DYNAMICTIMER p;Reference reference;unsigned choices=durations;
  for(unsigned scan=0;scan<6;++scan){
   bool input=scan<4?bool((inputs>>scan)&1):scan==4;
   int64_t pt=scan<4?presets[choices%6]:scan==4?3000000000LL:1000000LL;if(scan<4)choices/=6;
   int64_t now=(base+schedule[scan])*1000000;reference.call(input,pt,now);
   strucpp::__CURRENT_TIME_NS=now;p.ENABLE=input;p.DELAY=pt;p.run();
   if(bool(p.LAMP)!=reference.q||int64_t(p.ELAPSED)!=reference.et){std::cerr<<"Dynamic PT mismatch durations="<<durations<<" inputs="<<inputs<<" scan="<<scan<<" PT(ns)="<<pt<<" expected Q="<<reference.q<<" actual Q="<<bool(p.LAMP)<<" expected ET="<<reference.et<<" actual ET="<<int64_t(p.ELAPSED);return 1;}
  }
 }
 std::cout<<"497664 runtime-defined dynamic PT verification scans passed\n";
}
'''.replace('KIND',str(kind))
            for suffix in ['', '-native', '-import-st']:harnesses[name+suffix]=source
            zero=source.replace('durations<1296','durations<1').replace('int64_t pt=scan<4?presets[choices%6]:scan==4?3000000000LL:1000000LL;','int64_t pt=0;').replace('497664 runtime-defined','384 runtime-defined')
            for suffix in ['-native','-import-st']:harnesses[name+'-zero'+suffix]=zero
    if args.fbd_ctud_chain:
        harnesses={}
        for lower in [False,True]:
            for kind,name in enumerate(['ton','tof','tp']):
                label=('qd' if lower else 'qu')+'-'+name
                source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
int main(){
 const int64_t schedules[2][6]={{0,0,1000,1500,2500,4000},{0,1000,1500,3000,4000,5500}};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(auto &schedule:schedules)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_FBDCHAIN p;TimerOracle timer{KIND};int value=0;bool previous_up=false,previous_down=false;
  for(unsigned scan=0;scan<6;++scan){
   unsigned bits=scan<4?(sequence>>(scan*4))&15:0;bool up=bits&1,down=bits&2,reset=bits&4,load=bits&8;
   bool rise_up=up&&!previous_up,rise_down=down&&!previous_down;
   if(reset)value=0;else if(load)value=2;else if(!(rise_up&&rise_down)){if(rise_up&&value<2)++value;else if(rise_down&&value>0)--value;}
   previous_up=up;previous_down=down;int64_t now=base+schedule[scan];timer.step(SELECT,now,1500);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.UP=up;p.DOWN=down;p.RESET=reset;p.LOAD=load;p.run();
   if(int(p.COUNT)!=value||bool(p.UPPER)!=(value>=2)||bool(p.LOWER)!=(value<=0)||float(p.ADJUSTED)!=float(value+1)||bool(p.LAMP)!=timer.q||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"FBD CTUD chain mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1572864 FBD CTUD chain verification scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('KIND',str(kind)).replace('SELECT','value<=0' if lower else 'value>=2')
                for suffix in ['', '-st', '-import-st']:harnesses[label+suffix]=source
                generated=(consumer_dir/(label+'.st')).read_text(encoding='utf-8')
                counters=list(re.finditer(r'\b(PLCopenCounter_\d+)\s*\(',generated,re.I));timers=list(re.finditer(r'\b(PLCopenTimer_\d+)\s*\(',generated,re.I))
                add=re.search(r'\bADD\s*\(',generated,re.I)
                if len(counters)!=1 or len(timers)!=1 or not add or not(counters[0].start()<timers[0].start() and counters[0].start()<add.start()):parser.error('Counter must be called once before timer and numeric consumers')
                if not re.search(r'IN\s*:=\s*'+counters[0].group(1)+r'\.'+('QD' if lower else 'QU')+r'\b',generated,re.I):parser.error('Timer must consume selected CTUD output')
    if args.fbd_ctud:
        harnesses={}
        for dynamic in [False,True]:
            source=r'''#include "generated.hpp"
#include <iostream>
int main(){
 const int limits[]={-32768,-1,0,1,2,32767};
 for(unsigned phase=0;phase<PHASES;++phase)for(unsigned seed=0;seed<=2;++seed)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_FBDCOUNTER p;p.UP=false;p.DOWN=false;p.RESET=true;p.LOAD=false;p.LIMIT=2;p.run();p.RESET=false;
  for(unsigned i=0;i<seed;++i){p.UP=true;p.run();p.UP=false;p.run();}
  if(int(p.COUNT)!=int(seed)||bool(p.UPPER)!=(seed>=2)||bool(p.LOWER)!=(seed==0))return 2;
  int value=seed;bool previous_up=false,previous_down=false;
  for(unsigned scan=0;scan<4;++scan){
   unsigned bits=(sequence>>(scan*4))&15;bool up=bits&1,down=bits&2,reset=bits&4,load=bits&8;
   int pv=PV;bool rise_up=up&&!previous_up,rise_down=down&&!previous_down;
   if(reset)value=0;else if(load)value=pv;else if(!(rise_up&&rise_down)){if(rise_up&&value<pv)++value;else if(rise_down&&value>0)--value;}
   previous_up=up;previous_down=down;
   p.UP=up;p.DOWN=down;p.RESET=reset;p.LOAD=load;p.LIMIT=pv;p.run();
   if(int(p.COUNT)!=value||bool(p.UPPER)!=(value>=pv)||bool(p.LOWER)!=(value<=0)){std::cerr<<"FBD CTUD mismatch seed="<<seed<<" phase="<<phase<<" sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"SCANS FBD CTUD verification scans passed\n";
}
'''.replace('PHASES','6' if dynamic else '1').replace('PV','limits[(phase+scan)%6]' if dynamic else '2').replace('SCANS','4718592' if dynamic else '786432')
            label='dynamic' if dynamic else 'fixed'
            for suffix in ['', '-native', '-import-st']:harnesses[label+suffix]=source
            generated=(consumer_dir/(label+'-native.st')).read_text(encoding='utf-8')
            calls=re.findall(r'\b(PLCopenCounter_\d+)\s*\(',generated,re.I)
            if len(calls)!=1:parser.error('Native CTUD must call one separate instance exactly once')
            for output in ['QU','QD','CV']:
                if not re.search(r'\b'+calls[0]+r'\.'+output+r'\b',generated,re.I):parser.error('Native CTUD must publish all three outputs')
    if args.ctud_cascade:
        harnesses={}
        for lower in [False,True]:
            for first,second,label in [(0,1,'ton-tof'),(1,2,'tof-tp'),(2,0,'tp-ton')]:
                fixture=('qd' if lower else 'qu')+'-'+label
                source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
struct CounterOracle {
 int value=0;bool previous_up=false,previous_down=false;
 void step(bool up,bool down,bool reset,bool load){
  bool rise_up=up&&!previous_up,rise_down=down&&!previous_down;
  if(reset)value=0;else if(load)value=1;else if(!(rise_up&&rise_down)){if(rise_up&&value<1)++value;else if(rise_down&&value>0)--value;}
  previous_up=up;previous_down=down;
 }
};
int main(){
 const int64_t schedules[2][6]={{0,0,1000,1500,2500,4000},{0,1000,1500,3000,4000,5500}};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(auto &schedule:schedules)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_COUNTERCASCADE p;CounterOracle a,b;TimerOracle first{FIRST},second{SECOND};
  for(unsigned scan=0;scan<6;++scan){
   unsigned bits=scan<4?(sequence>>(scan*4))&15:0;bool up=bits&1,down=bits&2,reset=bits&4,load=bits&8;
   int64_t now=base+schedule[scan];a.step(up,down,reset,load);first.step(SELECT_A,now,1500);
   b.step(first.q,down,reset,load);second.step(SELECT_B,now,500);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.ENABLE=up;p.DOWN=down;p.RIGHT=reset;p.LOAD=load;p.run();
   if(int(p.COUNT)!=a.value||int(p.COUNT2)!=b.value||bool(p.STAGE)!=first.q||bool(p.LAMP)!=second.q||int64_t(p.ELAPSED)!=first.et*1000000||int64_t(p.ELAPSED2)!=second.et*1000000){std::cerr<<"CTUD cascade mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1572864 CTUD cascade verification scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('FIRST',str(first)).replace('SECOND',str(second)).replace('SELECT_A','a.value<=0' if lower else 'a.value>=1').replace('SELECT_B','b.value>=1' if lower else 'b.value<=0')
                for suffix in ['', '-st', '-import-st']:harnesses[fixture+suffix]=source
                generated=(consumer_dir/(fixture+'.st')).read_text(encoding='utf-8')
                patterns=[]
                for n,cv,et,coil in [(1,'Count','Elapsed','Stage'),(2,'Count2','Elapsed2','Lamp')]:
                    patterns.extend([rf'\bPLCopenLdCounter_{n}\s*\(',rf'{cv}\s*:=\s*PLCopenLdCounter_{n}\.CV\s*;',rf'\bPLCopenLdTimer_{n}\s*\(',rf'{et}\s*:=\s*PLCopenLdTimer_{n}\.ET\s*;',rf'{coil}\s*:=\s*PLCopenLdTimer_{n}\.Q\s*;'])
                    for instance in [f'PLCopenLdCounter_{n}',f'PLCopenLdTimer_{n}']:
                        if len(re.findall(r'\b'+instance+r'\s*\(',generated,re.I))!=1:parser.error('Cascade instance must be called exactly once')
                matches=[re.search(pattern,generated,re.I) for pattern in patterns]
                if not all(matches) or [m.start() for m in matches]!=sorted(m.start() for m in matches):parser.error('Cascade must publish first network before evaluating the second')
    if args.ctud_timers:
        harnesses={}
        for output in ['qu','qd']:
            for kind,name in enumerate(['ton','tof','tp']):
                fixture=f'{output}-{name}'
                source=r'''#include "generated.hpp"
#include <algorithm>
#include <cstdint>
#include <iostream>
TIMER_ORACLE
int main(){
 const int64_t schedules[2][4]={{0,0,1499,1500},{0,1000,1500,3000}};
 for(int64_t base:{int64_t(0),int64_t(86400000)})for(auto &schedule:schedules)for(unsigned seed=0;seed<=2;++seed)for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_UPDOWNTIMER p;TimerOracle timer{TIMER_KIND};int value=0;bool previous_up=false,previous_down=false;
  strucpp::__CURRENT_TIME_NS=base*1000000;p.ENABLE=false;p.DOWN=false;p.RIGHT=true;p.LOAD=false;p.run();timer.step(OUTPUT,base,1500);p.RIGHT=false;
  for(unsigned pulse=0;pulse<seed;++pulse){
   ++value;p.ENABLE=true;p.run();timer.step(OUTPUT,base,1500);
   p.ENABLE=false;p.run();timer.step(OUTPUT,base,1500);
  }
  if(int(p.COUNT)!=int(seed)||bool(p.LAMP)!=timer.q||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"CTUD/timer seed mismatch";return 2;}
  for(unsigned scan=0;scan<4;++scan){
   unsigned bits=(sequence>>(scan*4))&15;bool up=bits&1,down=bits&2,reset=bits&4,load=bits&8;
   bool rising_up=up&&!previous_up,rising_down=down&&!previous_down;
   if(reset)value=0;else if(load)value=2;else if(!(rising_up&&rising_down)){if(rising_up&&value<2)++value;else if(rising_down&&value>0)--value;}
   previous_up=up;previous_down=down;int64_t now=base+schedule[scan];timer.step(OUTPUT,now,1500);
   strucpp::__CURRENT_TIME_NS=now*1000000;p.ENABLE=up;p.DOWN=down;p.RIGHT=reset;p.LOAD=load;p.run();
   if(int(p.COUNT)!=value||bool(p.LAMP)!=timer.q||int64_t(p.ELAPSED)!=timer.et*1000000){std::cerr<<"CTUD/timer mismatch seed="<<seed<<" sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"3145728 CTUD/timer verification scans passed\n";
}
'''.replace('TIMER_ORACLE',TIMER_ORACLE).replace('TIMER_KIND',str(kind)).replace('OUTPUT','value>=2' if output=='qu' else 'value<=0')
                for suffix in ['', '-st', '-import-st']:harnesses[fixture+suffix]=source
                generated=(consumer_dir/(fixture+'.st')).read_text(encoding='utf-8')
                patterns=[r'\bPLCopenLdCounter_1\s*\(',r'Count\s*:=\s*PLCopenLdCounter_1\.CV\s*;',r'\bPLCopenLdTimer_1\s*\(',r'Elapsed\s*:=\s*PLCopenLdTimer_1\.ET\s*;',r'Lamp\s*:=\s*PLCopenLdTimer_1\.Q\s*;']
                matches=[re.search(p,generated,re.I) for p in patterns]
                if not all(matches) or [m.start() for m in matches]!=sorted(m.start() for m in matches):parser.error('CTUD, CV, timer, ET and coil must follow source order')
                for pattern in [patterns[0],patterns[2]]:
                    if len(re.findall(pattern,generated,re.I))!=1:parser.error('Stateful instance must be called once')
                if not re.search(r'IN\s*:=\s*PLCopenLdCounter_1\.'+output+r'\b',generated,re.I):parser.error('Timer must use selected CTUD output')
    if args.time_comparisons:
        harnesses={}
        for kind,op in [('eq','=='),('ne','!='),('lt','<'),('le','<='),('gt','>'),('ge','>=')]:
            harnesses[kind]=r'''#include "generated.hpp"
#include <iostream>
#include <cstdint>
#include <limits>
int main(){
 const int64_t values[]={std::numeric_limits<int64_t>::min(),-86400000000000LL,-1500000000LL,-1000000LL,-1,0,1,999999,1000000,1500000000LL,86400000000000LL,std::numeric_limits<int64_t>::max()};
 strucpp::Program_TIMECOMPARE p;
 unsigned checks=0;
 for(int64_t left:values)for(int64_t right:values){
  p.LEFT=left;p.RIGHT=right;p.run();
  if(bool(p.LAMP)!=(left OP right)){std::cerr<<"TIME comparison mismatch "<<left<<" / "<<right;return 1;}
  ++checks;
 }
 std::cout<<checks<<" exact TIME comparisons passed\n";
}
'''.replace('OP',op)
            harnesses['et-'+kind]=r'''#include "generated.hpp"
#include <iostream>
#include <cstdint>
int main(){
 const int64_t times[]={0,1,999999,1000000,1499999999,1500000000,1500000001,3000000000LL};
 const int64_t limits[]={-1,0,1,999999,1000000,1499999999,1500000000,1500000001};
 unsigned checks=0;
 for(int64_t base:{int64_t(0),int64_t(86400000000000LL)})for(int64_t limit:limits){
  strucpp::Program_TIMECOMPARE p;
  p.RIGHT=limit;p.ENABLE=false;strucpp::__CURRENT_TIME_NS=base;p.run();
  if(bool(p.LAMP)!=(int64_t(0) OP limit))return 2;
  ++checks;
  for(int64_t t:times){
   p.ENABLE=true;strucpp::__CURRENT_TIME_NS=base+t;p.run();
   int64_t et=t<1500000000?t:1500000000;
   if(bool(p.LAMP)!=(et OP limit)){std::cerr<<"ET comparison mismatch at "<<t<<" limit "<<limit;return 1;}
   ++checks;
  }
  p.ENABLE=false;strucpp::__CURRENT_TIME_NS=base+4000000000LL;p.run();
  if(bool(p.LAMP)!=(int64_t(0) OP limit))return 3;
  ++checks;
  p.ENABLE=true;strucpp::__CURRENT_TIME_NS=base+5000000000LL;p.run();
  if(bool(p.LAMP)!=(int64_t(0) OP limit))return 4;
  ++checks;
 }
 std::cout<<checks<<" timer ET comparison scans passed\n";
}
'''.replace('OP',op)
        for kind,op in [('min','<'),('max','>')]:
            for count in [2,16]:
                assignments='\n'.join(f'  p.V{i}=(pin=={i}?left:right);' for i in range(count))
                harnesses[f'{kind}-{count}']=r'''#include "generated.hpp"
#include <iostream>
#include <cstdint>
#include <limits>
int main(){
 const int64_t values[]={std::numeric_limits<int64_t>::min(),-86400000000000LL,-1500000000LL,-1000000LL,-1,0,1,999999,1000000,1500000000LL,86400000000000LL,std::numeric_limits<int64_t>::max()};
 strucpp::Program_TIMEEXTREMA p;
 unsigned checks=0;
 for(int64_t left:values)for(int64_t right:values)for(unsigned pin=0;pin<COUNT;++pin){
 ASSIGNMENTS
  p.run();
  int64_t expected=(left OP right)?left:right;
  if(int64_t(p.LAMP)!=expected){std::cerr<<"TIME extrema mismatch pin="<<pin<<" expected="<<expected<<" actual="<<int64_t(p.LAMP);return 1;}
  ++checks;
 }
 std::cout<<checks<<" exact TIME extrema checks passed\n";
}
'''.replace('COUNT',str(count)).replace('ASSIGNMENTS',assignments).replace('OP',op)
        for fixture in ['limit','limit-st']:
            harnesses[fixture]=r'''#include "generated.hpp"
#include <iostream>
#include <cstdint>
#include <limits>
int main(){
 const int64_t values[]={std::numeric_limits<int64_t>::min(),-86400000000000LL,-1500000000LL,-1000000LL,-1,0,1,999999,1000000,1500000000LL,86400000000000LL,std::numeric_limits<int64_t>::max()};
 strucpp::Program_TIMELIMIT p;unsigned checks=0;
 for(int64_t low:values)for(int64_t value:values)for(int64_t high:values){
  p.LOW=low;p.VALUE=value;p.HIGH=high;p.run();
  int64_t expected=low>high?0:value<low?low:value>high?high:value;
  if(int64_t(p.LAMP)!=expected){std::cerr<<"TIME LIMIT mismatch low="<<low<<" value="<<value<<" high="<<high<<" expected="<<expected<<" actual="<<int64_t(p.LAMP);return 1;}
  ++checks;
 }
 std::cout<<checks<<" TIME LIMIT checks passed\n";
}
'''
    if args.falling_edge:
        harnesses={}
        for inverted_input in [False,True]:
            for inverted_output in [False,True]:
                name=f'falling-{str(inverted_input).lower()}-{str(inverted_output).lower()}'
                harnesses[name]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_FALLINGTEST p;bool previous=false;
  for(unsigned scan=0;scan<16;++scan){
   bool raw=(sequence>>scan)&1,input=raw^INVERT_INPUT;
   bool expected=(previous&&!input)^INVERT_OUTPUT;previous=input;
   p.ENABLE=raw;p.run();
   if(bool(p.LAMP)!=expected){std::cerr<<"falling edge mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1048576 falling-edge scans passed\n";
}
'''.replace('INVERT_INPUT',str(inverted_input).lower()).replace('INVERT_OUTPUT',str(inverted_output).lower())
        for inverted_input in [False,True]:
            original=harnesses[f'falling-{str(inverted_input).lower()}-false']
            for suffix in ['', '-native', '-st']:
                harnesses[f'raw-{str(inverted_input).lower()}{suffix}']=original
        for inverted_input in [False,True]:
            original=harnesses[f'falling-{str(inverted_input).lower()}-false']
            for suffix in ['native','st']:
                harnesses[f'pulse-{str(inverted_input).lower()}-{suffix}']=original.replace('bool previous=false;','bool previous=true;')
        for name,initial in [('ld-raw',False),('ld-wait-st',False),('ld-pulse-st',True)]:
            harnesses[name]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_FALLINGLD p;bool previous=INITIAL;
  for(unsigned scan=0;scan<8;++scan){
   bool input=(sequence>>(2*scan))&1,gate=(sequence>>(2*scan+1))&1;
   bool pulse=previous&&!input;previous=input;
   p.A=input;p.GATE=gate;p.run();
   if(bool(p.LAMP)!=(pulse&&gate)||bool(p.OTHER)!=pulse){std::cerr<<"LD falling mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"524288 gated LD falling scans passed\n";
}
'''.replace('INITIAL',str(initial).lower())
        harnesses['ld-wait-native']=harnesses['ld-wait-st']
        harnesses['ld-pulse-native']=harnesses['ld-pulse-st']
        for name,initial in [('ld-coils-wait-native',False),('ld-coils-pulse-native',True)]:
            harnesses[name]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<262144;++sequence){
  strucpp::Program_FALLINGLD p;bool previous=INITIAL,latched=false;
  for(unsigned scan=0;scan<6;++scan){
   bool input=(sequence>>(3*scan))&1,gate=(sequence>>(3*scan+1))&1,reset=(sequence>>(3*scan+2))&1;
   bool lamp=previous&&!input&&gate;previous=input;latched=(latched||lamp)&&!reset;
   p.A=input;p.GATE=gate;p.RESET=reset;p.run();
   if(bool(p.LAMP)!=lamp||bool(p.LATCHED)!=latched||bool(p.OTHER)!=latched){std::cerr<<"LD coil ordering mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1572864 LD set/reset ordering scans passed\n";
}
'''.replace('INITIAL',str(initial).lower())
        harnesses['ld-rise-native']=harnesses['ld-wait-st'].replace('bool pulse=previous&&!input;','bool pulse=input&&!previous;')
        for name,initial in [('ld-mixed-wait-native',False),('ld-mixed-pulse-native',True)]:
            harnesses[name]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<262144;++sequence){
  strucpp::Program_FALLINGLD p;bool previous_a=false,previous_b=INITIAL;
  for(unsigned scan=0;scan<6;++scan){
   bool a=(sequence>>(3*scan))&1,b=(sequence>>(3*scan+1))&1,gate=(sequence>>(3*scan+2))&1;
   bool pulse=a&&!previous_a&&previous_b&&!b;previous_a=a;previous_b=b;
   p.A=a;p.B=b;p.GATE=gate;p.run();
   if(bool(p.LAMP)!=(pulse&&gate)||bool(p.OTHER)!=pulse){std::cerr<<"mixed LD edge mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1572864 mixed LD edge scans passed\n";
}
'''.replace('INITIAL',str(initial).lower())
        for name,initial in [('ld-write-wait-native',False),('ld-write-pulse-native',True)]:
            harnesses[name]=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<262144;++sequence){
  strucpp::Program_FALLINGLD p;
  bool previous_a0=false,previous_a1=false,previous_b0=INITIAL,previous_b1=INITIAL;
  for(unsigned scan=0;scan<6;++scan){
   bool a=(sequence>>(3*scan))&1,b=(sequence>>(3*scan+1))&1,gate=(sequence>>(3*scan+2))&1;
   bool written=gate&&a&&!previous_a0&&previous_b0&&!b;
   previous_a0=a;previous_b0=b;
   bool other=written&&!previous_a1&&previous_b1&&!b;
   previous_a1=written;previous_b1=b;
   p.A=a;p.B=b;p.GATE=gate;p.run();
   if(bool(p.A)!=written||bool(p.LAMP)!=written||bool(p.OTHER)!=other){std::cerr<<"LD same-scan write mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"1572864 LD same-scan write scans passed\n";
}
'''.replace('INITIAL',str(initial).lower())
        for name,operator in [('eq','=='),('ne','!='),('lt','<'),('le','<='),('gt','>'),('ge','>=')]:
            harnesses[f'ld-compare-{name}']=r'''#include "generated.hpp"
#include <iostream>
int main(){
 const int boundaries[]={-32768,-32767,-1,0,1,32766,32767};
 strucpp::Program_FALLINGLD p;
 for(int left=-32768;left<=32767;++left){
  for(int right:boundaries){
   for(bool gate:{true,false,true}){
    p.LEFT=left;p.RIGHT=right;p.GATE=gate;p.run();
    if(bool(p.LAMP)!=(gate&&(left OP right))){std::cerr<<"LD INT comparison mismatch left="<<left<<" right="<<right<<" gate="<<gate;return 1;}
   }
  }
 }
 std::cout<<"1376256 LD INT comparison scans passed\n";
}
'''.replace('OP',operator)
        for operator in ['eq','ne','lt','le','gt','ge']:
            harnesses[f'ld-compare-{operator}-import-st']=harnesses[f'ld-compare-{operator}']
        for suffix,initial in [('wait',False),('pulse',True)]:
            combined=r'''#include "generated.hpp"
#include <iostream>
int main(){
 const int lefts[]={-32768,32767,-1,0,1,32767};
 const int rights[]={32767,-32768,0,0,0,32767};
 for(unsigned sequence=0;sequence<1048576;++sequence){
  strucpp::Program_FALLINGLD p;
  bool previous_a=false,previous_b=INITIAL,latched=false;
  for(unsigned scan=0;scan<5;++scan){
   bool a=(sequence>>(4*scan))&1,b=(sequence>>(4*scan+1))&1;
   bool gate=(sequence>>(4*scan+2))&1,reset=(sequence>>(4*scan+3))&1;
   unsigned pair=(sequence+scan)%6;int left=lefts[pair],right=rights[pair];
   bool rising=a&&!previous_a,falling=previous_b&&!b;
   previous_a=a;previous_b=b;
   bool set=((gate&&rising)||falling)&&(left>=right);
   latched=(latched||set)&&!reset;
   bool other=!((rising||falling)&&(left<right));
   p.A=a;p.B=b;p.GATE=gate;p.RESET=reset;p.LEFT=left;p.RIGHT=right;p.run();
   if(bool(p.LATCHED)!=latched||bool(p.LAMP)!=latched||bool(p.OTHER)!=other){std::cerr<<"combined LD mismatch sequence="<<sequence<<" scan="<<scan;return 1;}
  }
 }
 std::cout<<"5242880 combined LD scans passed\n";
}
'''.replace('INITIAL',str(initial).lower())
            harnesses[f'ld-combined-{suffix}']=combined
            harnesses[f'ld-combined-{suffix}-import-st']=combined
        for name,operator in [('eq','=='),('ne','!='),('lt','<'),('le','<='),('gt','>'),('ge','>=')]:
            original=f'gate&&(left {operator} right)'
            assert original in harnesses[f'ld-compare-{name}']
            for suffix in ['', '-normalized', '-import-st']:
                harnesses[f'ld-negated-{name}{suffix}']=harnesses[f'ld-compare-{name}'].replace(original,f'gate&&!(left {operator} right)')
        for mode,update in [('negated','expected=!power;'),('set','expected=expected||power;'),('reset','expected=expected&&!power;')]:
            source=harnesses['ld-negated-lt'].replace('strucpp::Program_FALLINGLD p;', 'strucpp::Program_FALLINGLD p;bool expected=false;')
            # Alternate the starting value so reset/set are tested from both states.
            source=source.replace('p.LEFT=left;', 'if(gate){expected=(left&1)!=0;p.LAMP=expected;}bool power=gate&&!(left < right);'+update+'p.LEFT=left;')
            source=source.replace('bool(p.LAMP)!=(gate&&!(left < right))','bool(p.LAMP)!=expected')
            for suffix in ['', '-import-st']:
                harnesses[f'ld-negated-lt-{mode}{suffix}']=source
        harnesses['ld-swapped-and-lt']=harnesses['ld-compare-lt']
        harnesses['ld-swapped-and-lt-import-st']=harnesses['ld-compare-lt']
        direct=harnesses['ld-compare-lt'].replace('gate&&(left < right)','left < right')
        for suffix in ['', '-normalized', '-import-st']:
            harnesses[f'ld-direct-lt{suffix}']=direct
        typed_int=r'''#include "generated.hpp"
#include <iostream>
int main(){
 strucpp::Program_FALLINGLD p;
 for(int left=-32768;left<=32767;++left){
  for(bool gate:{true,false,true}){
   p.LEFT=left;p.GATE=gate;p.run();
   if(bool(p.LAMP)!=(gate&&(-32768<left))||bool(p.OTHER)!=(left<32767)){std::cerr<<"typed INT bound mismatch left="<<left<<" gate="<<gate;return 1;}
  }
 }
 std::cout<<"196608 typed INT boundary scans passed\n";
}
'''
        harnesses['ld-typed-int']=typed_int
        harnesses['ld-typed-int-import-st']=typed_int
        for name,conditions in [('self','bool(p.LAMP)!=gate||bool(p.OTHER)'),('constant','bool(p.LAMP)!=(gate&&(left>0))||bool(p.OTHER)!=(left<0)||!bool(p.EQUAL)')]:
            shared=r'''#include "generated.hpp"
#include <iostream>
int main(){
 strucpp::Program_FALLINGLD p;
 for(int left=-32768;left<=32767;++left){
  for(bool gate:{true,false,true}){
   p.LEFT=left;p.GATE=gate;p.run();
   if(CONDITIONS){std::cerr<<"shared LD operand mismatch left="<<left<<" gate="<<gate;return 1;}
  }
 }
 std::cout<<"196608 shared LD operand scans passed\n";
}
'''.replace('CONDITIONS',conditions)
            harnesses[f'ld-shared-{name}']=shared
            harnesses[f'ld-shared-{name}-import-st']=shared
        harnesses['dual']=r'''#include "generated.hpp"
#include <iostream>
int main(){
 for(unsigned sequence=0;sequence<65536;++sequence){
  strucpp::Program_FALLINGTEST p;bool a=false,b=false;
  for(unsigned scan=0;scan<8;++scan){
   bool x=(sequence>>(2*scan))&1,y=(sequence>>(2*scan+1))&1;
   bool expected_a=a&&!x,expected_b=b&&!y;a=x;b=y;
   p.ENABLE=x;p.RIGHT=y;p.run();
   if(bool(p.LAMP)!=expected_a||bool(p.OTHER)!=expected_b){std::cerr<<"independent falling instances mismatch";return 1;}
  }
 }
 std::cout<<"524288 dual-instance scans passed\n";
}
'''
    selected = []
    for fixture in harnesses:
        name = fixture + '.xml'
        n, = (r for r in native['results'] if r['name'] == name)
        c, = (r for r in compiled['results'] if r['name'] == name)
        b, = (r for r in consumer['files'] if r['name'] == name)
        if (not n['success'] or not c['success'] or c['declaration_diagnostics']
                or n['cpp_files'] != c['cpp_files'] or not n['objects']):
            parser.error('Fixture has no clean native compilation: ' + name)
        for folder, files in ((cpp_dir / fixture, n['cpp_files']), (native_dir / fixture, n['objects'])):
            for filename, expected in files.items():
                if Path(filename).name != filename or sha256(folder / filename) != expected:
                    parser.error('Stale or invalid native input: ' + filename)
        if (sha256(root / f'{prefix}-tests' / name) != b['input_sha256']
                or sha256(consumer_dir / name) != b['output_sha256']
                or sha256(consumer_dir / (fixture + '.st')) != c['st_sha256']
                or c['st_sha256'] != b['st_sha256']):
            parser.error('Stale XML/ST evidence: ' + name)
        selected.append((fixture, n))
    setup = subprocess.run(f'cmd.exe /d /s /c ""{vcvars}" >nul && set"',
                           capture_output=True, text=True, check=True)
    env = dict(os.environ)
    for line in setup.stdout.splitlines():
        if '=' in line and not line.startswith('='):
            key, value = line.split('=', 1)
            env[key] = value
    output = root / f'{prefix}-execute'
    output.mkdir(exist_ok=True)
    results = []
    for fixture, record in selected:
        destination = output / fixture
        destination.mkdir(exist_ok=True)
        main_cpp = destination / 'main.cpp'
        main_cpp.write_text(harnesses[fixture], encoding='utf-8')
        executable = destination / 'fixture.exe'
        objects = [native_dir / fixture / name for name in record['objects']]
        command = [str(cl), '/nologo', '/std:c++17', '/EHsc', '/I' + str(includes),
                   '/I' + str(cpp_dir / fixture), str(main_cpp), *map(str, objects), '/Fe:' + str(executable)]
        linked = subprocess.run(command, cwd=destination, env=env, capture_output=True, text=True)
        result = {'fixture': fixture, 'harness_sha256': sha256(main_cpp),
                  'link_returncode': linked.returncode, 'link_diagnostics': linked.stdout + linked.stderr,
                  'success': False}
        if linked.returncode == 0 and executable.is_file():
            result['executable_sha256'] = sha256(executable)
            try:
                ran = subprocess.run([str(executable)], cwd=destination, capture_output=True,
                                     text=True, timeout=30)
                result.update(returncode=ran.returncode, stdout=ran.stdout, stderr=ran.stderr,
                              success=ran.returncode == 0)
            except subprocess.TimeoutExpired:
                result['error'] = 'Local fixture execution timed out after 30 seconds'
        results.append(result)
        print(f"{fixture}: {'OK' if result['success'] else 'FAILED'}", flush=True)
    (output / 'report.json').write_text(json.dumps({
        'scope': 'Selected host-executed fixture programs; no scheduler, I/O, device or whole-suite equivalence claim',
        'native_report_sha256': sha256(native_dir / 'report.json'), 'results': results,
        **({'scans_per_dynamic_form':497664,'raw_zero_scans_per_form':384,'dynamic_forms':['source-model-st','native-fbd','imported-model-st'],'raw_zero_forms':['native-fbd','profile-imported-model-st'],'selected_source_profile':'Verified STruC++ 0.7.0 timer semantics','runtime_contract':'Installed STruC++ 0.7.0 standard timers; no clamping or fixed-zero substitution','presets_ms':[-1500,-1,0,1,1500,3000],'preset_sequences':1296,'input_sequences':16,'clock_offsets_ms':[0,86400000],'schedules_ms':[[0,0,1000,1500,2500,4000],[0,1000,1500,3000,4000,6000]],'tail':'TRUE with PT=3000ms, then FALSE with PT=1ms','verified_outputs':['Q BOOL','Elapsed exact signed nanoseconds']} if args.dynamic_pt else {'scans_per_form':1572864,'forms':['native-fbd','source-model-st','imported-model-st'],'selected_outputs':['QU','QD'],'timer_kinds':['TON','TOF','TP'],'counter_preset':2,'timer_preset_ms':1500,'clock_offsets_ms':[0,86400000],'schedules_ms':[[0,0,1000,1500,2500,4000],[0,1000,1500,3000,4000,5500]],'verified_outputs':['Upper','Lower','Count','Adjusted=REAL(CV)+1','Lamp','Elapsed exact nanoseconds'],'tail':'Two calls with all external controls false'} if args.fbd_ctud_chain else {'static_scans_per_form':786432,'dynamic_scans_per_form':4718592,'forms':['source-model-st','native-fbd','imported-model-st'],'seed_counts':[0,1,2],'dynamic_presets':[-32768,-1,0,1,2,32767],'verified_outputs':['Upper BOOL','Lower BOOL','Count INT'],'contract':'Installed STruC++ 0.7.0 CTUD; R before LD; edges sampled every call; no universal runtime claim'} if args.fbd_ctud else {'scans_per_form':1572864,'forms':['native','source-model-st','imported-model-st'],'timer_pairs':['TON/TOF','TOF/TP','TP/TON'],'selected_outputs':['QU/QD','QD/QU'],'presets':{'PV':1,'PT_first_ms':1500,'PT_second_ms':500},'clock_offsets_ms':[0,86400000],'schedules_ms':[[0,0,1000,1500,2500,4000],[0,1000,1500,3000,4000,5500]],'verified_outputs':['Count','Count2','Stage','Lamp','Elapsed','Elapsed2'],'tail':'Two calls with all external controls false; second CU uses current Stage'} if args.ctud_cascade else {'scans_per_form':3145728,'seed_counts':[0,1,2],'setup':'Reset followed by real CU pulses; same clock instant; setup scans excluded; timer state preserved','forms':['native','source-model-st','imported-model-st'],'counter_preset':2,'timer_preset_ms':1500,'clock_offsets_ms':[0,86400000],'schedules_ms':[[0,0,1499,1500],[0,1000,1500,3000]],'verified_outputs':['Count','Elapsed exact nanoseconds','Lamp']} if args.ctud_timers else {'single_fixture_scans':1048576,'raw_standard_f_trig_fixtures':6,'explicit_initial_pulse_fixtures':4,'ld_falling_scans_per_fixture':524288,'portable_ld_coil_scans_per_fixture':1572864,'ld_shared_operand_scans_per_fixture':196608,'ld_typed_int_scans_per_fixture':196608,'ld_direct_comparison_scans_per_fixture':1376256,'ld_swapped_and_scans_per_fixture':1376256,'ld_combined_scans_per_fixture':5242880,'ld_combined_inputs':['A','B','Gate','Reset'],'ld_int_comparison_scans_per_operator':1376256,'ld_int_comparison_forms':['native','imported-model-st'],'ld_int_comparison_right_boundaries':[-32768,-32767,-1,0,1,32766,32767],'portable_ld_rising_scans':524288,'portable_ld_write_scans_per_fixture':1572864,'portable_ld_mixed_scans_per_fixture':1572864,'ld_falling_profiles':['installed-library','wait-for-transition','initial-pulse'],'installed_standard_initial_previous':False,'single_fixtures':4,'dual_instance_scans':524288,'contract':'Procerion falling export suppresses initial FALSE; installed STruC++ F_TRIG has no initial FALSE pulse; raw import stays rejected without an explicit verified profile; polarity and independent instances are preserved'} if args.falling_edge else {'time_values_ns':[-9223372036854775808,-86400000000000,-1500000000,-1000000,-1,0,1,999999,1000000,1500000000,86400000000000,9223372036854775807],'checks_per_operator':144,'time_limit_checks_per_fixture':1728,'time_limit_reversed_bounds':'T#0ms','time_extrema_checks':{'min-2':288,'min-16':2304,'max-2':288,'max-16':2304},'timer_et_scans_per_operator':176,'timer_et_presets_ms':[1500],'timer_et_clock_bases_ns':[0,86400000000000],'operators':['EQ','NE','LT','LE','GT','GE'],'scope_detail':'Unmodified consumer-generated TIME comparisons; signed nanoseconds; no device I/O'} if args.time_comparisons else {'dynamic_presets':[-32768,-1,0,1,10,32767],'seed_counts':[0,10],'pv_phase_count':6,'verification_scans_per_kind':6291456,'verified_outputs':['Q','wired INT CV'],'scope_detail':'PV changes on every scan; reset/load and clock edges enumerated; setup scans excluded'} if args.dynamic_counters else {'index_range':[-32768,32767],'input_counts':[2,16],'checks_per_fixture':{'bool':262144,'int':1638400,'dint':1638400,'real':5308416},'real_comparison':'Exact float bits including negative zero, subnormal, infinities and quiet NaN'} if args.scalar_mux else {'time_values_ns':[0,1,999999,1000000,1500000000,86400000000000],'sel_checks':72,'mux_checks':2359296,'mux16_checks':2359296,'mux_index_range':[-32768,32767],'verified_output':'wired TIME Lamp in exact nanoseconds'} if (args.time_selectors or args.time_selector_st) else {'timer_preset_ms':0,'verified_outputs':['Q','wired TIME ET'],'verified_scans':2097152*sum(r['success'] for r in results),'contract':'Explicit ST export: TON/TOF Q=IN, TP Q=false, ET=0'} if (args.timer_zero or args.timer_zero_native) else {'timer_presets_ms':[0,1,1500,86400000],'timer_sequences_per_fixture':131072,'timer_scans_per_fixture':2097152,'verified_scans':2097152*sum(r['success'] for r in results),'clock_offsets_ms':[0,86400000],'verified_outputs':['Q','wired TIME ET'],'zero_preset_expectation':'Immediate timeout: TON/TOF Q=IN, TP Q=false, ET=0; differences remain failures, not a universal runtime contract claim','scope_detail':'Fixed boundary presets; monotonic preset-relative schedule; exact nanoseconds at connected Elapsed output'} if args.timer_et else {'counter_preset':10,'counter_seed_values':list(range(11)),'counter_sequences_per_seed':65536,'counter_scans_per_kind':5767168,'counter_scope':'Single-counter fixtures; mixed networks use the separate parameters below','mixed_counter_preset':2,'mixed_timer_preset_ms':1500,'mixed_clock_offsets_ms':[0,86400000],'mixed_schedule_ms':[0,0,1000,1499,1500,2000,2500,4000],'mixed_scans_per_form':1048576,'mixed_forms':['native','source-model-st','imported-model-st'],'mixed_verified_outputs':['Count INT','Elapsed exact nanoseconds','Lamp BOOL'],'mixed_order':['counter call','CV binding','timer call','ET binding','coil'],'prior_cv_comparison_cases':['ctu','ctd'],'prior_cv_comparison_predicate':'Gate AND Count >= 1','prior_cv_comparison_scans_per_form':3145728,'prior_cv_comparison_schedule_ms':[0,0,1000,1499,1500,3000],'prior_cv_comparison_inputs':['Enable','Right','Gate'],'prior_cv_comparison_outputs':['Count','Stage','Elapsed','Lamp'],'ctud_preset':2,'ctud_seed_values':[0,1,2],'ctud_scans_per_form':786432,'ctud_inputs':['Enable','Down','Right','Load'],'ctud_forms':['native','source-model-st','imported-model-st'],'ctud_selected_outputs':['QU','QD'],'ctud_priority':'Reset before load; simultaneous rising CU/CD leaves count unchanged'} if args.counters else {'timer_preset_ms':1500,'timer_sequences_per_kind':131072,'timer_scans_per_kind':2097152,'clock_offsets_ms':[0,86400000]} if args.timers else {'latch_sequences_per_kind': 65536, 'latch_scans_per_kind': 524288, 'rising_edge_scans': 1048576, 'ld_combined_timer_cases': [{'label': label, 'timer': ['TON', 'TOF', 'TP'][kind], 'coil': ['normal', 'negated', 'set', 'reset'][coil], 'falling_initial_pulse': initial} for label, kind, coil, initial in combined_cases], 'ld_combined_timer_forms': ['native', 'source-model-st', 'imported-model-st'], 'ld_combined_timer_scans_per_form': 3145728, 'ld_combined_timer_schedule_ms': [0, 0, 1000, 1499, 1500, 3000], 'ld_combined_timer_clock_offsets_ms': [0, 86400000], 'ld_combined_timer_comparison': 'GE', 'ld_combined_timer_preset_ms': 1500, 'ld_combined_timer_outputs': ['Lamp', 'Elapsed exact nanoseconds']} if args.stateful else {'real_cases': 5, 'ld_sequences': 65536, 'ld_scans': 262144}),
    }, indent=2) + '\n', encoding='utf-8')
    if not all(r['success'] for r in results):
        raise SystemExit(1)


if __name__ == '__main__':
    main()
