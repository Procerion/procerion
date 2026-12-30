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
  out.push(text('', [12, 4, 250, 48], name));
  out.push(...items);
};
const three = g => [['Red', `OUT.${g}RED`, 'high'], ['Yellow', `OUT.${g}YELLOW`, 'medium'], ['Green', `OUT.${g}GREEN`, 'info']];
const two = g => [['Red', `OUT.${g}RED`, 'high'], ['Green', `OUT.${g}GREEN`, 'info']];

const out = [];
top(out, 'Traffic lights', [
  w('status', '', [270, 10, 220, 36], {binding: 'MODETEXT', style: style('#111821', '', TEXT)}),
  w('status', '', [500, 10, 220, 36], {binding: 'STAGETEXT', style: style('#111821', '', SOFT)}),
  w('status', '', [730, 10, 100, 36], {binding: 'BOARD.CLOCKTEXT', style: style('#111821', '', SOFT)}),
  w('status_list', '', [850, 8, 200, 40], {rows: [{label: 'Flashes for a fault', binding: 'TRIP', severity: 'high'}], style: style('', '', TEXT)}),
  w('status_list', '', [1150, 8, 120, 40], {rows: [{label: 'All good', binding: 'LIMIT.ALLGOOD', severity: 'info'}], style: style('', '', TEXT)}),
]);
out.push(w('button_rail', '', [0, 56, 170, 664], {rail_layout: 'top',
  style: {background: '#111821', border_width: 0, radius: 0, button_background: '#111821'},
  actions: [['Overview', 'house', 'overview'], ['Greens', 'activity', 'greens'], ['Waiting', 'gauge', 'waiting'], ['Settings', 'sliders-horizontal', 'settings'], ['Traffic', 'wrench', 'traffic'], ['Alarms', 'bell', 'alarms']]
    .map(([name, icon, target]) => ({label: name, icon, target, height: 52, alignment: 'top'}))}));

