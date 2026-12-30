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
const page = p => w('panel', p, [180, 64, 1092, 648], {style: style(DEEP, '', '')});
const heading = name => ({label: name, kind: 'heading'});
const value = (name, binding, unit, decimals) => ({label: name, binding, unit, decimals, kind: 'value'});
const number = (name, binding, unit, min, max, decimals = 0) => ({label: name, binding, unit, decimals, kind: 'number', input: {min, max, keypad: true}});
const sw = (name, binding, confirm = false) => ({label: name, binding, kind: 'switch', confirm});
const button = (name, binding, unit) => ({label: name, binding, unit, kind: 'button'});
const time = (name, binding, min, max) => ({label: name, binding, kind: 'time', input: {time: true, min, max}});
const button1 = (p, r, name, path, color, confirm = false) => w('button', p, r, {actions: [{label: name, command: {path, kind: 'momentary', confirm}}], style: {background: color, border: EDGE, border_width: 1, radius: 6, button_background: color, button_text: '#ffffff'}});
const top = (out, name, items) => {
  out.push(w('rectangle', '', [0, 0, 1280, 56], {style: style('#111821', '', '')}));
  out.push(text('', [12, 4, 230, 48], name));
  out.push(...items);
};
const status = (p, r, binding, color = TEXT) => w('status', p, r, {binding, style: style(CARD, EDGE, color)});
const PASSENGER = '#6fb7ff', GOODS = '#ffb454';

const out = [];
top(out, 'Model railway', [
  w('status', '', [250, 10, 420, 36], {binding: 'SERVICETEXT', style: style('#111821', '', TEXT)}),
  w('status_list', '', [690, 8, 170, 40], {rows: [{label: 'Power in the rails', binding: 'RAIL.POWER', severity: 'info'}], style: style('', '', TEXT)}),
  w('status_list', '', [870, 8, 130, 40], {rows: [{label: 'Stands', binding: 'LIGHTS.FAULT', severity: 'high'}], style: style('', '', TEXT)}),
  w('status_list', '', [1150, 8, 120, 40], {rows: [{label: 'All good', binding: 'LIMIT.ALLGOOD', severity: 'info'}], style: style('', '', TEXT)}),
]);
out.push(w('button_rail', '', [0, 56, 170, 664], {rail_layout: 'top',
  style: {background: '#111821', border_width: 0, radius: 0, button_background: '#111821'},
  actions: [['Overview', 'house', 'overview'], ['Railway', 'sliders-horizontal', 'railway'], ['Blocks', 'activity', 'blocks'], ['Station', 'gauge', 'station'], ['Faults', 'wrench', 'faults'], ['Alarms', 'bell', 'alarms']]
    .map(([name, icon, target]) => ({label: name, icon, target, height: 52, alignment: 'top'}))}));

let p = 'overview';
out.push(page(p));
[['Passenger train', 'PASSENGER'], ['Goods train', 'GOODS']].forEach(([name, t], i) => {
  const x = 192 + i * 540;
  out.push(card(p, [x, 80, 526, 300]));
  out.push(text(p, [x + 8, 86, 250, 40], name));
  out.push(w('status', p, [x + 262, 88, 254, 36], {binding: t + '.STATETEXT', style: style('', '', TEXT)}));
  out.push(num(p, [x + 8, 134, 164, 84], 'Speed, as in real life', t + '.SCALESPEED', 'km/h', 0));
  out.push(num(p, [x + 181, 134, 164, 84], 'In block', t + '.BLOCK', '', 0));
  out.push(num(p, [x + 354, 134, 164, 84], 'Rounds', t + '.ROUNDS', '', 0));
  out.push(trend(p, [x + 8, 228, 510, 144], 'Speed [%]', t + '.SPEED'));
});
out.push(status(p, [192, 392, 1066, 40], 'DEMORUN.SCENETEXT', SOFT));
out.push(params(p, [192, 444, 342, 146], 'The railway', [sw('Open', 'SERVICEWANTED'), sw('Evening', 'EVENING')]));
out.push(button1(p, [192, 602, 166, 98], 'Reset after a fault', 'RESETFAULT', '#2b4a6b'));
out.push(button1(p, [368, 602, 166, 98], 'Stop all', 'STOPNOW', '#8a2a22'));
out.push(lamps(p, [546, 444, 350, 256], 'Track', [['Signal A is green', 'LIGHTS.AGREEN'], ['Signal B is green', 'LIGHTS.BGREEN'], ['The barriers are down', 'GATEREADY'], ['Platform lights', 'LIGHTS.PLATFORM', 'medium'], ['Windows of the houses', 'LIGHTS.HOUSES', 'medium']]));
out.push(num(p, [908, 444, 170, 122], 'Rounds per hour', 'FIGURES.ROUNDSPERHOUR', '', 0));
out.push(num(p, [1088, 444, 170, 122], 'Open for', 'FIGURES.SERVICEFOR', 'min', 0));
out.push(num(p, [908, 578, 170, 122], 'Current', 'RAIL.CURRENT', 'A', 2, {warn_high: '2.0', alarm_high: '3.0'}));
out.push(num(p, [1088, 578, 170, 122], 'Stopped by faults', 'FIGURES.STOPSFORFAULT', '', 0));

