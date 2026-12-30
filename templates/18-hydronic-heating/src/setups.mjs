// The HMI, alarms, traces, scope views, black box, tests and recordings of the example, in the
// formats the MCP server's describe_format explains. make.mjs writes them into the project.
const CARD = '#161f2a', EDGE = '#2a3747', DEEP = '#0e141b', SOFT = '#9fb0c2', TEXT = '#c9d4df';
const style = (background, border, text) => ({background, border, border_width: border ? 1 : 0, radius: 6, text});
const w = (kind, panel, [x, y, width, height], preset = {}) => ({x, y, width, height, panel, preset: {kind, title: '', ...preset}});
const text = (p, r, title) => w('text', p, r, {title});
const label = (p, r, title) => w('text', p, r, {title, style: style('', '', SOFT)});
const card = (p, r) => w('rectangle', p, r, {style: style(CARD, EDGE, '')});
const num = (p, r, title, binding, unit, decimals, limits) =>
  w('numeric', p, r, {title, binding, unit, decimals, style: style(CARD, EDGE, ''), ...(limits ? {limits} : {})});
const trend = (p, r, title, binding) => w('trend', p, r, {title, binding, style: style(CARD, EDGE, '')});
const params = (p, r, title, rows) => w('parameters', p, r, {title, rows, style: style(CARD, EDGE, '')});
const table = (p, r, title, rows) => w('table', p, r, {title, style: style(CARD, EDGE, ''),
  rows: rows.map(([name, binding, unit, decimals]) => ({label: name, binding, unit, decimals}))});
const lamps = (p, r, title, rows) => w('status_list', p, r, {title, style: style(CARD, EDGE, TEXT),
  rows: rows.map(([name, binding, severity = 'info']) => ({label: name, binding, severity}))});
const pipe = (p, r, binding, scale, reverse_flow = false) => w('pipe', p, r, {binding, flow_scale: scale, ...(reverse_flow ? {reverse_flow} : {})});
const page = p => w('panel', p, [180, 64, 1092, 648], {style: style(DEEP, '', '')});
const heading = name => ({label: name, kind: 'heading'});
const value = (name, binding, unit, decimals) => ({label: name, binding, unit, decimals, kind: 'value'});
const number = (name, binding, unit, min, max, decimals = 0) => ({label: name, binding, unit, decimals, kind: 'number', input: {min, max, keypad: true}});
const sw = (name, binding, confirm = false) => ({label: name, binding, kind: 'switch', confirm});
const button = (name, binding, unit) => ({label: name, binding, unit, kind: 'button'});
const ROOM = {alarm_low: '17', warn_low: '19', warn_high: '24', alarm_high: '27'}, BAR = {alarm_low: '0.6', warn_low: '1', warn_high: '2.5', alarm_high: '3'};
const time = (name, binding, min, max) => ({label: name, binding, kind: 'time', input: {time: true, min, max}});

const out = [];
out.push(w('rectangle', '', [0, 0, 1280, 56], {style: style('#111821', '', '')}));
out.push(text('', [12, 4, 360, 48], '16 flats · heating'));
out.push(w('status', '', [380, 10, 90, 36], {binding: 'BOARD.CLOCKTEXT', style: style('#111821', '', TEXT)}));
out.push(w('status', '', [480, 10, 400, 36], {binding: 'STATETEXT', style: style('#111821', '', TEXT)}));
out.push(w('status_list', '', [1000, 8, 130, 40], {rows: [{label: 'Heating', binding: 'ORDER.HEATING', severity: 'info'}], style: style('', '', TEXT)}));
out.push(w('status_list', '', [1140, 8, 130, 40], {rows: [{label: 'All good', binding: 'LIMIT.ALLGOOD', severity: 'info'}], style: style('', '', TEXT)}));
out.push(w('button_rail', '', [0, 56, 170, 664], {rail_layout: 'top',
  style: {background: '#111821', border_width: 0, radius: 0, button_background: '#111821'},
  actions: [['Overview', 'house', 'overview'], ['Circuits', 'thermometer', 'circuits'], ['Hot water', 'droplets', 'hotwater'], ['Energy', 'zap', 'energy'], ['Settings', 'settings', 'settings'], ['Plant', 'sliders-horizontal', 'plant'], ['Alarms', 'bell', 'alarms']]
    .map(([name, icon, target]) => ({label: name, icon, target, height: 52, alignment: 'top'}))}));

