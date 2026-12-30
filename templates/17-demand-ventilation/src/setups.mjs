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
const duct = (p, r, binding, reverse_flow = false) => w('pipe', p, r, {binding, duct: true, flow_scale: '9000', ...(reverse_flow ? {reverse_flow} : {})});
const page = p => w('panel', p, [180, 64, 1092, 648], {style: style(DEEP, '', '')});
const heading = name => ({label: name, kind: 'heading'});
const value = (name, binding, unit, decimals) => ({label: name, binding, unit, decimals, kind: 'value'});
const number = (name, binding, unit, min, max, decimals = 0) => ({label: name, binding, unit, decimals, kind: 'number', input: {min, max, keypad: true}});
const sw = (name, binding, confirm = false) => ({label: name, binding, kind: 'switch', confirm});
const button = (name, binding, unit) => ({label: name, binding, unit, kind: 'button'});
const CO2 = {warn_high: '1000', alarm_high: '1200'}, ROOM = {alarm_low: '17', warn_low: '19', warn_high: '25', alarm_high: '27'};
const ZONES = ['East wing', 'West wing', 'Canteen', 'Offices'];

const out = [];
out.push(w('rectangle', '', [0, 0, 1280, 56], {style: style('#111821', '', '')}));
out.push(text('', [12, 4, 360, 48], 'School · ventilation'));
out.push(w('status', '', [380, 10, 90, 36], {binding: 'BOARD.CLOCKTEXT', style: style('#111821', '', TEXT)}));
out.push(w('status', '', [480, 10, 400, 36], {binding: 'UNIT.STATETEXT', style: style('#111821', '', TEXT)}));
out.push(w('status_list', '', [1000, 8, 130, 40], {rows: [{label: 'Running', binding: 'UNIT.RUNNING', severity: 'info'}], style: style('', '', TEXT)}));
out.push(w('status_list', '', [1140, 8, 130, 40], {rows: [{label: 'All good', binding: 'LIMIT.ALLGOOD', severity: 'info'}], style: style('', '', TEXT)}));
out.push(w('button_rail', '', [0, 56, 170, 664], {rail_layout: 'top',
  style: {background: '#111821', border_width: 0, radius: 0, button_background: '#111821'},
  actions: [['Overview', 'fan', 'overview'], ['Zones', 'users', 'zones'], ['Energy', 'zap', 'energy'], ['Settings', 'settings', 'settings'], ['Plant', 'sliders-horizontal', 'plant'], ['Alarms', 'bell', 'alarms']]
    .map(([name, icon, target]) => ({label: name, icon, target, height: 52, alignment: 'top'}))}));