p = 'railway';
out.push(page(p));
out.push(params(p, [192, 80, 528, 300], 'Passenger train', [number('Address of the decoder', 'PASSENGER.ADDRESS', '', '1', '9999'), number('Speed on the line', 'PASSENGER.CRUISE', '%', '20', '80'), time('Stands at the platform', 'PLATFORMSTOP', '1s', '5m'), sw('Driven with a handset', 'PASSENGER.BYHAND'), value('Waited for others, in all', 'PASSENGER.WAITED', 's', 0)]));
out.push(params(p, [732, 80, 526, 300], 'Goods train', [number('Address of the decoder', 'GOODS.ADDRESS', '', '1', '9999'), number('Speed on the line', 'GOODS.CRUISE', '%', '20', '80'), sw('Driven with a handset', 'GOODS.BYHAND'), value('Waited for others, in all', 'GOODS.WAITED', 's', 0)]));
out.push(params(p, [192, 392, 528, 150], 'Demonstration', [sw('Go through the day', 'DEMORUN.RUN'), value('Days', 'DEMORUN.DAYS', '', 0)]));
out.push(params(p, [732, 392, 526, 150], 'Level crossing', [time('The lamps flash before the barriers move', 'WAY.WARNTIME', '1s', '10s'), value('Barriers down', 'TRACK.BARRIERDOWN', '', 0)]));
out.push(button1(p, [192, 554, 528, 60], 'Count again from zero', 'BOARD.RESETFIGURES', '#2b4a6b', true));

p = 'blocks';
out.push(page(p));
const names = ['Track A', 'Track B', 'East points', 'East curve', 'Straight, crossing', 'West curve', 'West points'];
out.push(lamps(p, [192, 80, 342, 390], 'A train stands there', names.map((n, i) => [`${i + 1} ${n}`, `TRACK.OCCUPIED[${i + 1}]`, 'medium'])));
out.push(lamps(p, [546, 80, 342, 390], 'A train has it', names.map((n, i) => [`${i + 1} ${n}`, `BOARD.RESERVED[${i + 1}]`])));
out.push(lamps(p, [900, 80, 358, 390], 'End of the block', [['Track A', 'TRACK.ATEND[1]', 'medium'], ['Track B', 'TRACK.ATEND[2]', 'medium'], ['East curve', 'TRACK.ATEND[4]', 'medium'], ['Straight', 'TRACK.ATEND[5]', 'medium'], ['West curve', 'TRACK.ATEND[6]', 'medium']]));
out.push(lamps(p, [192, 482, 342, 218], 'Points', [['East: towards track A', 'TRACK.EASTTOA'], ['East: ready for a train', 'EASTREADY'], ['West: towards track A', 'TRACK.WESTTOA'], ['West: ready for a train', 'WESTREADY']]));
out.push(lamps(p, [546, 482, 342, 218], 'Level crossing', [['Wanted', 'GATEWANTED', 'medium'], ['Lamp at the road', 'LIGHTS.ROADLEFT', 'high'], ['Bell', 'LIGHTS.BELL', 'medium'], ['Barriers are down', 'TRACK.BARRIERDOWN']]));
out.push(table(p, [900, 482, 358, 218], 'Trains', [['Passenger train, block', 'PASSENGER.BLOCK', '', 0], ['Its next block', 'PASSENGER.NEXTBLOCK', '', 0], ['Goods train, block', 'GOODS.BLOCK', '', 0], ['Its next block', 'GOODS.NEXTBLOCK', '', 0]]));

