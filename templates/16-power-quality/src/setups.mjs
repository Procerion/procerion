// The HMI, alarms, traces, scope views, black box and tests of the example, in the formats the MCP
// server's describe_format explains. make.mjs writes them into the project.
const CARD='#161f2a',EDGE='#2a3747',DEEP='#0e141b';
const st=(background,border,text)=>({background,border,border_width:border?1:0,radius:6,text});
const w=(kind,panel,[x,y,width,height],preset={},more={})=>({x,y,width,height,panel,...more,preset:{kind,title:'',...preset}});
const text=(p,r,title)=>w('text',p,r,{title});
const label=(p,r,title)=>w('text',p,r,{title,style:st('','','#9fb0c2')});
const card=(p,r)=>w('rectangle',p,r,{style:st(CARD,EDGE,'')});
const num=(p,r,title,binding,unit,decimals,limits)=>w('numeric',p,r,{title,binding,unit,decimals,style:st(CARD,EDGE,''),...(limits?{limits}:{})});
const trend=(p,r,title,binding)=>w('trend',p,r,{title,binding,style:st(CARD,EDGE,'')});
const params=(p,r,title,rows)=>w('parameters',p,r,{title,rows,style:st(CARD,EDGE,'')});
const page=p=>w('panel',p,[180,64,1092,648],{style:st(DEEP,'','')});
const number=(label,binding,unit,min,max)=>({label,binding,unit,kind:'number',input:{min,max,keypad:true}});
const sw=(label,binding,confirm=false)=>({label,binding,kind:'switch',confirm});
const button=(label,binding,unit)=>({label,binding,unit,kind:'button'});
const U={alarm_low:'207',warn_low:'216',warn_high:'244',alarm_high:'253'};
const lamps=(p,r,rows,title='')=>w('status_list',p,r,{title,rows:rows.map(([label,binding,severity='info'])=>({label,binding,severity})),style:st(CARD,EDGE,'#c9d4df')});
const out=[];
out.push(w('rectangle','',[0,0,1280,56],{style:st('#111821','','')}));
out.push(text('',[12,4,420,48],'Main switchboard · power quality'));
out.push(w('status','',[440,10,500,36],{binding:'BOARD.STATETEXT',style:st('#111821','','#c9d4df')}));
out.push(w('status_list','',[1000,8,130,40],{rows:[{label:'Quality',binding:'LIMIT.QUALITYGOOD',severity:'info'}],style:st('','','#c9d4df')}));
out.push(w('status_list','',[1140,8,130,40],{rows:[{label:'Event',binding:'EVENTACTIVE',severity:'high'}],style:st('','','#c9d4df')}));
out.push(w('button_rail','',[0,56,170,664],{rail_layout:'top',style:{background:'#111821',border_width:0,radius:0,button_background:'#111821'},
 actions:[['Overview','zap','overview'],['Quality','activity','quality'],['Events','list','events'],['Plant','sliders-horizontal','plant'],['Alarms','bell','alarms']].map(([label,icon,target])=>({label,icon,target,height:52,alignment:'top'}))}));