let p = 'overview';
out.push(page(p));
[['Main road', 'MAIN', 'MAINROAD', three], ['Left turns', 'LEFT', 'LEFTTURN', three], ['Side road', 'SIDE', 'SIDEROAD', three], ['Walk, side road', 'WALKSIDE', 'WALKSIDE', two], ['Walk, main road', 'WALKMAIN', 'WALKMAIN', two]].forEach(([name, lamp, group, rows], i) => {
  const x = 192 + i * 215;
  out.push(card(p, [x, 80, 206, 300]));
  out.push(text(p, [x + 6, 86, 194, 40], name));
  out.push(w('status_list', p, [x + 10, 126, 186, 96], {rows: rows(lamp).map(([label, binding, severity]) => ({label, binding, severity})), style: style('', '', TEXT)}));
  out.push(num(p, [x + 8, 226, 190, 72], 'Green for', group + '.GREENFOR', 's', 0));
  out.push(num(p, [x + 8, 302, 190, 72], 'Red for', group + '.REDFOR', 's', 0));
});
out.push(w('status', p, [192, 392, 1066, 40], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(button1(p, [192, 444, 342, 60], 'Reset after a fault', 'RESETTRIPS', '#2b4a6b'));
out.push(lamps(p, [192, 516, 342, 184], 'Someone waits', [['Left turns', 'LEFTWAITS', 'medium'], ['Side road', 'SIDEWAITS', 'medium'], ['Across the side road', 'ASKSIDE', 'medium'], ['Across the main road', 'ASKMAIN', 'medium']]));
[['Cars that stand still', 'FIGURES.QUEUE', '', 0, {warn_high: '20', alarm_high: '35'}], ['A car waits, lately', 'FIGURES.WAITNOW', 's', 1, {warn_high: '35', alarm_high: '60'}], ['Cars per hour', 'FIGURES.CARSPERHOUR', '', 0], ['The last round', 'FIGURES.CYCLE', 's', 0]]
  .forEach(([name, path, unit, decimals, limits], i) => out.push(num(p, [546 + i * 180, 444, 172, 90], name, path, unit, decimals, limits)));
out.push(trend(p, [546, 546, 352, 154], 'Cars that stand still', 'FIGURES.QUEUE'));
out.push(trend(p, [908, 546, 350, 154], 'A car waits, lately [s]', 'FIGURES.WAITNOW'));

p = 'greens';
out.push(page(p));
[['Main road', 'MAIN', 'MAINROAD', 'NEED.MAXMAIN', 'MAINMAYEND'], ['Left turns', 'LEFT', 'LEFTTURN', 'NEED.MAXLEFT', 'LEFTMAYEND'], ['Side road', 'SIDE', 'SIDEROAD', 'NEED.MAXSIDE', 'SIDEMAYEND']].forEach(([name, fb, group, max, end], i) => {
  const x = 192 + i * 360;
  out.push(card(p, [x, 80, 346, 390]));
  out.push(text(p, [x + 8, 86, 330, 40], name));
  out.push(num(p, [x + 8, 132, 160, 80], 'Green for', group + '.GREENFOR', 's', 1));
  out.push(num(p, [x + 178, 132, 160, 80], 'Longest', max, 's', 0));
  out.push(num(p, [x + 8, 222, 160, 80], 'Since the last car', 'NEED.' + fb + 'EMPTY', 's', 1));
  out.push(num(p, [x + 178, 222, 160, 80], 'Others have waited', 'NEED.' + fb + 'WAITED', 's', 1));
  out.push(w('status_list', p, [x + 8, 312, 330, 40], {rows: [{label: 'The green may end', binding: end, severity: 'info'}], style: style('', '', TEXT)}));
  out.push(trend(p, [x + 8, 358, 330, 104], '', group + '.GREENFOR'));
});
out.push(lamps(p, [192, 482, 346, 218], 'Loops', [['Main road, stop line', 'SENS.MAINSTOP'], ['Main road, 35 m before', 'SENS.MAINFAR'], ['Left turns', 'SENS.LEFTSTOP'], ['Side road, stop line', 'SENS.SIDESTOP'], ['Side road, 35 m before', 'SENS.SIDEFAR']]));
out.push(lamps(p, [552, 482, 346, 218], 'Goes first', [['Bus on the main road', 'NEED.BUSFIRST', 'medium'], ['Ambulance on the side road', 'SENS.AMBULANCE', 'high']]));
out.push(lamps(p, [912, 482, 346, 218], 'Watched', [['Two greens that cross', 'CONFLICTTRIP', 'high'], ['A red lamp is dark', 'REDTRIP', 'high'], ['The loop of the side road', 'LIMIT.LOOPFAULT', 'medium']]));

p = 'waiting';
out.push(page(p));
[['Main road', 'WAITMAIN'], ['Left turns', 'WAITLEFT'], ['Side road', 'WAITSIDE'], ['All cars', 'WAITCARS'], ['People', 'WAITWALK']].forEach(([name, path], i) => out.push(num(p, [192 + i * 215, 80, 206, 110], name, 'FIGURES.' + path, 's', 1)));
out.push(trend(p, [192, 202, 640, 250], 'All cars, since the reset [s]', 'FIGURES.WAITCARS'));
out.push(trend(p, [192, 464, 640, 236], 'Cars per hour', 'FIGURES.CARSPERHOUR'));
out.push(table(p, [844, 202, 414, 250], 'Since the reset', [['Cars', 'FIGURES.CARS', '', 0], ['People', 'FIGURES.PEOPLE', '', 0], ['The last bus waited', 'FIGURES.BUSWAIT', 's', 1], ['The last ambulance waited', 'FIGURES.AMBULANCEWAIT', 's', 1]]));
out.push(params(p, [844, 464, 414, 150], 'Compare', [sw('Fixed times, without the loops', 'FIXEDPLAN')]));
out.push(button1(p, [844, 626, 414, 74], 'Count again from zero', 'BOARD.RESETFIGURES', '#2b4a6b', true));

p = 'settings';
out.push(page(p));
out.push(params(p, [192, 80, 528, 300], 'By the traffic', [number('Main road, longest green', 'NEED.MAXMAIN', 's', '15', '90'), number('Left turns, longest green', 'NEED.MAXLEFT', 's', '6', '40'), number('Side road, longest green', 'NEED.MAXSIDE', 's', '8', '60'), number('The queue has gone after', 'NEED.GAP', 's', '1.5', '6', 1), time('A bus gets no more than', 'NEED.BUSHOLD', '0s', '60s')]));
out.push(params(p, [732, 80, 526, 300], 'Fixed times', [sw('Use them', 'FIXEDPLAN'), number('Main road', 'NEED.PLANMAIN', 's', '15', '90'), number('Left turns', 'NEED.PLANLEFT', 's', '6', '40'), number('Side road', 'NEED.PLANSIDE', 's', '8', '60')]));
out.push(params(p, [192, 392, 528, 308], 'At night', [sw('Flash at night', 'BOARD.NIGHTFLASH'), number('From', 'BOARD.NIGHTFROM', 'h', '20', '24', 1), number('To', 'BOARD.NIGHTTO', 'h', '3', '9', 1), sw('Flash now', 'FORCENIGHT', true)]));
out.push(params(p, [732, 392, 526, 308], 'For safety: only in the program', [value('Across the side road, flashes', 'GROUP.CLEARSIDE', 's', 0), value('Across the main road, flashes', 'GROUP.CLEARMAIN', 's', 0), value('Red for all after cars', 'GROUP.BETWEEN.AFTERCARS', 's', 1), value('Red for all after people', 'GROUP.BETWEEN.AFTERPEOPLE', 's', 1)]));

p = 'traffic';
out.push(page(p));
out.push(params(p, [192, 80, 528, 150], 'Demonstration', [sw('Go through the day', 'DEMORUN.RUN'), value('Rounds', 'DEMORUN.ROUNDS', '', 0)]));
out.push(w('status', p, [192, 242, 528, 60], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(params(p, [192, 314, 528, 386], 'Traffic, when it is off', [number('Main road, each way', 'SCENE.MAINFLOW', '1/h', '0', '1200'), number('Left turns, each way', 'SCENE.LEFTFLOW', '1/h', '0', '400'), number('Side road, each way', 'SCENE.SIDEFLOW', '1/h', '0', '800'), number('People, each crossing', 'SCENE.WALKFLOW', '1/h', '0', '600'), sw('Less outside the busiest hours', 'SCENE.FOLLOWDAY')]));
out.push(params(p, [732, 80, 526, 300], 'Now', [button('A bus on the main road', 'SCENE.BUS', 'Send'), button('An ambulance on the side road', 'SCENE.AMBULANCE', 'Send'), sw('The loop of the side road is broken', 'SCENE.LOOPBROKEN'), sw('Red lamps of the main road are dark', 'SCENE.REDBROKEN'), sw('A relay sticks: green for people', 'SCENE.RELAYSTUCK')]));
out.push(trend(p, [732, 392, 526, 308], 'Cars that stand still', 'FIGURES.QUEUE'));

p = 'alarms';
out.push(page(p));
out.push(w('alarm_list', p, [192, 80, 1066, 620], {title: 'Alarms', plc_alarms: true, style: style(CARD, EDGE, '')}));

// The junction from above: every car, and what each signal shows.
const map = [];
p = 'map';
const box = (r, color, more = {}) => ({...w('rectangle', p, r, {style: {background: color, border: '', border_width: 0, radius: 3, text: ''}}), ...more});
map.push(w('panel', p, [0, 0, 1280, 720], {style: style('#1d3127', '', '')}));
map.push(box([600, 0, 80, 720], '#39434d'), box([0, 324, 1280, 120], '#39434d'));
map.push(box([545, 326, 34, 116], '#5d6b78'), box([701, 326, 34, 116], '#5d6b78'), box([602, 272, 76, 32], '#5d6b78'), box([602, 464, 76, 32], '#5d6b78'));
const MAIN = '#e6edf4', LEFT = '#8fc7ff', SIDE = '#ffd27a';
const car = (lane, k, r, color) => map.push(box(r, color, {visible_when: `MODEL.${lane}.CELLS[${k}]`}));
for (let k = 1; k <= 24; k++) {
  car('EAST', k, [535 - 46 * (12 - k) + 6, 414, 34, 20], MAIN);
  car('WEST', k, [745 + 46 * (11 - k) + 6, 334, 34, 20], MAIN);
}
for (let k = 7; k <= 11; k++) {
  car('LEFTEAST', k, [535 - 46 * (12 - k) + 6, 374, 34, 20], LEFT);
  car('LEFTWEST', k, [745 + 46 * (11 - k) + 6, 374, 34, 20], LEFT);
}
for (let k = 8; k <= 21; k++) car('SOUTH', k, [610, 262 - 46 * (12 - k) + 6, 20, 34], SIDE);
for (let k = 8; k <= 20; k++) car('NORTH', k, [650, 506 + 46 * (11 - k) + 6, 20, 34], SIDE);
const lamp = (x, y, path, color) => map.push({...w('rectangle', p, [x, y, 20, 20], {style: {background: color, border: '', border_width: 0, radius: 10, text: ''}}), visible_when: 'SENS.LIT.' + path});
const RED = '#ff4b3e', YELLOW = '#ffc22e', GREEN = '#35d07a';
const head = (x, y, across, ...groups) => {
  const long = 76, short = 26 * groups.length + 2;
  map.push(box(across ? [x, y, long, short] : [x, y, short, long], '#0a0e12'));
  groups.forEach((g, row) => [['RED', RED], ['YELLOW', YELLOW], ['GREEN', GREEN]].forEach(([n, color], i) => across ? lamp(x + 4 + i * 24, y + 4 + row * 26, g + n, color) : lamp(x + 4, y + 4 + i * 24, g + n, color)));
};
head(455, 452, true, 'LEFT', 'MAIN');
head(749, 262, true, 'MAIN', 'LEFT');
head(566, 180, false, 'SIDE');
head(686, 512, false, 'SIDE');
[[574, 278, 'WALKSIDE'], [686, 470, 'WALKSIDE'], [552, 450, 'WALKMAIN'], [708, 298, 'WALKMAIN']].forEach(([x, y, g]) => { lamp(x, y, g + 'RED', RED); lamp(x, y, g + 'GREEN', GREEN); });
map.push(text(p, [24, 16, 420, 50], 'The junction from above'));
map.push(w('status', p, [24, 72, 500, 60], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
map.push(w('status', p, [24, 142, 244, 48], {binding: 'MODETEXT', style: style(CARD, EDGE, TEXT)}));
map.push(w('status', p, [280, 142, 244, 48], {binding: 'STAGETEXT', style: style(CARD, EDGE, TEXT)}));
map.push(num(p, [860, 540, 190, 110], 'Cars that stand still', 'FIGURES.QUEUE', '', 0));
map.push(num(p, [1062, 540, 194, 110], 'A car waits, lately', 'FIGURES.WAITNOW', 's', 1));
export const hmi = [{name: 'Junction', design: {canvas: 'wide', start_panel: 'overview', widgets: out}}, {name: 'Map', design: {canvas: 'wide', start_panel: 'map', widgets: map}}];

const alarm = (name, message, nb, severity, variable) => ({name, message, messages: {nb}, severity, condition: 'on', variable});
export const alarms = {program: 'Limits', languages: ['nb'], alarms: [
  alarm('Conflict', 'Two greens that cross each other: the signals flash', 'To grønne som krysser hverandre: signalene blinker', 'high', 'ConflictTrip'),
  alarm('RedLamp', 'A red lamp is dark: the signals flash', 'En rød lampe er mørk: signalene blinker', 'high', 'RedTrip'),
  alarm('Loop', 'The loop of the side road is broken: it gets a green in every round', 'Sløyfa i sideveien er brutt: den får grønt i hver runde', 'medium', 'LoopFault'),
  alarm('Queue', 'Long queues for more than a minute', 'Lange køer i mer enn ett minutt', 'low', 'LongQueue'),
  alarm('People', 'Someone has waited 90 seconds to cross', 'Noen har ventet 90 sekunder på å krysse', 'low', 'LongWait'),
]};

const c = (path, unit, more = {}, type = 'REAL') => ({path, type, ...(unit ? {unit} : {}), ...more});
const on = path => c(path, '', {}, 'BOOL');
// Recorded, but left out of the plot until the eye beside its name is chosen: other units.
const hidden = {visible: false};
const greens = ['OUT.MAINGREEN', 'OUT.MAINYELLOW', 'OUT.MAINRED', 'OUT.LEFTGREEN', 'OUT.SIDEGREEN', 'OUT.WALKSIDEGREEN', 'OUT.WALKMAINGREEN'];
export const traces = [
  {name: 'Signals', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('FIGURES.QUEUE', '', {}, 'INT'), ...greens, ...['OUT.LEFTRED', 'OUT.SIDERED', 'SENS.LEFTSTOP', 'SENS.SIDESTOP', 'ALLARERED', 'TRIP'].map(on)].map(x => typeof x === 'string' ? on(x) : x), view: {board: 'Signals'}},
  {name: 'Greens', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('MAINROAD.GREENFOR', 's'), c('LEFTTURN.GREENFOR', 's'), c('SIDEROAD.GREENFOR', 's'), c('NEED.MAINEMPTY', 's', hidden), c('NEED.MAINWAITED', 's', hidden), ...['SENS.MAINSTOP', 'SENS.MAINFAR', 'SENS.SIDESTOP', 'SENS.SIDEFAR', 'MAINMAYEND', 'SIDEMAYEND'].map(on)], view: {board: 'Greens'}},
  {name: 'People', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('MODEL.ACROSSMAIN.WAITING', '', {}, 'INT'), ...['SENS.BUTTONMAIN', 'OUT.WAITMAIN', 'OUT.SIDEGREEN', 'OUT.WALKMAINGREEN', 'OUT.WALKMAINRED', 'SENS.BUTTONSIDE', 'OUT.WAITSIDE', 'OUT.MAINGREEN', 'OUT.WALKSIDEGREEN'].map(on)], view: {board: 'People'}},
  {name: 'Priority', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('MODEL.EAST.BUSWAIT', 's', hidden), c('MODEL.SOUTH.AMBULANCEWAIT', 's', hidden), c('FIGURES.QUEUE', '', {}, 'INT'), ...['SENS.BUS', 'NEED.BUSFIRST', 'SENS.AMBULANCE', 'OUT.MAINGREEN', 'OUT.LEFTGREEN', 'OUT.SIDEGREEN', 'OUT.WALKSIDEGREEN', 'OUT.WALKMAINGREEN'].map(on)], view: {board: 'Priority'}},
  {name: 'Conflict', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('MAINROAD.GREENFOR', 's'), ...['SENS.LIT.MAINGREEN', 'SENS.LIT.WALKMAINGREEN', 'OUT.WALKMAINGREEN', 'GREENCONFLICT', 'TRIP', 'ORDER.RUN', 'ORDER.FLASH', 'OUT.MAINYELLOW', 'OUT.SIDEYELLOW', 'SENS.LIT.MAINRED'].map(on)], view: {board: 'Conflict'}},
  {name: 'Waiting', task: 'Supervision', every: 1, buffer: 60000, mode: 'time', channels: [c('FIGURES.CARSPERHOUR', '', {scale: {raw_low: 0, raw_high: 100, low: 0, high: 1, unit: '×100/h'}}), c('FIGURES.WAITNOW', 's'), c('FIGURES.QUEUE', '', {}, 'INT'), c('FIGURES.CYCLE', 's', hidden), c('FIGURES.WAITCARS', 's'), c('FIGURES.WAITSIDE', 's', hidden), c('FIGURES.WAITWALK', 's', hidden), c('HOUR', 'h', hidden, 'LREAL'), on('ORDER.FLASH'), on('FIXEDPLAN')], view: {board: 'Waiting'}},
];

const v = (stacked, share, ...parts) => ({stacked, share, parts}), t = (...panels) => ({panels});
const plot = () => v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'));
export const views = [
  {name: 'Signals', seconds: 90, layout: plot()},
  {name: 'Greens', seconds: 120, layout: plot()},
  {name: 'People', seconds: 90, layout: plot()},
  {name: 'Priority', seconds: 60, layout: plot()},
  {name: 'Conflict', seconds: 10, layout: plot()},
  {name: 'Waiting', seconds: 86400, layout: plot()},
  {name: 'Waiting over traffic', seconds: 86400, layout: v(false, 0.6, t('scope.xy'), v(true, 0.55, t('scope.time'), t('scope.channels')))},
  {name: 'Compare waiting', seconds: 3600, layout: v(true, 0.62, t('scope.compare'), v(false, 0.5, t('scope.records'), t('scope.sequence')))},
];
export const blackBox = {format: 1, task: 'Control', every: 1, window: 600, pre: 80, trigger: {channel: 0, edge: 'rising', level: 0.5},
  channels: ['TRIP', 'GREENCONFLICT', 'REDMISSING', ...['MAINGREEN', 'LEFTGREEN', 'SIDEGREEN', 'WALKSIDEGREEN', 'WALKMAINGREEN', 'MAINRED', 'LEFTRED', 'SIDERED'].map(n => 'SENS.LIT.' + n), 'OUT.MAINGREEN', 'OUT.SIDEGREEN', 'OUT.WALKMAINGREEN'].map(path => ({path, type: 'BOOL'}))};

const R = (at_ms, values) => ({at_ms, values});
export const tests = [
  {name: 'Cars: red, red and yellow, green, yellow, red', pou: 'FB_SignalGroup', cycle_ms: 100, columns: ['Reset', 'Wanted', 'MayStart', 'MinGreen', 'EndTime', 'Red', 'Yellow', 'Green'], rows: [
    R(0, {Reset: 'FALSE', Wanted: 'TRUE', MayStart: 'FALSE', MinGreen: '6.0', EndTime: '3.0', Red: 'TRUE', Yellow: 'FALSE', Green: 'FALSE'}), R(500, {MayStart: 'TRUE', Red: 'TRUE', Yellow: 'TRUE', Green: 'FALSE'}), R(1500, {Red: 'FALSE', Yellow: 'FALSE', Green: 'TRUE'}),
    R(2000, {Wanted: 'FALSE', MayStart: 'FALSE', Green: 'TRUE'}), R(7400, {Green: 'TRUE'}), R(7500, {Green: 'FALSE', Yellow: 'TRUE', Red: 'FALSE'}), R(10400, {Yellow: 'TRUE'}), R(10500, {Red: 'TRUE', Yellow: 'FALSE'})]},
  {name: 'People: green, flashing green, red', pou: 'FB_SignalGroup', cycle_ms: 100, columns: ['Walk', 'Wanted', 'MayStart', 'MinGreen', 'EndTime', 'State', 'Red', 'Yellow', 'Green'], rows: [
    R(0, {Walk: 'TRUE', Wanted: 'TRUE', MayStart: 'TRUE', MinGreen: '7.0', EndTime: '11.0', State: '2', Red: 'FALSE', Yellow: 'FALSE', Green: 'TRUE'}), R(6900, {State: '2'}), R(7000, {Wanted: 'FALSE', State: '3', Green: 'TRUE'}), R(7500, {Green: 'FALSE', Red: 'FALSE', Yellow: 'FALSE'}), R(8000, {Green: 'TRUE'}), R(17900, {State: '3', Red: 'FALSE'}), R(18000, {State: '0', Red: 'TRUE', Green: 'FALSE'})]},
  {name: 'A green lasts while cars keep coming', pou: 'FB_GreenTime', cycle_ms: 100, columns: ['GreenFor', 'Cars', 'OthersWait', 'MinGreen', 'MaxGreen', 'Gap', 'MayEnd', 'Reason'], rows: [
    R(0, {GreenFor: '0.1', Cars: 'TRUE', OthersWait: 'FALSE', MinGreen: '6.0', MaxGreen: '30.0', Gap: '2.5', MayEnd: 'FALSE'}), R(100, {GreenFor: '10.0', MayEnd: 'FALSE'}), R(1000, {Cars: 'FALSE', MayEnd: 'FALSE'}), R(3300, {MayEnd: 'FALSE'}), R(3600, {MayEnd: 'TRUE', Reason: '1'}),
    R(4000, {Cars: 'TRUE', OthersWait: 'TRUE', MayEnd: 'FALSE'}), R(33700, {MayEnd: 'FALSE'}), R(34100, {MayEnd: 'TRUE', Reason: '2'}), R(34200, {GreenFor: '0.0', MayEnd: 'FALSE'})]},
  {name: 'An ambulance ends a green, but never too early', pou: 'FB_GreenTime', cycle_ms: 100, columns: ['GreenFor', 'Cars', 'Finish', 'Hold', 'LoopFault', 'MinGreen', 'FaultGreen', 'MayEnd', 'Reason'], rows: [
    R(0, {GreenFor: '3.0', Cars: 'TRUE', Finish: 'TRUE', Hold: 'FALSE', LoopFault: 'FALSE', MinGreen: '6.0', FaultGreen: '12.0', MayEnd: 'FALSE'}), R(100, {GreenFor: '6.0', MayEnd: 'TRUE', Reason: '3'}), R(200, {Hold: 'TRUE', MayEnd: 'FALSE'}), R(300, {Finish: 'FALSE', Hold: 'FALSE', LoopFault: 'TRUE', GreenFor: '11.0', MayEnd: 'FALSE'}), R(400, {GreenFor: '12.0', MayEnd: 'TRUE', Reason: '4'})]},
  {name: 'Two greens that cross are found in 0.3 seconds', pou: 'FB_ConflictMonitor', cycle_ms: 100, columns: ['Main', 'Left', 'Side', 'WalkSide', 'WalkMain', 'Conflict'], rows: [
    R(0, {Main: 'TRUE', Left: 'FALSE', Side: 'FALSE', WalkSide: 'TRUE', WalkMain: 'FALSE', Conflict: 'FALSE'}), R(1000, {WalkMain: 'TRUE', Conflict: 'FALSE'}), R(1100, {Conflict: 'FALSE'}), R(1200, {Conflict: 'TRUE'}), R(1300, {Main: 'FALSE', WalkSide: 'FALSE', Side: 'TRUE', Conflict: 'FALSE'}), R(2000, {Conflict: 'FALSE'}), R(2100, {WalkMain: 'FALSE', WalkSide: 'TRUE'}), R(2300, {Conflict: 'TRUE'})]},
  {name: 'Who crosses whom', pou: 'FC_Conflict', cycle_ms: 100, columns: ['A', 'B', 'OUT'], rows:
    [[1, 2, 1], [1, 3, 1], [1, 4, 0], [1, 5, 1], [2, 3, 1], [2, 4, 1], [2, 5, 1], [3, 4, 1], [3, 5, 0], [4, 5, 0], [3, 1, 1], [5, 3, 0], [1, 1, 0]].map(([A, B, r], i) => R(i * 100, {A: String(A), B: String(B), OUT: r ? 'TRUE' : 'FALSE'}))},
];

// The traffic of a recording is set by hand: the demonstration is off.
const by = (...steps) => [{at_s: 0, set: {'DemoRun.Run': false}}, ...steps];
const rush = {'Scene.MainFlow': 520.0, 'Scene.LeftFlow': 80.0, 'Scene.SideFlow': 190.0};
export const recordings = {
  'signals': {trace: 'Signals', duration_s: 420, record_from_s: 120, sample_ms: 100, steps: by()},
  'greens': {trace: 'Greens', duration_s: 420, record_from_s: 120, sample_ms: 100, steps: by()},
  'people': {trace: 'People', duration_s: 420, record_from_s: 120, sample_ms: 100, steps: by({at_s: 2, set: {'Scene.WalkFlow': 120.0}})},
  'bus-and-ambulance': {trace: 'Priority', duration_s: 380, record_from_s: 120, sample_ms: 100, steps: by({at_s: 200, set: {'Scene.Bus': true}}, {at_s: 202, set: {'Scene.Bus': false}}, {at_s: 290, set: {'Scene.Ambulance': true}}, {at_s: 292, set: {'Scene.Ambulance': false}})},
  'relay-sticks': {trace: 'Conflict', duration_s: 190, record_from_s: 60, sample_ms: 100, steps: by({at_s: 90, set: {'Scene.RelayStuck': true}}, {at_s: 150, set: {'Scene.RelayStuck': false, ResetTrips: true}}, {at_s: 152, set: {ResetTrips: false}})},
  'rush-by-traffic': {trace: 'Waiting', duration_s: 4500, record_from_s: 900, sample_ms: 1000, steps: by({at_s: 2, set: rush}, {at_s: 900, set: {'Board.ResetFigures': true}})},
  'rush-fixed-times': {trace: 'Waiting', duration_s: 4500, record_from_s: 900, sample_ms: 1000, steps: by({at_s: 2, set: {...rush, FixedPlan: true}}, {at_s: 900, set: {'Board.ResetFigures': true}})},
  'day': {trace: 'Waiting', duration_s: 86400, sample_ms: 60000, limit_s: 200, steps: by({at_s: 2, set: {'Scene.FollowDay': true, 'Scene.MainFlow': 600.0, 'Scene.LeftFlow': 100.0, 'Scene.SideFlow': 230.0, 'Scene.StartHour': 0.0, 'Scene.NewDay': 1, 'Board.NightFlash': true}})},
  'demonstration': {trace: 'Signals', duration_s: 640, sample_ms: 100},
};