let p = 'overview';
out.push(page(p));
out.push(card(p, [192, 80, 1068, 372]));
// From the left: the heat pump, the buffer tank with the boiler, and the two circuits.
out.push(pipe(p, [340, 196, 134, 18], 'WATER.HPHEATKW', '30'));
out.push(pipe(p, [340, 312, 134, 18], 'WATER.HPHEATKW', '30', true));
out.push(pipe(p, [606, 176, 640, 18], 'RADIATORS.FLOW', '3'));
out.push(pipe(p, [606, 336, 640, 18], 'FLOORHEAT.FLOW', '4'));
const box = r => w('rectangle', p, r, {style: style('#223145', '#4a6078', '')});
out.push(box([204, 166, 136, 194]));
out.push(label(p, [208, 170, 128, 30], 'Heat pump'));
out.push(w('motor', p, [237, 224, 70, 70], {binding: 'CMD.COMPRESSOR'}));
out.push(num(p, [204, 88, 136, 72], 'Heat', 'WATER.HPHEATKW', 'kW', 1));
out.push(num(p, [204, 366, 136, 76], 'COP', 'FIGURES.COP', '', 1));
out.push(label(p, [346, 164, 122, 28], 'To the tank'));
out.push(label(p, [346, 334, 122, 28], 'Return'));
out.push(box([474, 166, 132, 194]));
out.push(num(p, [480, 172, 120, 76], 'Top', 'WATER.T_TOP', '°C', 1));
out.push(num(p, [480, 278, 120, 76], 'Bottom', 'WATER.T_BOTTOM', '°C', 1));
out.push(num(p, [474, 88, 132, 72], 'Boiler', 'WATER.BOILERKW', 'kW', 0));
out.push(num(p, [474, 366, 132, 76], 'Tank wanted', 'ORDER.TANKSETPOINT', '°C', 1));
for (const [name, y, line, c, pump] of [['Radiators', 88, 185, 'RADIATORS', 'LOOPS.RADIATORON'], ['Floor heating', 248, 345, 'FLOORHEAT', 'CMD.FLOORPUMP']]) {
  out.push(w('valve', p, [650, line - 28, 56, 56], {binding: c + '.VALVE'}));
  out.push(w('pump', p, [780, line - 28, 56, 56], {binding: pump}));
  out.push(num(p, [622, y, 112, 66], 'Valve', c + '.VALVE', '%', 0));
  out.push(num(p, [744, y, 128, 66], 'Pump', c + '.SPEED', '%', 0));
  out.push(num(p, [882, y, 118, 66], 'Flow', c + '.T_FLOW', '°C', 1));
  out.push(num(p, [1010, y, 118, 66], 'Return', c + '.T_RETURN', '°C', 1));
  out.push(num(p, [1138, y, 110, 66], 'Room', c + '.T_ROOM', '°C', 1, ROOM));
  out.push(label(p, [900, line + 12, 344, 34], name));
}
out.push(w('status', p, [192, 462, 1068, 40], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
[['Outdoor', 'WATER.T_OUT', '°C', 1], ['Hot water', 'WATER.T_HOTTOP', '°C', 1, {alarm_low: '35', warn_low: '40'}], ['Water pressure', 'WATER.PRESSURE', 'bar', 2, BAR], ['Main meter', 'WATER.GRIDKW', 'kW', 1]]
  .forEach(([name, path, unit, decimals, limits], i) => out.push(num(p, [192 + (i % 2) * 176, 512 + (i / 2 | 0) * 98, 166, 90], name, path, unit, decimals, limits)));
out.push(trend(p, [552, 512, 348, 188], 'Heat to the rooms [kW]', 'FIGURES.LOADKW'));
out.push(trend(p, [912, 512, 348, 188], 'Buffer tank, top [°C]', 'WATER.T_TOP'));

p = 'circuits';
out.push(page(p));
[['Radiators', 'RADIATORS', 'LOOPS.RADIATORCOOLING'], ['Floor heating', 'FLOORHEAT', 'LOOPS.FLOORCOOLING']].forEach(([name, c, cooling], i) => {
  const x = 192 + i * 540;
  out.push(card(p, [x, 80, 528, 410]));
  out.push(text(p, [x + 10, 86, 508, 40], name));
  out.push(w('gauge', p, [x + 10, 130, 250, 170], {title: 'Mixing valve [%]', binding: c + '.VALVE', style: style(CARD, '', '')}));
  out.push(w('gauge', p, [x + 268, 130, 250, 170], {title: 'Pump [%]', binding: c + '.SPEED', style: style(CARD, '', '')}));
  [['Wanted', c + '.SETPOINT', '°C', 1], ['Flow', c + '.T_FLOW', '°C', 1], ['Return', c + '.T_RETURN', '°C', 1], ['Cooled', cooling, 'K', 1], ['Water', c + '.FLOW', 'm³/h', 2], ['Heat', c + '.HEATKW', 'kW', 1]]
    .forEach(([title, path, unit, decimals], n) => out.push(num(p, [x + 10 + (n % 3) * 171, 308 + (n / 3 | 0) * 90, 164, 82], title, path, unit, decimals)));
  out.push(trend(p, [x, 502, 528, 198], name + ', flow [°C]', c + '.T_FLOW'));
});

p = 'hotwater';
out.push(page(p));
out.push(num(p, [192, 80, 256, 94], 'Top of the tank', 'WATER.T_HOTTOP', '°C', 1, {alarm_low: '35', warn_low: '40'}));
out.push(num(p, [460, 80, 256, 94], 'Bottom of the tank', 'WATER.T_HOTBOTTOM', '°C', 1));
out.push(num(p, [192, 186, 256, 94], 'The taps take', 'WATER.HOTWATERKW', 'kW', 1));
out.push(num(p, [460, 186, 256, 94], 'Electric heater', 'WATER.HEATERKW', 'kW', 0));
out.push(params(p, [728, 80, 532, 290], 'Hot water', [number('Start heating at the top', 'NEED.HOTWATERFROM', '°C', '40', '55', 1), number('Stop heating at the bottom', 'NEED.HOTWATERTO', '°C', '45', '58', 1), heading('Against legionella, once a week'), number('The whole tank above', 'NEED.KILLTEMPERATURE', '°C', '60', '75', 1), button('Do it now', 'LEGIONELLANOW', 'Start')]));
out.push(lamps(p, [192, 292, 524, 130], 'Now', [['The heat pump heats the hot water', 'CMD.TOHOTWATER'], ['Legionella programme', 'ORDER.LEGIONELLA']]));
out.push(table(p, [728, 382, 532, 130], 'Legionella', [['Hours since the last time', 'NEED.SINCEKILL', 'h', 0], ['Times done', 'NEED.KILLENDED', '', 0]]));
out.push(trend(p, [192, 524, 524, 176], 'Top of the tank [°C]', 'WATER.T_HOTTOP'));
out.push(trend(p, [728, 524, 532, 176], 'Bottom of the tank [°C]', 'WATER.T_HOTBOTTOM'));

p = 'energy';
out.push(page(p));
out.push(w('gauge', p, [192, 80, 256, 200], {title: 'From the heat pump [%]', binding: 'FIGURES.COVERAGE', style: style(CARD, EDGE, '')}));
out.push(num(p, [460, 80, 256, 94], 'COP since the reset, all heat', 'FIGURES.DAYCOP', '', 2));
out.push(num(p, [460, 186, 256, 94], 'This hour will be', 'FORECAST', 'kW', 1, {warn_high: '50'}));
out.push(table(p, [728, 80, 532, 200], 'Now', [['Heat pump, heat', 'WATER.HPHEATKW', 'kW', 1], ['Heat pump, electricity', 'WATER.HPPOWERKW', 'kW', 1], ['Boiler', 'WATER.BOILERKW', 'kW', 0], ['Main meter', 'WATER.GRIDKW', 'kW', 1], ['Boiler steps allowed', 'NEED.GUARD.STEPS', '', 0]]));
out.push(params(p, [192, 292, 524, 230], 'Energy since the reset', [value('Heat from the heat pump', 'FIGURES.HPKWH', 'kWh', 1), value('Heat from the boiler', 'FIGURES.BOILERKWH', 'kWh', 1), value('Of this to hot water', 'FIGURES.HOTWATERKWH', 'kWh', 1), value('Electricity', 'FIGURES.POWERKWH', 'kWh', 1), button('Start again from zero', 'BOARD.RESETENERGY', 'Reset')]));
out.push(table(p, [728, 292, 532, 230], 'Power and running', [['Mean of the last hour', 'NEED.GUARD.LASTHOUR', 'kW', 1], ['Highest hour', 'NEED.GUARD.HIGHEST', 'kW', 1], ['Starts of the compressor', 'NEED.CARE.STARTS', '', 0], ['Hours of the compressor', 'NEED.CARE.HOURS', 'h', 1], ['Brine from the ground', 'WATER.T_BRINE', '°C', 1]]));
out.push(trend(p, [192, 534, 524, 166], 'Main meter [kW]', 'WATER.GRIDKW'));
out.push(trend(p, [728, 534, 532, 166], 'COP of the heat pump', 'FIGURES.COP'));

p = 'settings';
out.push(page(p));
out.push(params(p, [192, 80, 524, 300], 'Rooms', [number('Room temperature', 'NEED.ROOMSETPOINT', '°C', '15', '25', 1), number('Lower at night, 23 to 05', 'NEED.NIGHTSETBACK', 'K', '0', '4', 1), number('No heating above, mean of the day', 'NEED.HEATINGSTOP', '°C', '8', '20', 1), number('Correction per degree in the room', 'NEED.ROOMSHARE', 'K', '0', '5', 1), button('Start again after a fault', 'RESETTRIPS', 'Reset')]));
out.push(params(p, [728, 80, 532, 300], 'Heating curves and power', [number('Radiators, -20 °C outside', 'NEED.RADIATORFLOW', '°C', '35', '60', 1), number('Floor heating, -20 °C outside', 'NEED.FLOORFLOW', '°C', '28', '40', 1), number('Most power, mean of an hour', 'POWERLIMIT', 'kW', '20', '100'), sw('Radiator pump B runs first', 'PUMP.BFIRST'), button('Fill the heating water', 'REFILL', 'Hold')]));
out.push(params(p, [192, 392, 524, 308], 'Tuning', [heading('Mixing valve, radiators'), number('Gain', 'LOOPS.RADIATORKP', '%/K', '0', '20', 1), time('Integral time', 'LOOPS.RADIATORTI', '1s', '10m'), heading('Mixing valve, floor heating'), number('Gain', 'LOOPS.FLOORKP', '%/K', '0', '20', 1), time('Integral time', 'LOOPS.FLOORTI', '1s', '10m')]));
out.push(trend(p, [728, 392, 532, 148], 'Radiators, flow [°C]', 'RADIATORS.T_FLOW'));
out.push(trend(p, [728, 552, 532, 148], 'Floor heating, flow [°C]', 'FLOORHEAT.T_FLOW'));

p = 'plant';
out.push(page(p));
out.push(params(p, [192, 80, 524, 300], 'Demonstration', [sw('Go through the days', 'DEMORUN.RUN'), value('Rounds', 'DEMORUN.ROUNDS', '', 0), heading('Weather, when it is off'), number('Mean of the day', 'SCENE.OUTDOORMEAN', '°C', '-30', '30', 1), number('Up and down', 'SCENE.OUTDOORSWING', '°C', '0', '20', 1), number('Time, times real time', 'SCENE.TIMEFACTOR', '', '1', '240')]));
out.push(params(p, [728, 80, 532, 300], 'Faults, when it is off', [sw('The heat pump has an alarm', 'SCENE.HEATPUMPFAULT'), sw('Radiator pump A has stopped', 'SCENE.PUMPAFAULT'), sw('The outdoor sensor is broken', 'SCENE.SENSORBROKEN'), sw('The floor heating valve is stuck', 'SCENE.FLOORVALVESTUCK'), number('Leak', 'SCENE.LEAK', 'bar/h', '0', '5', 1), number('Cars that charge, 17 to 23', 'SCENE.CARSKW', 'kW', '0', '60')]));
out.push(w('status', p, [192, 392, 1068, 44], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(trend(p, [192, 448, 524, 252], 'Outdoor sensor [°C]', 'WATER.T_OUT'));
out.push(trend(p, [728, 448, 532, 252], 'Pressure of the heating water [bar]', 'WATER.PRESSURE'));

p = 'alarms';
out.push(page(p));
out.push(w('alarm_list', p, [192, 80, 1068, 620], {title: 'Alarms', plc_alarms: true, style: style(CARD, EDGE, '')}));
export const hmi = [{name: 'Heating', design: {canvas: 'wide', start_panel: 'overview', widgets: out}}];

const alarm = (name, message, nb, severity, variable) => ({name, message, messages: {nb}, severity, condition: 'on', variable});
export const alarms = {program: 'Limits', languages: ['nb'], alarms: [
  alarm('NoWater', 'Stopped: too little heating water', 'Stoppet: for lite vann i varmeanlegget', 'high', 'DryTrip'),
  alarm('HeatPump', 'The heat pump has stopped with an alarm', 'Varmepumpa har stoppet med alarm', 'high', 'HpTrip'),
  alarm('FloorHot', 'The floor heating was too hot, and is stopped', 'Gulvvarmen var for varm, og er stoppet', 'high', 'FloorTrip'),
  alarm('RoomsCold', 'It is cold in the flats', 'Det er kaldt i leilighetene', 'medium', 'RoomsCold'),
  alarm('PressureLow', 'Fill the heating water, and look for a leak', 'Fyll på varmeanlegget, og se etter lekkasje', 'medium', 'PressureLow'),
  alarm('HotWaterCold', 'The hot water is not hot', 'Varmtvannet er ikke varmt', 'medium', 'HotWaterCold'),
  alarm('PumpFault', 'A radiator pump has stopped', 'En radiatorpumpe har stoppet', 'low', 'PumpFault'),
  alarm('Sensor', 'The outdoor sensor is broken', 'Uteføleren er ødelagt', 'low', 'SensorFailed'),
  alarm('PowerHigh', 'This hour uses more power than the limit', 'Denne timen bruker mer effekt enn grensen', 'low', 'PowerHigh'),
]};

const c = (path, unit, more = {}, type = 'REAL') => ({path, type, ...(unit ? {unit} : {}), ...more});
const on = path => c(path, '', {visible: false}, 'BOOL');
// Recorded, but left out of the plot until the eye beside its name is chosen: other units.
const hidden = {visible: false};
const circuit = (name, tuning) => ['SETPOINT', 'T_FLOW', 'T_RETURN'].map(n => c(name + '.' + n, '°C')).concat([c(name + '.VALVE', '%'), c(name + '.SPEED', '%', hidden), c(name + '.FLOW', 'm³/h', hidden), c(name + '.HEATKW', 'kW', hidden),
  c('WATER.T_TOP', '°C'), c('LOOPS.' + tuning + 'KP', '%/K', hidden), c('LOOPS.' + tuning + 'TI', '', hidden, 'TIME')]);
export const traces = [
  {name: 'Heat source', task: 'Control', every: 10, buffer: 100000, mode: 'time', channels: [c('ORDER.TANKSETPOINT', '°C'), c('WATER.T_TOP', '°C'), c('WATER.T_BOTTOM', '°C'), c('WATER.HPHEATKW', 'kW'), c('WATER.BOILERKW', 'kW'),
    c('FIGURES.LOADKW', 'kW'), c('WATER.T_OUT', '°C'), c('FIGURES.COP', '', hidden), c('WATER.HPPOWERKW', 'kW', hidden), c('WATER.T_HPOUT', '°C', hidden), c('WATER.T_BRINE', '°C', hidden), c('NEED.SHORTAGE.DEFICIT', 'K·min', hidden), on('CMD.TOHOTWATER')], view: {board: 'Heat source'}},
  {name: 'Heating curve', task: 'Control', every: 10, buffer: 100000, mode: 'xy', channels: [c('WATER.T_OUT', '°C'), c('RADIATORS.SETPOINT', '°C'), c('RADIATORS.T_FLOW', '°C'), c('FLOORHEAT.SETPOINT', '°C'), c('FLOORHEAT.T_FLOW', '°C'),
    c('RADIATORS.T_ROOM', '°C', hidden), c('FLOORHEAT.T_ROOM', '°C', hidden), c('WATER.T_TOP', '°C', hidden)], view: {board: 'Heating curve'}},
  {name: 'Radiators', task: 'Control', every: 1, buffer: 100000, mode: 'time', channels: circuit('RADIATORS', 'RADIATOR'), view: {board: 'Radiators'}},
  {name: 'Floor heating', task: 'Control', every: 1, buffer: 100000, mode: 'time', channels: circuit('FLOORHEAT', 'FLOOR'), view: {board: 'Floor heating'}},
  {name: 'Hot water', task: 'Control', every: 10, buffer: 100000, mode: 'time', channels: [c('WATER.T_HOTTOP', '°C', {limits: {low: 40}}), c('WATER.T_HOTBOTTOM', '°C'), c('WATER.HOTWATERKW', 'kW'), c('WATER.HEATERKW', 'kW'), c('WATER.HPHEATKW', 'kW'),
    c('WATER.T_TOP', '°C', hidden), on('CMD.TOHOTWATER'), on('ORDER.LEGIONELLA')], view: {board: 'Hot water'}},
  {name: 'Power', task: 'Control', every: 10, buffer: 100000, mode: 'time', channels: [c('WATER.GRIDKW', 'kW'), c('FORECAST', 'kW'), c('POWERLIMIT', 'kW'), c('WATER.BOILERKW', 'kW'), c('WATER.HPPOWERKW', 'kW'),
    c('NEED.GUARD.LASTHOUR', 'kW'), c('RADIATORS.T_ROOM', '°C', hidden), c('WATER.T_OUT', '°C', hidden)], view: {board: 'Power'}},
  {name: 'Day', task: 'Supervision', every: 10, buffer: 100000, mode: 'time', channels: [c('WATER.T_OUT', '°C'), c('RADIATORS.T_ROOM', '°C'), c('FLOORHEAT.T_ROOM', '°C'), c('WATER.T_TOP', '°C'), c('WATER.T_HOTTOP', '°C'),
    c('WATER.HPHEATKW', 'kW'), c('WATER.BOILERKW', 'kW'), c('FIGURES.LOADKW', 'kW'), c('WATER.GRIDKW', 'kW', hidden), c('FIGURES.DAYCOP', '', hidden), c('WATER.PRESSURE', 'bar', hidden), on('ORDER.HEATING')], view: {board: 'Day'}},
];

const LOOP = 'org.procerion.control/loop', L = n => LOOP + ':' + n;
const loop = (name, tuning) => [{tool: LOOP, inputs: {sp: name + '.SETPOINT', pv: name + '.T_FLOW', out: name + '.VALVE', kp: 'LOOPS.' + tuning + 'KP', ti: 'LOOPS.' + tuning + 'TI'}, settings: {unit: '°C', tolerance: '0.5'}}];
const v = (stacked, share, ...parts) => ({stacked, share, parts}), t = (...panels) => ({panels});
const plot = () => v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'));
export const views = [
  {name: 'Heat source', seconds: 14400, layout: plot()},
  {name: 'Heating curve', seconds: 86400, layout: v(false, 0.55, t('scope.xy'), v(true, 0.55, t('scope.time'), t('scope.channels')))},
  {name: 'Radiators', seconds: 900, analyses: loop('RADIATORS', 'RADIATOR'), layout: v(false, 0.68, v(true, 0.46, t(L('response')), v(true, 0.55, t(L('output')), t(L('error'), 'scope.time'))), v(true, 0.3, t(L('figures')), v(true, 0.5, t(L('results'), L('steps')), t(L('compare'), L('overlay')))))},
  {name: 'Floor heating', seconds: 900, analyses: loop('FLOORHEAT', 'FLOOR'), layout: v(false, 0.66, v(true, 0.4, t('scope.time'), v(true, 0.5, t(L('error')), t(L('output')))), v(true, 0.45, t(L('kept')), t(L('valve'))))},
  {name: 'Hot water', seconds: 14400, layout: plot()},
  {name: 'Power', seconds: 14400, layout: plot()},
  {name: 'Sensors', seconds: 600, layout: v(true, 0.45, t('scope.time'), t('scope.sensors'))},
  {name: 'Compare days', seconds: 86400, layout: v(true, 0.62, t('scope.compare'), v(false, 0.5, t('scope.records'), t('scope.sequence')))},
  {name: 'Day', seconds: 86400, layout: plot()},
];
export const blackBox = {format: 1, task: 'Control', every: 2, window: 3000, pre: 70, trigger: {channel: 0, edge: 'rising', level: 0.5},
  channels: [{path: 'HALT', type: 'BOOL'}, ...['WATER.PRESSURE', 'WATER.T_TOP', 'WATER.T_BOTTOM', 'WATER.T_HPIN', 'WATER.T_HPOUT', 'WATER.T_BRINE', 'WATER.HPHEATKW', 'WATER.HPPOWERKW'].map(path => ({path, type: 'REAL'}))]};

const R = (at_ms, values) => ({at_ms, values});
export const tests = [
  {name: 'The heating curve goes through the design point', pou: 'FC_HeatingCurve', cycle_ms: 100, columns: ['T_Out', 'Room', 'DesignOut', 'DesignFlow', 'DesignReturn', 'Exponent', 'OUT'], rows: [
    R(0, {T_Out: '-20.0', Room: '21.0', DesignOut: '-20.0', DesignFlow: '50.0', DesignReturn: '40.0', Exponent: '1.3', OUT: '50 ± 0.01'}), R(100, {T_Out: '0.0', OUT: '37.9 ± 0.1'}), R(200, {T_Out: '25.0', OUT: '21'})]},
  {name: 'A lasting shortage takes in the boiler, step by step', pou: 'FB_DegreeMinutes', cycle_ms: 100, columns: ['Enable', 'Setpoint', 'T', 'Seconds', 'Deficit', 'Steps'], rows: [
    R(0, {Enable: 'TRUE', Setpoint: '45.0', T: '40.0', Seconds: '60.0', Deficit: '-5', Steps: '0'}), R(2200, {Steps: '0'}), R(2300, {Deficit: '-120 ± 0.01', Steps: '1'}), R(4700, {Steps: '2'}), R(4800, {T: '48.0', Deficit: '0', Steps: '1'}), R(4900, {Steps: '0'})]},
  {name: 'The boiler steps fit under the power of the hour', pou: 'FB_PowerGuard', cycle_ms: 100, columns: ['PowerKW', 'HourOfDay', 'Seconds', 'LimitKW', 'Forecast', 'LastHour', 'Steps'], rows: [
    R(0, {PowerKW: '40.0', HourOfDay: '10.5', Seconds: '0.0', LimitKW: '50.0', Forecast: '40 ± 0.01', Steps: '0'}), R(100, {PowerKW: '0.0', Seconds: '300.0', Forecast: '20 ± 0.01', Steps: '1'}),
    R(200, {PowerKW: '70.0', Seconds: '60.0', Forecast: '56.2 ± 0.1', Steps: '0'}), R(300, {PowerKW: '10.0', HourOfDay: '11.01', LastHour: '21.2 ± 0.1', Forecast: '10.1 ± 0.1'})]},
  {name: 'The compressor runs and rests long enough', pou: 'FB_Compressor', cycle_ms: 100, columns: ['On', 'Seconds', 'MayStart', 'MayStop', 'Starts'], rows: [
    R(0, {On: 'TRUE', Seconds: '60.0', MayStart: 'FALSE', MayStop: 'FALSE', Starts: '1'}), R(900, {MayStop: 'TRUE'}), R(1000, {On: 'FALSE', MayStart: 'FALSE', MayStop: 'FALSE'}), R(1900, {MayStart: 'TRUE'}), R(2000, {On: 'TRUE', Starts: '2'})]},
  {name: 'A broken outdoor sensor gives the mean of the day', pou: 'FB_OutdoorSensor', cycle_ms: 100, columns: ['Raw', 'Seconds', 'T', 'Mean', 'Failed'], rows: [
    R(0, {Raw: '-60.0', Seconds: '1.0', T: '-5', Failed: 'TRUE'}), R(100, {Raw: '-10.0', T: '-10', Mean: '-10', Failed: 'FALSE'}), R(200, {Raw: '4.0', T: '4', Mean: '-10 ± 0.01'}), R(300, {Raw: '-60.0', T: '-10 ± 0.01', Failed: 'TRUE'})]},
  {name: 'The controller reaches its limit and comes straight back', pou: 'FB_PI', cycle_ms: 100, columns: ['Enable', 'SP', 'PV', 'Kp', 'Ti', 'StartValue', 'CycleTime', 'Y', 'AtLimit'], rows: [
    R(0, {Enable: 'FALSE', SP: '40.0', PV: '38.0', Kp: '10.0', Ti: 'T#10s', StartValue: '30.0', CycleTime: 'T#100ms', Y: '30'}), R(100, {Enable: 'TRUE', Y: '50.2 ± 0.1'}), R(60000, {Y: '100', AtLimit: 'TRUE'}), R(60100, {PV: '41.0', Y: '< 75'})]},
];

// A real day takes its real time in a recording: the demonstration is off and the clock goes at 1.
const real = (hour, more = {}) => [{at_s: 0, set: {'DemoRun.Run': false}}, {at_s: 3, set: {'Scene.TimeFactor': 1.0, 'Scene.StartHour': hour, 'Scene.NewDay': 5, ...more}}];
export const recordings = {
  'winter-day': {trace: 'Heat source', duration_s: 97200, record_from_s: 10800, sample_ms: 60000, limit_s: 280, steps: real(9.0)},
  'heating-curve': {trace: 'Heating curve', duration_s: 97200, record_from_s: 10800, sample_ms: 60000, limit_s: 280, steps: real(9.0, {'Scene.OutdoorMean': -1.0, 'Scene.OutdoorSwing': 16.0})},
  'hot-water': {trace: 'Hot water', duration_s: 90000, record_from_s: 3600, sample_ms: 60000, limit_s: 280, steps: [...real(16.0), {at_s: 32400, set: {LegionellaNow: true}}, {at_s: 32410, set: {LegionellaNow: false}}]},
  'cars-and-cold': {trace: 'Power', duration_s: 36000, record_from_s: 1800, sample_ms: 20000, limit_s: 280, steps: real(14.0, {'Scene.OutdoorMean': -14.0, 'Scene.CarsKW': 22.0})},
  'heat-pump-fault': {trace: 'Heat source', duration_s: 21600, record_from_s: 3600, sample_ms: 10000, limit_s: 280, steps: [...real(9.0, {'Scene.OutdoorMean': -10.0}), {at_s: 7200, set: {'Scene.HeatPumpFault': true}}, {at_s: 14400, set: {'Scene.HeatPumpFault': false}}, {at_s: 14410, set: {ResetTrips: true}}, {at_s: 14420, set: {ResetTrips: false}}]},
  'valve-steps': {trace: 'Radiators', duration_s: 5400, record_from_s: 3300, sample_ms: 1000, limit_s: 280, steps: [...real(9.0),
    ...[3400, 4200].flatMap((s, i) => [...(i ? [{at_s: s - 60, set: {'Loops.RadiatorKp': 5.0, 'Loops.RadiatorTi': 'T#12s'}}] : []), {at_s: s, set: {'Need.RadiatorFlow': 42.0}}, {at_s: s + 360, set: {'Need.RadiatorFlow': 50.0}}])]},
  'demonstration': {trace: 'Day', duration_s: 1430, sample_ms: 1000},
};