p = 'station';
out.push(page(p));
out.push(lamps(p, [192, 80, 420, 300], 'The command station', [['Answers', 'RAIL.ONLINE'], ['Power in the rails', 'RAIL.POWER'], ['Somebody pressed stop', 'RAIL.STOPPED', 'high'], ['Short circuit', 'RAIL.SHORT', 'high'], ['Simulated: no real railway', 'SIMULATED', 'medium']]));
[['Current', 'RAIL.CURRENT', 'A', 2, {warn_high: '2.0', alarm_high: '3.0'}], ['Highest', 'FIGURES.MOSTCURRENT', 'A', 2], ['Voltage to the rails', 'RAIL.VOLTAGE', 'V', 1], ['Temperature', 'RAIL.TEMPERATURE', '°C', 0, {warn_high: '60', alarm_high: '75'}]]
  .forEach(([name, path, unit, decimals, limits], i) => out.push(num(p, [624 + (i % 2) * 322, 80 + Math.floor(i / 2) * 155, 312, 145], name, path, unit, decimals, limits)));
out.push(trend(p, [192, 392, 1066, 200], 'Current [A]', 'RAIL.CURRENT'));
out.push(table(p, [192, 604, 1066, 96], '', [['Messages from the station', 'STATION.RECEIVED', '', 0], ['Commands it did not know', 'STATION.REFUSED', '', 0]]));

p = 'faults';
out.push(page(p));
out.push(label(p, [192, 72, 1066, 40], 'For the simulated railway, with the demonstration turned off'));
out.push(params(p, [192, 116, 528, 400], 'What goes wrong', [sw('A carriage is lost in the west curve', 'SCENE.CARRIAGE'), sw('A spanner on the rails', 'SCENE.SHORTCIRCUIT'), sw('The east points do not move', 'SCENE.POINTSSTUCK'), sw('The barriers do not come down', 'SCENE.BARRIERSTUCK'), sw('The network cable is out', 'SCENE.CABLEOUT'), sw('Stop button on the station', 'SCENE.STOPBUTTON')]));
out.push(params(p, [732, 116, 526, 200], 'By hand', [number('The handset, goods train', 'SCENE.HANDSPEED', '%', '0', '100'), sw('Goods train follows the handset', 'GOODS.BYHAND'), button('Trains', 'SCENE.PUTHOME', 'Put them home')]));
out.push(status(p, [732, 328, 526, 60], 'SERVICETEXT'));
out.push(button1(p, [732, 400, 526, 116], 'Reset after a fault', 'RESETFAULT', '#2b4a6b'));
out.push(trend(p, [192, 528, 1066, 172], 'Goods train, speed [%]', 'GOODS.SPEED'));

p = 'alarms';
out.push(page(p));
out.push(w('alarm_list', p, [192, 80, 1066, 620], {title: 'Alarms', plc_alarms: true, style: style(CARD, EDGE, '')}));

// The railway from above. The two trains go to the right through the station, up, to the left and down.
const map = [];
p = 'map';
const box = (r, color, more = {}) => ({...w('rectangle', p, r, {style: {background: color, border: '', border_width: 0, radius: 4, text: ''}}), ...more});
map.push(w('panel', p, [0, 0, 1280, 720], {style: style('#1f3a2a', '', '')}));
const X = 208, S = 72, LOW = 610, B = 540, HIGH = 196, SIDE = 69, TOP = 86.4, RIGHT = X + 12 * S;
const rail = 24, base = '#5b6470', kept = '#3d6fa8';
map.push(box([612, 90, 44, 260], '#39434d'));                                                     // the road
map.push(box([X + 2 * S, 480, 8 * S, 40], '#74695a'), text(p, [X + 2 * S + 180, 478, 240, 44], 'Station'));
// Each block: the track, and blue while a train has it.
const parts = {
  1: [[X + 2 * S, LOW, 8 * S, rail]], 2: [[X + 2 * S, B, 8 * S, rail]],
  3: [[X + 10 * S, LOW, 2 * S, rail], [X + 10 * S, B, rail, LOW - B]], 4: [[RIGHT, HIGH, rail, LOW - HIGH + rail]],
  5: [[X, HIGH, 12 * S, rail]], 6: [[X - rail, HIGH, rail, LOW - HIGH + rail]], 7: [[X, LOW, 2 * S, rail], [X + 2 * S - rail, B, rail, LOW - B]],
};
for (const [n, all] of Object.entries(parts)) for (const r of all) map.push(box(r, base), box(r, kept, {visible_when: `BOARD.RESERVED[${n}]`}));
const cell = train => k => {
  const y = k > 2 && k <= 10 && train === 'TWO' ? B : LOW;
  if (k <= 12) return [X + (k - 1) * S + 3, y - 2, S - 6, rail + 4];
  if (k <= 18) return [RIGHT - 2, LOW - (k - 12) * SIDE + 3, rail + 4, SIDE - 6];
  if (k <= 28) return [RIGHT - (k - 18) * TOP + 3, HIGH - 2, TOP - 6, rail + 4];
  return [X - rail - 2, HIGH + (k - 29) * SIDE + 3, rail + 4, SIDE - 6];
};
// The model counts from the west end of the station: 8 cells there, 2 points, 6 curve, 10 straight, 6 curve, 2 points.
for (const [train, color] of [['ONE', PASSENGER], ['TWO', GOODS]])
  for (let k = 1; k <= 34; k++) map.push(box(cell(train)(k <= 32 ? k + 2 : k - 32).map(Math.round), color, {visible_when: `MODEL.${train}.CELLS[${k}]`}));