let p='overview';out.push(page(p));
out.push(card(p,[192,80,700,330]));
out.push(w('grid',p,[212,150,130,110],{title:'Network [kW]',binding:'POWER.ACTIVEKW',decimals:0}));
out.push(w('pipe',p,[342,196,130,18],{binding:'POWER.ACTIVEKW',flow_scale:'60'}));
out.push(w('rectangle',p,[470,96,16,298],{style:st('#8796a6','','')}));
out.push(label(p,[420,370,50,24],'400 V'));
out.push(w('pipe',p,[486,116,120,18],{binding:'PLANT.SOLARKW',reverse_flow:true,flow_scale:'60'}));
out.push(w('pv_array',p,[610,92,120,72],{title:'',binding:'PLANT.SOLARKW'}));out.push(num(p,[740,96,140,64],'Solar','PLANT.SOLARKW','kW',1));
out.push(w('pipe',p,[486,196,120,18],{binding:'PLANT.MOTORON'}));
out.push(w('motor',p,[640,176,60,60],{binding:'PLANT.MOTORON'}));out.push(num(p,[740,174,140,64],'Current L1','POWER.I1','A',0,{warn_high:'140',alarm_high:'160'}));
out.push(w('pipe',p,[486,274,120,18],{binding:'PLANT.RECTIFIERA',flow_scale:'60'}));
out.push(w('inverter',p,[610,248,120,72],{title:'',binding:'PLANT.RECTIFIERA'}));out.push(num(p,[740,252,140,64],'Drive','PLANT.RECTIFIERA','A',0));
out.push(w('pipe',p,[486,352,120,18],{binding:'CAPACITORSTEPS'}));
out.push(label(p,[610,340,120,40],'Capacitors'));
out.push(w('status_list',p,[740,322,140,80],{rows:[1,2,3,4].map(n=>({label:'Step '+n,binding:`BOARD.BANK.CONTACTOR[${n}]`,severity:'info'})),style:st('','','#c9d4df')}));
out.push(w('status',p,[192,420,700,44],{binding:'DEMORUN.SCENETEXT',style:st(CARD,EDGE,'#9fb0c2')}));
out.push(num(p,[904,80,170,96],'L1','POWER.U1','V',1,U));out.push(num(p,[1084,80,174,96],'L2','POWER.U2','V',1,U));
out.push(num(p,[904,186,170,96],'L3','POWER.U3','V',1,U));out.push(num(p,[1084,186,174,96],'Frequency','POWER.FREQUENCY','Hz',2,{alarm_low:'49',alarm_high:'51'}));
out.push(num(p,[904,292,170,96],'Power','POWER.ACTIVEKW','kW',1));out.push(num(p,[1084,292,174,96],'Reactive','POWER.REACTIVEKVAR','kvar',1));
out.push(num(p,[904,398,170,66],'Power factor','POWER.POWERFACTOR','',2,{warn_low:'0.9'}));out.push(num(p,[1084,398,174,66],'Distortion','POWER.THDU','%',1,{warn_high:'5',alarm_high:'8'}));
out.push(trend(p,[192,476,524,224],'Power [kW]','POWER.ACTIVEKW'));out.push(trend(p,[730,476,528,224],'Lowest voltage [%]','MEASURE.LOWEST'));
p='quality';out.push(page(p));
out.push(w('gauge',p,[192,80,256,200],{title:'Voltage distortion [%]',binding:'POWER.THDU',limits:{warn_high:'5',alarm_high:'8'},style:st(CARD,EDGE,'')}));
out.push(w('gauge',p,[460,80,256,200],{title:'Unbalance [%]',binding:'POWER.UNBALANCE',limits:{warn_high:'1.5',alarm_high:'2'},style:st(CARD,EDGE,'')}));
out.push(w('table',p,[728,80,530,320],{title:'Ten periods',rows:[['Voltage L1','POWER.U1','V',1],['Voltage L2','POWER.U2','V',1],['Voltage L3','POWER.U3','V',1],['5th harmonic, voltage','POWER.FIFTHU','%',2],['7th harmonic, voltage','POWER.SEVENTHU','%',2],['Distortion, current','POWER.THDI','%',1],['cos φ','POWER.COSPHI','',3],['Frequency','POWER.FREQUENCY','Hz',2]].map(([label,binding,unit,decimals])=>({label,binding,unit,decimals})),style:st(CARD,EDGE,'')}));
out.push(lamps(p,[192,292,524,108],[['Distortion above its limit','LIMIT.THDHIGH','high'],['Unbalance above its limit','LIMIT.UNBALANCEHIGH','medium'],['Low power factor','LIMIT.FACTORLOW','medium'],['Overload','LIMIT.OVERLOAD','high']],'EN 50160 and the board'));
out.push(trend(p,[192,412,524,288],'Voltage distortion [%]','POWER.THDU'));out.push(trend(p,[728,412,530,288],'Reactive power [kvar]','POWER.REACTIVEKVAR'));
p='events';out.push(page(p));
out.push(num(p,[192,80,256,96],'Voltage dips','BOARD.DIPS','',0));out.push(num(p,[460,80,256,96],'Swells','BOARD.SWELLS','',0));
out.push(num(p,[728,80,256,96],'Interruptions','BOARD.INTERRUPTIONS','',0));out.push(num(p,[996,80,262,96],'Worst voltage now','EVENTLEVEL','%',0,{alarm_low:'90',alarm_high:'110'}));
out.push(w('table',p,[192,188,792,280],{title:'The latest events',rows:[1,2,3,4,5,6].map(n=>({label:String(n),binding:`BOARD.LOG[${n}]`,unit:''})),style:st(CARD,EDGE,'')}));
out.push(params(p,[996,188,262,280],'List',[button('Clear the list','BOARD.CLEARLOG','Clear')]));
out.push(trend(p,[192,480,1066,220],'Lowest voltage of the last period [%]','MEASURE.LOWEST'));
p='plant';out.push(page(p));
out.push(params(p,[192,80,524,300],'Demonstration',[sw('Go through the events','DEMORUN.RUN'),{label:'Rounds',binding:'DEMORUN.ROUNDS',kind:'value'},{label:'Capacitor bank',kind:'heading'},sw('Automatic','BOARD.COMPENSATE'),{label:'Steps in',binding:'CAPACITORSTEPS',kind:'value'}]));
out.push(params(p,[728,80,530,420],'Plant, when the demonstration is off',[number('Load','PLANT.LOADKW','kW','0','80'),number('Reactive load','PLANT.LOADKVAR','kvar','0','60'),sw('Motor 37 kW','PLANT.MOTORON'),number('Drive','PLANT.RECTIFIERA','A','0','120'),number('Heater on L1','PLANT.HEATERKW','kW','0','15'),number('Solar','PLANT.SOLARKW','kW','0','80'),number('Flicker','PLANT.FLICKERPERCENT','%','0','10'),{label:'Network voltage',kind:'heading'},...['L1','L2','L3'].map(l=>({...number(l+', 1 = 230 V','PLANT.FACTOR'+l,'','0','1.3'),decimals:2}))]));
out.push(params(p,[192,392,524,308],'Energy and limits',[{label:'Bought',binding:'BOARD.ENERGY.BOUGHTKWH',unit:'kWh',decimals:2,kind:'value'},{label:'Sold',binding:'BOARD.ENERGY.SOLDKWH',unit:'kWh',decimals:2,kind:'value'},{label:'Highest hour',binding:'BOARD.ENERGY.HIGHESTKW',unit:'kW',decimals:1,kind:'value'},button('Start the highest hour again','BOARD.RESETHIGHEST','Reset'),number('Main fuse','LIMIT.CURRENTLIMIT','A','16','630'),number('Distortion limit','LIMIT.THDLIMIT','%','1','20')]));
out.push(trend(p,[728,512,530,188],'Current L1 [A]','POWER.I1'));
p='alarms';out.push(page(p));
out.push(w('alarm_list',p,[192,80,1066,620],{title:'Alarms',plc_alarms:true,style:st(CARD,EDGE,'')}));
export const hmi=[{name:'Switchboard',design:{canvas:'wide',start_panel:'overview',widgets:out}}];
const A=(name,message,nb,severity,condition,variable,more={})=>({name,message,messages:{nb},severity,condition,variable,...more});
export const alarms={program:'Limits',languages:['nb'],alarms:[
 A('VoltageDip','Voltage below 90 % in at least one phase','Spenning under 90 % i minst én fase','high','expression','EventKind = 1'),
 A('VoltageSwell','Voltage above 110 % in at least one phase','Spenning over 110 % i minst én fase','high','expression','EventKind = 2'),
 A('Interruption','The network is gone','Nettet er borte','high','expression','EventKind = 3'),
 A('ShortCircuit','Short circuit current','Kortslutningsstrøm','high','on','ShortCircuit'),
 A('Overload','Current above the main fuse','Strøm over hovedsikringen','high','on','Overload'),
 A('Distortion','Voltage distortion above its limit','Forvrengning i spenningen over grensen','medium','on','ThdHigh'),
 A('Unbalance','Voltage unbalance above its limit','Spenningsubalanse over grensen','medium','on','UnbalanceHigh'),
 A('PowerFactor','Low power factor','Lav effektfaktor','low','on','FactorLow'),
]};
const c=(path,type='REAL',more={})=>({path,type,...more});
const waves=['UL1','UL2','UL3','IL1','IL2','IL3'].map(n=>c('MEASURE.'+n,'REAL',{unit:n[0]==='U'?'V':'A'}));
export const traces=[
 {name:'Waves',task:'Fast',every:1,buffer:60000,mode:'time',channels:[...waves,c('EVENTACTIVE','BOOL'),c('CAPACITORSTEPS','INT')],view:{board:'Power quality'}},
 {name:'Voltage event',task:'Fast',every:1,buffer:60000,mode:'time',channels:[...waves,c('MEASURE.LOWEST','REAL',{unit:'%',limits:{low:90,high:110}}),c('EVENTACTIVE','BOOL')],trigger:{channel:'EVENTACTIVE',edge:'rising',level:0.5,pre:30,window:1500},view:{board:'Voltage event'}},
 {name:'Motor start',task:'Fast',every:1,buffer:60000,mode:'time',channels:[...waves,c('PLANT.MOTORON','BOOL'),c('MEASURE.LOWEST','REAL',{unit:'%'})],trigger:{channel:'PLANT.MOTORON',edge:'rising',level:0.5,pre:10,window:3000},view:{board:'Power and energy'}},
 {name:'Day log',task:'Slow',every:10,buffer:100000,mode:'time',channels:[c('POWER.ACTIVEKW','REAL',{unit:'kW'}),c('POWER.REACTIVEKVAR','REAL',{unit:'kvar'}),c('POWER.U1','REAL',{unit:'V'}),c('POWER.U2','REAL',{unit:'V'}),c('POWER.U3','REAL',{unit:'V'}),c('POWER.THDU','REAL',{unit:'%',limits:{high:8}}),c('POWER.UNBALANCE','REAL',{unit:'%',limits:{high:2}}),c('CAPACITORSTEPS','INT')],view:{board:'Slow values'}},
];
const T='org.procerion.power/power',P=n=>T+':'+n;
const inputs={u1:'MEASURE.UL1',u2:'MEASURE.UL2',u3:'MEASURE.UL3',i1:'MEASURE.IL1',i2:'MEASURE.IL2',i3:'MEASURE.IL3'};
const power=(settings={})=>[{tool:T,inputs,settings:{nominal:'230',...settings}}];
const v=(stacked,share,...parts)=>({stacked,share,parts}),t=(...panels)=>({panels});
export const views=[
 {name:'Waves',seconds:0.1,layout:v(false,0.76,t('scope.time'),t('scope.channels','scope.events'))},
 {name:'Power quality',seconds:0.2,analyses:power(),layout:v(true,0.52,v(false,0.5,t(P('waves_u')),t(P('waves_i'))),v(false,0.34,t(P('harmonics_u'),P('harmonics_i')),v(false,0.5,t(P('quality'),P('distortion')),t(P('unbalance')))))},
 {name:'Phasors',seconds:0.2,analyses:power(),layout:v(false,0.45,t(P('phasors')),v(true,0.5,v(false,0.34,t(P('positive')),v(false,0.5,t(P('negative')),t(P('zero')))),t(P('phases'),P('sequences'))))},
 {name:'Power and energy',seconds:4,analyses:power(),layout:v(true,0.55,t(P('power_trend'),P('energy')),v(false,0.55,t(P('voltage_trend')),v(false,0.5,t(P('triangle')),t(P('energy_total'),P('power_phases')))))},
 {name:'Impedance',seconds:1.5,analyses:power({zones:'show',reach1:'0.3',reach2:'0.6',resistance:'0.3',line_angle:'67'}),layout:v(false,0.5,t(P('impedance_plane')),v(true,0.5,t(P('z_size'),P('z_angle')),t(P('impedance'))))},
 {name:'Voltage event',seconds:1.5,analyses:power(),layout:v(true,0.6,t('scope.time'),v(false,0.6,t(P('voltage_trend')),t('scope.events','scope.channels')))},
 {name:'Frequencies',seconds:2,layout:v(true,0.5,t('scope.time'),v(false,0.5,t('scope.fft'),t('scope.spectrogram')))},
 {name:'Voltage against current',seconds:0.1,layout:v(false,0.5,t('scope.xy'),v(true,0.5,t('scope.time'),t('scope.channels')))},
 {name:'Compare events',seconds:1.5,layout:v(true,0.62,t('scope.compare'),v(false,0.5,t('scope.records'),t('scope.sequence')))},
 {name:'Slow values',seconds:140,layout:v(false,0.76,t('scope.time'),t('scope.channels','scope.events'))},
];
export const blackBox={format:1,channels:[...waves.map(({path,type})=>({path,type})),{path:'EVENTACTIVE',type:'BOOL'}],task:'Fast',window:3000,pre:40,trigger:{channel:6,edge:'rising',level:0.5}};
const R=(at_ms,values)=>({at_ms,values});
export const tests=[
 {name:'A dip is counted with its depth and length',pou:'FB_VoltageEvents',cycle_ms:1,columns:['U1','U2','U3','CycleTime','Active','Kind','Level','Finished','LastKind','LastLevel','LastDuration'],rows:[
  R(0,{U1:'230.0',U2:'230.0',U3:'230.0',CycleTime:'T#1ms',Active:'FALSE',Kind:'0'}),R(10,{U2:'161.0',Active:'TRUE',Kind:'1',Level:'70 ± 0.1'}),R(110,{U2:'208.0',Active:'TRUE'}),R(150,{U2:'228.0',Active:'FALSE',Finished:'1',LastKind:'1',LastLevel:'70 ± 0.1',LastDuration:'T#140ms'})]},
 {name:'An interruption is not a dip',pou:'FB_VoltageEvents',cycle_ms:1,columns:['U1','U2','U3','Kind','Finished','LastKind'],rows:[
  R(0,{U1:'230.0',U2:'230.0',U3:'230.0',Kind:'0'}),R(5,{U1:'60.0',U2:'60.0',U3:'60.0',Kind:'1'}),R(9,{U1:'0.0',U2:'0.0',U3:'0.0',Kind:'3'}),R(50,{U1:'230.0',U2:'230.0',U3:'230.0',Kind:'3',Finished:'1',LastKind:'3'})]},
 {name:'Capacitor steps go in one by one and out at once',pou:'FB_CapacitorBank',cycle_ms:100,columns:['Automatic','ReactiveKvar','StepKvar','VoltageOK','ConnectDelay','ReleaseDelay','Steps','Full'],rows:[
  R(0,{Automatic:'TRUE',ReactiveKvar:'30.0',StepKvar:'12.5',VoltageOK:'TRUE',ConnectDelay:'T#4s',ReleaseDelay:'T#3s',Steps:'0'}),R(3900,{Steps:'0'}),R(4500,{Steps:'1'}),R(9000,{Steps:'2',ReactiveKvar:'5.0'}),R(20000,{Steps:'2'}),R(20100,{ReactiveKvar:'-12.0'}),R(24000,{Steps:'1'}),R(24100,{VoltageOK:'FALSE',Steps:'0'})]},
 {name:'Energy each way and the highest period',pou:'FB_EnergyMeter',cycle_ms:100,columns:['PowerKW','CycleSeconds','PeriodSeconds','BoughtKWh','SoldKWh','HighestKW'],rows:[
  R(0,{PowerKW:'36.0',CycleSeconds:'0.1',PeriodSeconds:'10.0'}),R(9900,{BoughtKWh:'0.1 ± 0.001',HighestKW:'36 ± 0.01'}),R(10000,{PowerKW:'-18.0'}),R(19900,{BoughtKWh:'0.1 ± 0.001',SoldKWh:'0.05 ± 0.001',HighestKW:'36 ± 0.01'})]},
 {name:'The clock',pou:'FC_ClockText',cycle_ms:10,columns:['Seconds','OUT'],rows:[R(0,{Seconds:'1798552041',OUT:'13:47:21'}),R(10,{Seconds:'0',OUT:'00:00:00'})]},
];