let p = 'overview';
out.push(page(p));
out.push(card(p, [192, 80, 1068, 352]));
// Extract air above, from the right to the left; supply air below, from the left to the right.
out.push(duct(p, [204, 184, 1044, 22], 'AIR.V_EXT', true));
out.push(duct(p, [204, 312, 1044, 22], 'AIR.V_SUP'));
out.push(label(p, [204, 208, 110, 24], 'Exhaust'));
out.push(label(p, [204, 286, 110, 24], 'Outdoor'));
out.push(label(p, [1130, 208, 120, 24], 'From the zones'));
out.push(label(p, [1130, 286, 120, 24], 'To the zones'));
out.push(w('damper', p, [330, 172, 46, 46], {binding: 'UNIT.DAMPERSOPEN'}));
out.push(w('damper', p, [330, 300, 46, 46], {binding: 'UNIT.DAMPERSOPEN'}));
out.push(w('rectangle', p, [474, 160, 92, 198], {style: style('#223145', '#4a6078', '')}));
out.push(w('fan', p, [484, 219, 72, 72], {binding: 'CMD.WHEEL'}));
out.push(label(p, [474, 164, 92, 24], 'Recovery'));
out.push(w('fan', p, [660, 167, 56, 56], {binding: 'CMD.EXTRACTSPEED'}));
out.push(w('fan', p, [660, 295, 56, 56], {binding: 'CMD.SUPPLYSPEED'}));
out.push(w('valve', p, [830, 297, 52, 52], {binding: 'CMD.HEATINGVALVE'}));
out.push(w('valve', p, [960, 297, 52, 52], {binding: 'CMD.COOLINGVALVE'}));
out.push(label(p, [816, 272, 80, 24], 'Heating'));
out.push(label(p, [946, 272, 80, 24], 'Cooling'));
out.push(num(p, [204, 86, 130, 70], 'Exhaust', 'AIR.T_EXH', '°C', 1));
out.push(num(p, [620, 86, 136, 70], 'Extract fan', 'CMD.EXTRACTSPEED', '%', 0));
out.push(num(p, [872, 86, 150, 70], 'Extract', 'AIR.V_EXT', 'm³/h', 0));
out.push(num(p, [1112, 86, 136, 70], 'Extract', 'AIR.T_EXT', '°C', 1));
out.push(num(p, [204, 357, 130, 70], 'Outdoor', 'AIR.T_OUT', '°C', 1));
out.push(num(p, [456, 361, 128, 66], 'Recovered', 'AIR.T_REC', '°C', 1));
out.push(num(p, [620, 357, 136, 70], 'Supply fan', 'CMD.SUPPLYSPEED', '%', 0));
out.push(num(p, [792, 357, 126, 70], 'Water', 'AIR.T_WATER', '°C', 1, {alarm_low: '7', warn_low: '12'}));
out.push(num(p, [946, 357, 150, 70], 'Supply', 'AIR.V_SUP', 'm³/h', 0));
out.push(num(p, [1112, 357, 136, 70], 'Supply', 'AIR.T_SUP', '°C', 1));
out.push(w('status', p, [192, 442, 1068, 40], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
ZONES.forEach((name, i) => {
  const x = 192 + i * 134.5 | 0;
  out.push(num(p, [x, 492, 126, 100], name, `ZONES[${i + 1}].CO2`, 'ppm', 0, CO2));
  out.push(num(p, [x, 600, 126, 100], 'Room', `ZONES[${i + 1}].T_ROOM`, '°C', 1, ROOM));
});
out.push(trend(p, [736, 492, 524, 208], 'Supply air [m³/h]', 'AIR.V_SUP'));

p = 'zones';
out.push(page(p));
ZONES.forEach((name, i) => {
  const x = 192 + i * 269, z = `ZONES[${i + 1}].`;
  out.push(card(p, [x, 80, 261, 432]));
  out.push(text(p, [x + 10, 84, 241, 40], name));
  out.push(w('gauge', p, [x + 10, 126, 241, 158], {title: 'Demand [%]', binding: z + 'DEMAND', style: style(CARD, '', '')}));
  out.push(num(p, [x + 10, 290, 116, 70], 'Room', z + 'T_ROOM', '°C', 1, ROOM));
  out.push(num(p, [x + 135, 290, 116, 70], 'CO₂', z + 'CO2', 'ppm', 0, CO2));
  out.push(w('damper', p, [x + 18, 448, 44, 44], {binding: z + 'DAMPER'}));
  out.push(num(p, [x + 10, 364, 241, 66], 'Air', z + 'FLOW', 'm³/h', 0));
  out.push(num(p, [x + 70, 436, 181, 66], 'Damper', z + 'DAMPER', '%', 0));
});
out.push(trend(p, [192, 524, 530, 176], 'CO₂, east wing [ppm]', 'ZONES[1].CO2'));
out.push(trend(p, [730, 524, 530, 176], 'CO₂, canteen [ppm]', 'ZONES[3].CO2'));

p = 'energy';
out.push(page(p));
out.push(w('gauge', p, [192, 80, 256, 200], {title: 'Heat recovery [%]', binding: 'FIGURES.EFFICIENCY', limits: {alarm_low: '50', warn_low: '65'}, style: style(CARD, EDGE, '')}));
out.push(num(p, [460, 80, 256, 94], 'Specific fan power', 'FIGURES.SFP', 'kW/(m³/s)', 2, {warn_high: '2', alarm_high: '2.5'}));
out.push(num(p, [460, 186, 256, 94], 'Filter, times a clean one', 'FIGURES.FILTERSHARE', '', 2, {warn_high: '1.8', alarm_high: '2.5'}));
out.push(table(p, [728, 80, 532, 200], 'Now', [['Recovered heat', 'FIGURES.RECOVEREDKW', 'kW', 1], ['Heating coil', 'AIR.HEATKW', 'kW', 1], ['Cooling coil', 'AIR.COOLKW', 'kW', 1], ['Fans', 'FIGURES.FANKW', 'kW', 2], ['Duct pressure', 'AIR.P_DUCT', 'Pa', 0]]));
out.push(params(p, [192, 292, 524, 230], 'Energy since the reset', [value('Recovered', 'FIGURES.RECOVEREDKWH', 'kWh', 1), value('Heating', 'FIGURES.HEATKWH', 'kWh', 1), value('Cooling', 'FIGURES.COOLKWH', 'kWh', 1), value('Fans', 'FIGURES.FANKWH', 'kWh', 1), button('Start again from zero', 'BOARD.RESETENERGY', 'Reset')]));
out.push(lamps(p, [728, 292, 532, 230], 'Supervision', [['Filters clogged', 'LIMIT.FILTERDIRTY', 'medium'], ['Heat recovery gives too little', 'LIMIT.RECOVERYPOOR', 'medium'], ['Supply air too cold', 'LIMIT.SUPPLYCOLD', 'medium'], ['Bad air in a zone', 'LIMIT.AIRPOOR', 'medium'], ['The fans use too much', 'LIMIT.SFPHIGH', 'medium']]));
out.push(trend(p, [192, 534, 524, 166], 'Recovered heat [kW]', 'FIGURES.RECOVEREDKW'));
out.push(trend(p, [728, 534, 532, 166], 'Fan power [kW]', 'FIGURES.FANKW'));

p = 'settings';
out.push(page(p));
out.push(params(p, [192, 80, 524, 300], 'Operation', [sw('Run now, whatever the time', 'BOARD.MANUAL'), number('Start', 'BOARD.STARTAT', 'h', '0', '24', 2), number('Stop', 'BOARD.STOPAT', 'h', '0', '24', 2), sw('Night cooling', 'BOARD.ALLOWNIGHTCOOLING'), button('Start again after fire or frost', 'RESETSTOP', 'Reset')]));
out.push(params(p, [728, 80, 532, 300], 'Temperatures and air', [number('Supply air, -10 °C outside', 'BOARD.WINTERSUPPLY', '°C', '15', '24', 1), number('Supply air, 20 °C outside', 'BOARD.SUMMERSUPPLY', '°C', '14', '22', 1), number('Room, radiators', 'ZONECTL.HEATSETPOINT', '°C', '15', '25', 1), number('CO₂ with most air', 'ZONECTL.CO2LIMIT', 'ppm', '700', '1500')]));
out.push(params(p, [192, 392, 524, 308], 'Tuning', [heading('Duct pressure'), number('Gain', 'LOOPS.PRESSUREKP', '%/Pa', '0', '2', 2), {label: 'Integral time', binding: 'LOOPS.PRESSURETI', kind: 'time', input: {time: true, min: '1s', max: '5m'}}, heading('Supply temperature'), number('Gain', 'LOOPS.TEMPERATUREKP', '%/K', '0', '20', 1), {label: 'Integral time', binding: 'LOOPS.TEMPERATURETI', kind: 'time', input: {time: true, min: '1s', max: '30m'}}]));
out.push(trend(p, [728, 392, 532, 148], 'Supply air [°C]', 'AIR.T_SUP'));
out.push(trend(p, [728, 552, 532, 148], 'Duct pressure [Pa]', 'AIR.P_DUCT'));

p = 'plant';
out.push(page(p));
out.push(params(p, [192, 80, 524, 300], 'Demonstration', [sw('Go through the days', 'DEMORUN.RUN'), value('Rounds', 'DEMORUN.ROUNDS', '', 0), heading('Weather, when it is off'), number('Mean of the day', 'SCENE.OUTDOORMEAN', '°C', '-30', '35', 1), number('Up and down', 'SCENE.OUTDOORSWING', '°C', '0', '10', 1), number('Sun, 0 to 1', 'SCENE.SUN', '', '0', '1', 1)]));
out.push(params(p, [728, 80, 532, 300], 'Faults, when it is off', [sw('The wheel\'s belt is off', 'SCENE.WHEELBROKEN'), sw('No hot water', 'SCENE.NOHOTWATER'), number('Filters, 1 = clean', 'SCENE.FILTERDIRT', '', '1', '5', 1), sw('Fire alarm', 'SCENE.FIRE', true), number('Time, times real time', 'SCENE.TIMEFACTOR', '', '1', '240')]));
out.push(w('status', p, [192, 392, 1068, 44], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(trend(p, [192, 448, 524, 252], 'Outdoor air [°C]', 'AIR.T_OUT'));
out.push(trend(p, [728, 448, 532, 252], 'Water from the heating coil [°C]', 'AIR.T_WATER'));

p = 'alarms';
out.push(page(p));
out.push(w('alarm_list', p, [192, 80, 1068, 620], {title: 'Alarms', plc_alarms: true, style: style(CARD, EDGE, '')}));
export const hmi = [{name: 'Ventilation', design: {canvas: 'wide', start_panel: 'overview', widgets: out}}];

const alarm = (name, message, nb, severity, variable) => ({name, message, messages: {nb}, severity, condition: 'on', variable});
export const alarms = {program: 'Limits', languages: ['nb'], alarms: [
  alarm('Fire', 'Fire alarm: the unit extracts smoke', 'Brannalarm: aggregatet trekker ut røyk', 'high', 'Unit.FireMode'),
  alarm('Frost', 'Stopped: the heating coil is about to freeze', 'Stoppet: varmebatteriet er i ferd med å fryse', 'high', 'Unit.FrostStop'),
  alarm('SupplyCold', 'The supply air is too cold', 'Tilluften er for kald', 'medium', 'SupplyCold'),
  alarm('RecoveryPoor', 'The heat recovery gives too little', 'Varmegjenvinneren gir for lite', 'medium', 'RecoveryPoor'),
  alarm('FilterDirty', 'Change the filters', 'Bytt filtrene', 'low', 'FilterDirty'),
  alarm('AirPoor', 'Bad air in a zone', 'Dårlig luft i en sone', 'low', 'AirPoor'),
  alarm('FanPower', 'The fans use too much power', 'Viftene bruker for mye effekt', 'low', 'SfpHigh'),
]};

const c = (path, unit, more = {}, type = 'REAL') => ({path, type, ...(unit ? {unit} : {}), ...more});
const air = [
  ...['T_OUT', 'T_REC', 'T_SUP', 'T_EXT', 'T_EXH'].map(n => c('AIR.' + n, '°C')),
  ...['RH_OUT', 'RH_REC', 'RH_SUP', 'RH_EXT'].map(n => c('AIR.' + n, '%')),
  c('AIR.V_SUP', 'm³/h'), c('AIR.V_EXT', 'm³/h'), c('AIR.P_SUP', 'kW'), c('AIR.P_EXT', 'kW'), c('AIR.DP_OUT', 'Pa'), c('AIR.DP_EXT', 'Pa')];
const zones = name => [1, 2, 3, 4].map(i => `ZONES[${i}].${name}`);
// Recorded, but left out of the plot until the eye beside its name is chosen: other units.
const hidden = {visible: false};
export const traces = [
  {name: 'Air handling unit', task: 'Control', every: 10, buffer: 100000, mode: 'time', channels: [...air, c('CMD.HEATINGVALVE', '%')], view: {board: 'Air handling unit'}},
  {name: 'Zones', task: 'Control', every: 10, buffer: 100000, mode: 'time', channels: [
    ...zones('CO2').map(n => c(n, 'ppm', {limits: {high: 1200}})), ...zones('T_ROOM').map(n => c(n, '°C', hidden)), ...zones('FLOW').map(n => c(n, 'm³/h', hidden)), ...zones('DAMPER').map(n => c(n, '%', hidden))], view: {board: 'Zones'}},
  {name: 'Supply temperature', task: 'Control', every: 1, buffer: 100000, mode: 'time', channels: [
    c('ORDER.SUPPLYTEMPERATURE', '°C'), c('AIR.T_SUP', '°C'), c('LOOPS.TEMPERATUREOUT', '%'), c('CMD.HEATINGVALVE', '%'), c('CMD.WHEEL', '%'), c('CMD.COOLINGVALVE', '%'),
    c('AIR.T_REC', '°C'), c('AIR.T_WATER', '°C', {limits: {low: 7}}), c('LOOPS.TEMPERATUREKP', '%/K'), c('LOOPS.TEMPERATURETI', '', {}, 'TIME')], view: {board: 'Supply temperature'}},
  {name: 'Duct pressure', task: 'Control', every: 1, buffer: 100000, mode: 'time', channels: [
    c('PRESSURESETPOINT', 'Pa'), c('AIR.P_DUCT', 'Pa'), c('CMD.SUPPLYSPEED', '%'), c('CMD.EXTRACTSPEED', '%'), c('AIR.V_SUP', 'm³/h'), c('AIR.V_EXT', 'm³/h'), ...zones('DAMPER').map(n => c(n, '%'))], view: {board: 'Duct pressure'}},
  {name: 'Day', task: 'Supervision', every: 10, buffer: 100000, mode: 'time', channels: [
    c('AIR.T_OUT', '°C'), c('AIR.T_SUP', '°C'), c('AIR.V_SUP', 'm³/h', hidden), c('FIGURES.HIGHESTCO2', 'ppm', {limits: {high: 1200}, ...hidden}), c('FIGURES.RECOVEREDKW', 'kW'), c('AIR.HEATKW', 'kW'),
    c('AIR.COOLKW', 'kW'), c('FIGURES.FANKW', 'kW'), c('FIGURES.SFP', 'kW/(m³/s)'), c('FIGURES.FILTERSHARE'), c('UNIT.RUNNING', '', {}, 'BOOL')], view: {board: 'Day'}},
];

const HVAC = 'org.procerion.hvac/ventilation', H = n => HVAC + ':' + n, LOOP = 'org.procerion.control/loop', L = n => LOOP + ':' + n;
const signals = Object.fromEntries(['t_out', 't_rec', 't_sup', 't_ext', 't_exh', 'rh_out', 'rh_rec', 'rh_sup', 'rh_ext', 'v_sup', 'v_ext', 'p_sup', 'p_ext', 'dp_out', 'dp_ext'].map(n => [n, 'AIR.' + n.toUpperCase()]));
const unit = (settings = {}) => [{tool: HVAC, inputs: signals, settings}];
const loop = (inputs, settings) => [{tool: LOOP, inputs, settings}];
const temperature = {sp: 'ORDER.SUPPLYTEMPERATURE', pv: 'AIR.T_SUP', out: 'LOOPS.TEMPERATUREOUT', kp: 'LOOPS.TEMPERATUREKP', ti: 'LOOPS.TEMPERATURETI'};
const pressure = {sp: 'PRESSURESETPOINT', pv: 'AIR.P_DUCT', out: 'CMD.SUPPLYSPEED'};
const v = (stacked, share, ...parts) => ({stacked, share, parts}), t = (...panels) => ({panels});
export const views = [
  {name: 'Moist air', seconds: 600, analyses: unit(), layout: v(false, 0.58, v(true, 0.68, t(H('diagram')), t(H('temperatures'), H('humidity'), H('dew'))), v(true, 0.5, t(H('air')), t(H('processes'), H('figures'))))},
  {name: 'Air handling unit', seconds: 600, analyses: unit(), layout: v(true, 0.13, t(H('figures')), v(false, 0.36, v(true, 0.55, t(H('unit')), t(H('diagram'), H('processes'))), v(true, 0.5, v(false, 0.5, t(H('temperatures')), t(H('recovery'))), v(false, 0.5, t(H('heat'), H('flows')), t(H('fans'), H('filters'))))))},
  {name: 'Fans and filters', seconds: 600, analyses: unit({filter_limit: '150'}), layout: v(false, 0.5, v(true, 0.5, t(H('flows')), t(H('fans'))), v(true, 0.5, t(H('filters')), t(H('filter_curve'))))},
  {name: 'Zones', seconds: 900, layout: v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'))},
  {name: 'Supply temperature', seconds: 600, analyses: loop(temperature, {unit: '°C', tolerance: '0.3'}), layout: v(false, 0.68, v(true, 0.46, t(L('response')), v(true, 0.55, t(L('output')), t(L('error'), 'scope.time'))), v(true, 0.3, t(L('figures')), v(true, 0.5, t(L('results'), L('steps')), t(L('compare'), L('overlay')))))},
  {name: 'Duct pressure', seconds: 300, analyses: loop(pressure, {unit: 'Pa', tolerance: '5'}), layout: v(false, 0.66, v(true, 0.4, t('scope.time'), v(true, 0.5, t(L('error')), t(L('output')))), v(true, 0.45, t(L('kept')), t(L('valve'))))},
  {name: 'Sensors', seconds: 600, layout: v(true, 0.45, t('scope.time'), t('scope.sensors'))},
  {name: 'Air balance', seconds: 600, layout: v(true, 0.4, t('scope.time'), v(false, 0.6, t('scope.airflow'), t('scope.commissioning')))},
  {name: 'Compare days', seconds: 86400, layout: v(true, 0.62, t('scope.compare'), v(false, 0.5, t('scope.records'), t('scope.sequence')))},
  {name: 'Day', seconds: 86400, layout: v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'))},
];
export const blackBox = {format: 1, task: 'Control', every: 2, window: 3000, pre: 70, trigger: {channel: 0, edge: 'rising', level: 0.5},
  channels: [{path: 'HALT', type: 'BOOL'}, ...['AIR.T_WATER', 'AIR.T_REC', 'AIR.T_SUP', 'AIR.T_OUT', 'AIR.V_SUP', 'AIR.V_EXT', 'CMD.HEATINGVALVE', 'CMD.WHEEL'].map(path => ({path, type: 'REAL'}))]};

const R = (at_ms, values) => ({at_ms, values});
export const tests = [
  {name: 'The controller reaches its limit and comes straight back', pou: 'FB_PI', cycle_ms: 100, columns: ['Enable', 'SP', 'PV', 'Kp', 'Ti', 'StartValue', 'CycleTime', 'Y', 'AtLimit'], rows: [
    R(0, {Enable: 'FALSE', SP: '20.0', PV: '18.0', Kp: '10.0', Ti: 'T#10s', StartValue: '30.0', CycleTime: 'T#100ms', Y: '30'}), R(100, {Enable: 'TRUE', Y: '50.2 ± 0.1'}),
    R(5000, {Y: '60 ± 0.3', AtLimit: 'FALSE'}), R(60000, {Y: '100', AtLimit: 'TRUE'}), R(60100, {PV: '21.0', Y: '< 75'})]},
  {name: 'Cooling, wheel and heating in turn', pou: 'FB_Split', cycle_ms: 100, columns: ['X', 'From0', 'At100', 'Y'], rows: [
    R(0, {X: '50.0', From0: '66.0', At100: '100.0', Y: '0'}), R(100, {X: '83.0', Y: '50 ± 0.01'}), R(200, {X: '12.0', From0: '24.0', At100: '0.0', Y: '50 ± 0.01'}), R(300, {X: '30.0', Y: '0'}), R(400, {From0: '5.0', At100: '5.0', Y: '0'})]},
  {name: 'CO2 and heat ask for air, the damper follows the flow', pou: 'FB_VavZone', cycle_ms: 100, columns: ['Enable', 'Occupied', 'CO2', 'T_Room', 'Flow', 'Demand', 'FlowSetpoint', 'Damper', 'Radiator'], rows: [
    R(0, {Enable: 'FALSE', Occupied: 'TRUE', CO2: '500.0', T_Room: '21.0', Flow: '0.0', Demand: '0', FlowSetpoint: '0', Damper: '5', Radiator: '30 ± 0.1'}), R(1000, {Enable: 'TRUE', FlowSetpoint: '300'}),
    R(2000, {CO2: '775.0', Demand: '50 ± 0.1', FlowSetpoint: '650 ± 1'}), R(3000, {T_Room: '24.5', Demand: '100', FlowSetpoint: '1000', Radiator: '0'}), R(20000, {Damper: '100'}), R(21000, {Flow: '1500.0', Damper: '< 100'})]},
  {name: 'The duct pressure follows the damper that is most open', pou: 'FB_PressureReset', cycle_ms: 100, columns: ['Enable', 'MostOpen', 'Rate', 'Setpoint'], rows: [
    R(0, {Enable: 'FALSE', MostOpen: '50.0', Rate: '1.0', Setpoint: '100'}), R(1000, {Enable: 'TRUE', MostOpen: '85.0', Setpoint: '100'}), R(2000, {MostOpen: '100.0'}), R(12000, {Setpoint: '110 ± 0.2', MostOpen: '40.0'}), R(80000, {Setpoint: '50'})]},
  {name: 'Water in the air at 20 °C and 50 %', pou: 'FC_WaterContent', cycle_ms: 100, columns: ['T', 'RH', 'OUT'], rows: [R(0, {T: '20.0', RH: '50.0', OUT: '7.26 ± 0.05'}), R(100, {T: '-10.0', RH: '90.0', OUT: '1.44 ± 0.05'})]},
  {name: 'The clock', pou: 'FC_HourText', cycle_ms: 100, columns: ['HourOfDay', 'OUT'], rows: [R(0, {HourOfDay: '6.51', OUT: '06:30'}), R(100, {HourOfDay: '0.01', OUT: '00:00'}), R(200, {HourOfDay: '23.99', OUT: '23:59'})]},
];

// A real day takes its real time in a recording: the demonstration is off and the clock goes at 1.
// The days end at 14:30, with the unit running, after three hours for the building to settle.
const real = (hour, more = {}) => [{at_s: 0, set: {'DemoRun.Run': false}}, {at_s: 3, set: {'Scene.TimeFactor': 1.0, 'Scene.StartHour': hour, 'Scene.NewDay': 5, ...more}}];
const summer = {'Scene.OutdoorMean': 22.0, 'Scene.OutdoorSwing': 6.5, 'Scene.OutdoorHumidity': 58.0, 'Scene.Sun': 1.0};
export const recordings = {
  'winter-day': {trace: 'Air handling unit', duration_s: 97200, record_from_s: 10800, sample_ms: 60000, limit_s: 280, steps: real(11.5)},
  'zones-winter-day': {trace: 'Zones', duration_s: 43200, record_from_s: 20, sample_ms: 30000, limit_s: 280, steps: real(6.0)},
  'summer-day': {trace: 'Air handling unit', duration_s: 97200, record_from_s: 10800, sample_ms: 60000, limit_s: 280, steps: real(11.5, summer)},
  'wheel-fault': {trace: 'Air handling unit', duration_s: 340, record_from_s: 120, sample_ms: 200},
  'frost': {trace: 'Supply temperature', duration_s: 640, record_from_s: 480, sample_ms: 100},
  'temperature-steps': {trace: 'Supply temperature', duration_s: 2700, record_from_s: 900, sample_ms: 1000, steps: [...real(9.0),
    {at_s: 1000, set: {'Board.WinterSupply': 23.0}}, {at_s: 1400, set: {'Board.WinterSupply': 20.0}}, {at_s: 1800, set: {'Loops.TemperatureKp': 5.0, 'Loops.TemperatureTi': 'T#8s'}}, {at_s: 1850, set: {'Board.WinterSupply': 23.0}}, {at_s: 2250, set: {'Board.WinterSupply': 20.0}}]},
  'demonstration': {trace: 'Day', duration_s: 1350, sample_ms: 1000},
};