const lamp = (x, y, path, color, size = 20) => map.push({...w('rectangle', p, [x, y, size, size], {style: {background: color, border: '', border_width: 0, radius: size / 2, text: ''}}), visible_when: path});
const RED = '#ff4b3e', GREEN = '#35d07a', LIGHT = '#ffe9a8';
for (const [y, s] of [[LOW + 30, 'A'], [B - 28, 'B']]) { map.push(box([X + 10 * S - 54, y, 50, 26], '#0a0e12')); lamp(X + 10 * S - 51, y + 3, `LIGHTS.${s}RED`, RED); lamp(X + 10 * S - 27, y + 3, `LIGHTS.${s}GREEN`, GREEN); }
map.push(box([578, 150, 30, 26], '#0a0e12'), box([660, 150, 30, 26], '#0a0e12'));
lamp(583, 153, 'LIGHTS.ROADLEFT', RED); lamp(665, 153, 'LIGHTS.ROADRIGHT', RED);
map.push(box([606, 178, 56, 16], '#ffffff', {visible_when: 'TRACK.BARRIERDOWN'}), box([606, 224, 56, 16], '#ffffff', {visible_when: 'TRACK.BARRIERDOWN'}));
[[300, 300], [372, 300], [820, 300], [892, 300]].forEach(([x, y]) => { map.push(box([x, y, 52, 60], '#7a4b3a')); lamp(x + 16, y + 18, 'LIGHTS.HOUSES', LIGHT); });
map.push(box([X + 2 * S, 474, 8 * S, 16], LIGHT, {visible_when: 'LIGHTS.PLATFORM'}));
map.push(box([X - rail - 6, 380, rail + 12, 44], '#d64b7f', {visible_when: 'SCENE.CARRIAGE'}));
map.push(text(p, [24, 10, 260, 46], 'From above'));
map.push(status(p, [290, 14, 560, 44], 'DEMORUN.SCENETEXT', SOFT));
map.push(status(p, [862, 14, 396, 44], 'SERVICETEXT'));
map.push(status(p, [300, 380, 300, 40], 'PASSENGER.STATETEXT', PASSENGER), status(p, [672, 380, 300, 40], 'GOODS.STATETEXT', GOODS));
map.push(label(p, [300, 422, 300, 40], 'Passenger train, track A'), label(p, [672, 422, 300, 40], 'Goods train, track B'));
export const hmi = [{name: 'Railway', design: {canvas: 'wide', start_panel: 'overview', widgets: out}}, {name: 'Map', design: {canvas: 'wide', start_panel: 'map', widgets: map}}];
if (map.length > 128) throw Error(`the map has ${map.length} parts`);

const alarm = (name, message, nb, severity, variable) => ({name, message, messages: {nb}, severity, condition: 'on', variable});
export const alarms = {program: 'Limits', languages: ['nb'], alarms: [
  alarm('Short', 'Short circuit in the rails: all trains stand', 'Kortslutning i skinnene: alle tog står', 'high', 'ShortCircuit'),
  alarm('Stop', 'Somebody pressed stop', 'Noen har trykket på stopp', 'medium', 'StopPressed'),
  alarm('Contact', 'No contact with the command station: use its own stop button', 'Ingen kontakt med sentralen: bruk stoppknappen på den', 'high', 'NoContact'),
  alarm('Points', 'Points do not move: the trains wait', 'En sporveksel går ikke over: togene venter', 'medium', 'PointsFault'),
  alarm('Barriers', 'The barriers do not come down: the trains wait', 'Bommene går ikke ned: togene venter', 'medium', 'BarrierFault'),
  alarm('Late', 'A train did not arrive at its next block', 'Et tog kom ikke fram til neste blokk', 'high', 'TrainLate'),
  alarm('Waits', 'A train has waited long: something is in the way', 'Et tog har ventet lenge: noe står i veien', 'low', 'LongWait'),
]};

const c = (path, unit, more = {}, type = 'REAL') => ({path, type, ...(unit ? {unit} : {}), ...more});
const on = path => c(path, '', {}, 'BOOL'), int = (path, more) => c(path, '', more, 'INT');
const hidden = {visible: false};
const trace = (name, analog, bits) => ({name, task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [...analog, ...bits.map(on)], view: {board: name}});
export const traces = [
  trace('Speed', [c('PASSENGER.ORDER', '%'), c('PASSENGER.SPEED', '%'), c('GOODS.ORDER', '%', hidden), c('GOODS.SPEED', '%'), c('MODEL.ONE.SPEED', 'cm/s', hidden)], ['PASSENGER.WAITING', 'PASSENGER.INSTATION', 'TRACK.ATEND[1]', 'GOODS.WAITING']),
  trace('Blocks', [int('PASSENGER.BLOCK'), int('GOODS.BLOCK'), c('PASSENGER.SPEED', '%', hidden), c('GOODS.SPEED', '%', hidden)], [1, 2, 3, 4, 5, 6, 7].map(n => `TRACK.OCCUPIED[${n}]`)),
  trace('Points', [int('EASTFOR'), int('WESTFOR'), c('GOODS.SPEED', '%', hidden)], ['WAY.EASTTOA', 'TRACK.EASTTOA', 'EASTREADY', 'EASTFAILED', 'WAY.WESTTOA', 'TRACK.WESTTOA', 'WESTREADY', 'LIGHTS.AGREEN', 'LIGHTS.BGREEN']),
  trace('Crossing', [c('PASSENGER.SPEED', '%'), c('GOODS.SPEED', '%')], ['GATEWANTED', 'LIGHTS.ROADLEFT', 'LIGHTS.BELL', 'LIGHTS.BARRIER', 'TRACK.BARRIERDOWN', 'GATEREADY', 'TRACK.OCCUPIED[4]', 'TRACK.OCCUPIED[5]', 'GATEFAILED']),
  trace('Handset', [c('GOODS.ORDER', '%'), c('GOODS.SPEED', '%'), int('GOODS.BLOCK', hidden)], ['GOODS.BYHAND', 'GOODS.WAITING', 'TRACK.ATEND[2]', 'TRACK.ATEND[4]', 'TRACK.ATEND[5]', 'TRACK.ATEND[6]']),
  trace('Power', [c('RAIL.CURRENT', 'A'), c('PASSENGER.SPEED', '%', hidden), c('GOODS.SPEED', '%', hidden), c('RAIL.VOLTAGE', 'V', hidden)], ['RAIL.POWER', 'RAIL.SHORT', 'RAIL.STOPPED', 'RAIL.ONLINE', 'ORDER.RUN', 'ORDER.FAULT', 'RESETFAULT']),
];

const v = (stacked, share, ...parts) => ({stacked, share, parts}), t = (...panels) => ({panels});
const plot = () => v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'));
export const views = [
  {name: 'Speed', seconds: 60, layout: plot()},
  {name: 'Blocks', seconds: 90, layout: plot()},
  {name: 'Points', seconds: 90, layout: plot()},
  {name: 'Crossing', seconds: 40, layout: plot()},
  {name: 'Handset', seconds: 90, layout: plot()},
  {name: 'Power', seconds: 60, layout: plot()},
];
export const blackBox = {format: 1, task: 'Control', every: 5, window: 600, pre: 80, trigger: {channel: 0, edge: 'rising', level: 0.5},
  channels: [{path: 'ORDER.FAULT', type: 'BOOL'}, ...['RAIL.CURRENT', 'PASSENGER.SPEED', 'GOODS.SPEED'].map(path => ({path, type: 'REAL'})), ...['PASSENGER.BLOCK', 'GOODS.BLOCK'].map(path => ({path, type: 'INT'})), ...['RAIL.ONLINE', 'RAIL.POWER', 'RAIL.SHORT', 'RAIL.STOPPED', 'EASTREADY', 'WESTREADY', 'GATEREADY'].map(path => ({path, type: 'BOOL'}))]};

const R = (at_ms, values) => ({at_ms, values});
export const tests = [
  {name: 'The barriers come down before a train may pass', pou: 'FB_CROSSING', cycle_ms: 100, columns: ['Approach', 'Warn', 'Travel', 'UseSensor', 'IsDown', 'Bell', 'Down', 'Safe', 'Failed'], rows: [
    R(0, {Approach: 'FALSE', Warn: 'T#2s', Travel: 'T#3s', UseSensor: 'TRUE', IsDown: 'FALSE', Bell: 'FALSE', Down: 'FALSE', Safe: 'FALSE'}), R(1000, {Approach: 'TRUE'}), R(1500, {Bell: 'TRUE', Down: 'FALSE', Safe: 'FALSE'}), R(3500, {Down: 'TRUE', Safe: 'FALSE'}),
    R(5000, {IsDown: 'TRUE'}), R(5300, {Safe: 'TRUE', Bell: 'FALSE', Down: 'TRUE'}), R(9000, {Approach: 'FALSE'}), R(9300, {Down: 'FALSE', Safe: 'FALSE'})]},
  {name: 'Barriers that stick are a fault, and never safe', pou: 'FB_CROSSING', cycle_ms: 100, columns: ['Approach', 'Warn', 'Travel', 'UseSensor', 'IsDown', 'Safe', 'Failed'], rows: [
    R(0, {Approach: 'TRUE', Warn: 'T#2s', Travel: 'T#3s', UseSensor: 'TRUE', IsDown: 'FALSE', Safe: 'FALSE', Failed: 'FALSE'}), R(10000, {Safe: 'FALSE', Failed: 'FALSE'}), R(12000, {Safe: 'FALSE', Failed: 'TRUE'})]},
  {name: 'A train covers the blocks it stands in', pou: 'FB_TrackModel', cycle_ms: 100, columns: ['Track', 'Length', 'Percent', 'Front', 'InBlock[1]'].slice(0, 4), rows: [
    R(0, {Track: '1', Length: '70.0', Percent: '0.0', Front: '150.0'}), R(1000, {Percent: '50.0'}), R(3000, {Front: '185.0 ± 6.0'}), R(8000, {Percent: '0.0', Front: '286.0 ± 8.0'}), R(10000, {Front: '290.0 ± 8.0'})]},
];

// The scenes of a recording are set by hand: the demonstration is off, and the railway opens after a second.
const by = (...steps) => [{at_s: 0, set: {'DemoRun.Run': false}}, {at_s: 1, set: {ServiceWanted: true}}, ...steps];
const at = (at_s, set) => ({at_s, set});
export const recordings = {
  'speed': {trace: 'Speed', duration_s: 200, record_from_s: 60, sample_ms: 100, steps: by()},
  'blocks': {trace: 'Blocks', duration_s: 240, record_from_s: 60, sample_ms: 100, steps: by()},
  'lost-carriage': {trace: 'Blocks', duration_s: 260, record_from_s: 60, sample_ms: 100, steps: by(at(100, {'Scene.Carriage': true}), at(190, {'Scene.Carriage': false}))},
  'points-stick': {trace: 'Points', duration_s: 240, record_from_s: 60, sample_ms: 100, steps: by(at(90, {'Scene.PointsStuck': true}), at(170, {'Scene.PointsStuck': false}))},
  'crossing': {trace: 'Crossing', duration_s: 180, record_from_s: 60, sample_ms: 100, steps: by()},
  'handset': {trace: 'Handset', duration_s: 220, record_from_s: 60, sample_ms: 100, steps: by(at(70, {'Goods.ByHand': true, 'Scene.HandSpeed': 65.0}))},
  'short-circuit': {trace: 'Power', duration_s: 170, record_from_s: 60, sample_ms: 100, steps: by(at(100, {'Scene.ShortCircuit': true}), at(115, {'Scene.ShortCircuit': false}), at(120, {ResetFault: true}), at(121, {ResetFault: false}))},
  'demonstration': {trace: 'Blocks', duration_s: 700, sample_ms: 100},
};
