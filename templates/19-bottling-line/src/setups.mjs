// The HMI, alarms, recipes, traces, scope views, black box, tests and recordings of the example, in the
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
const time = (name, binding, min, max) => ({label: name, binding, kind: 'time', input: {time: true, min, max}});
const choose = (name, binding, options) => ({label: name, binding, kind: 'number', input: {options: options.map((label, i) => ({label, value: String(i + 1)}))}});
const bar = (p, r, title, binding) => w('progress', p, r, {title, binding, style: style(CARD, EDGE, '')});
const button1 = (p, r, name, path, color, confirm = false) => w('button', p, r, {actions: [{label: name, command: {path, kind: 'momentary', confirm}}], style: {background: color, border: EDGE, border_width: 1, radius: 6, button_background: color, button_text: '#ffffff'}});
const gauge = (p, r, title, binding) => w('gauge', p, r, {title, binding, style: style(CARD, EDGE, '')});
const top = (out, name, items) => {
  out.push(w('rectangle', '', [0, 0, 1280, 56], {style: style('#111821', '', '')}));
  out.push(text('', [12, 4, 250, 48], name));
  out.push(...items);
};
const tower = [['Red', 'CMD.RED', 'high'], ['Yellow', 'CMD.YELLOW', 'medium'], ['Green', 'CMD.GREEN', 'info']];

const out = [];
top(out, 'Bottling line', [
  w('status', '', [270, 10, 250, 36], {binding: 'STATETEXT', style: style('#111821', '', TEXT)}),
  w('status', '', [530, 10, 320, 36], {binding: 'BOARD.CAUSETEXT', style: style('#111821', '', SOFT)}),
  ...tower.map(([label, binding, severity], i) => w('status_list', '', [858 + i * 104, 8, 100, 40], {rows: [{label, binding, severity}], style: style('', '', TEXT)})),
  w('status_list', '', [1174, 8, 100, 40], {rows: [{label: 'All good', binding: 'LIMIT.ALLGOOD', severity: 'info'}], style: style('', '', TEXT)}),
]);
out.push(w('button_rail', '', [0, 56, 170, 664], {rail_layout: 'top',
  style: {background: '#111821', border_width: 0, radius: 0, button_background: '#111821'},
  actions: [['Overview', 'house', 'overview'], ['Filler', 'droplets', 'filler'], ['Capper', 'settings', 'capper'], ['Efficiency', 'activity', 'efficiency'], ['Settings', 'sliders-horizontal', 'settings'], ['Plant', 'wrench', 'plant'], ['Alarms', 'bell', 'alarms']]
    .map(([name, icon, target]) => ({label: name, icon, target, height: 52, alignment: 'top'}))}));

let p = 'overview';
out.push(page(p));
// The machines from the left, with what each of them does now.
out.push(card(p, [192, 80, 1068, 250]));
out.push(w('pipe', p, [196, 296, 420, 18], {binding: 'CMD.SPEEDIN', flow_scale: '0.6'}));
out.push(w('pipe', p, [616, 296, 636, 18], {binding: 'CMD.SPEEDOUT', flow_scale: '0.6'}));
[['Filler', 204, 'INSIDE', '', 0, 'Bottles inside', [['Nozzles down', 'CMD.NOZZLESDOWN'], ['Fills', 'FILLING']]],
 ['Capper', 416, 'CAPRUN.LASTTORQUE', 'Nm', 2, 'Last torque', [['Clamp', 'CMD.CAPCLAMP'], ['Turns', 'CMD.CAPSPIN']]],
 ['Checkweigher', 628, 'TRACK.LASTJUICE', 'g', 1, 'Last bottle', [['Bottle on it', 'SENS.SCALEEYE'], ['Good', 'TRACK.BOTTLEOK']]],
 ['Pusher', 840, 'FIGURES.REJECTED', '', 0, 'Rejected', [['Out', 'CMD.REJECT'], ['In the bin', 'SENS.REJECTEYE']]],
 ['Packer', 1052, 'FIGURES.CASES', '', 0, 'Cases', [['Grips', 'CMD.PACKGRIP'], ['Empty case', 'SENS.CASEREADY']]]].forEach(([name, x, path, unit, decimals, title, rows]) => {
  out.push(w('rectangle', p, [x, 90, 200, 196], {style: style('#223145', '#4a6078', '')}));
  out.push(text(p, [x + 6, 94, 188, 36], name));
  out.push(num(p, [x + 8, 132, 184, 72], title, path, unit, decimals));
  out.push(w('status_list', p, [x + 8, 210, 184, 70], {rows: rows.map(([label, binding]) => ({label, binding, severity: 'info'})), style: style('', '', TEXT)}));
});
out.push(w('status', p, [192, 340, 1068, 40], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(button1(p, [192, 390, 166, 62], 'Start', 'STARTCMD', '#1f6f43'));
out.push(button1(p, [368, 390, 166, 62], 'Stop', 'STOPCMD', '#7a3030'));
out.push(button1(p, [192, 460, 342, 62], 'Reset after a fault', 'RESETTRIPS', '#2b4a6b'));
out.push(params(p, [192, 532, 342, 168], 'Order', [choose('Bottle', 'WANTEDFORMAT', ['0.33 l', '0.5 l', '1 l', 'Own bottle']), value('Left to make', 'BOARD.LEFTTOMAKE', '', 0), value('Ready in', 'BOARD.READYIN', 'min', 0)]));
[['Bottles per minute', 'FIGURES.RATE', '', 1], ['Good bottles', 'FIGURES.GOOD', '', 0], ['OEE', 'FIGURES.OEE', '%', 1], ['Buffer tank', 'SENS.LEVEL', '%', 1, {alarm_low: '20', warn_low: '35', warn_high: '80', alarm_high: '95'}]]
  .forEach(([name, path, unit, decimals, limits], i) => out.push(num(p, [546 + i * 180, 390, 172, 90], name, path, unit, decimals, limits)));
out.push(trend(p, [546, 492, 352, 208], 'Bottles per minute', 'FIGURES.RATE'));
out.push(trend(p, [908, 492, 352, 208], 'Juice in the last bottle [g]', 'TRACK.LASTJUICE'));

p = 'filler';
out.push(page(p));
[1, 2, 3, 4].forEach((n, i) => {
  const x = 192 + i * 270;
  out.push(card(p, [x, 80, 258, 300]));
  out.push(text(p, [x + 8, 86, 160, 40], 'Nozzle ' + n));
  out.push(w('valve', p, [x + 184, 88, 60, 60], {binding: 'CMD.VALVE' + n}));
  out.push(num(p, [x + 8, 152, 242, 70], 'Last bottle', 'TRACK.JUICE[' + n + ']', 'g', 1));
  out.push(num(p, [x + 8, 228, 242, 70], 'The valve is open', 'TRACK.OPENFOR[' + n + ']', 's', 2));
  out.push(num(p, [x + 8, 304, 242, 70], 'Gives', 'FLOW' + n, 'g/s', 1, {alarm_low: '200', warn_low: '215'}));
});
out.push(num(p, [192, 392, 166, 90], 'Wanted', 'BOTTLE.TARGET', 'g', 0));
out.push(num(p, [368, 392, 166, 90], 'May be wrong by', 'BOTTLE.TOLERANCE', 'g', 0));
out.push(lamps(p, [546, 392, 344, 90], 'Now', [['Waits for bottles', 'STARVED', 'medium'], ['Bottles cannot leave', 'BLOCKED', 'medium']]));
out.push(num(p, [902, 392, 174, 90], 'Tank', 'SENS.LEVEL', '%', 1));
out.push(num(p, [1086, 392, 174, 90], 'Pump', 'CMD.PUMP', '%', 0));
out.push(trend(p, [192, 494, 344, 206], 'Buffer tank [%]', 'SENS.LEVEL'));
out.push(trend(p, [546, 494, 344, 206], 'Nozzle 3 gives [g/s]', 'FLOW3'));
out.push(trend(p, [902, 494, 358, 206], 'Nozzle 3, last bottle [g]', 'TRACK.JUICE[3]'));

p = 'capper';
out.push(page(p));
out.push(num(p, [192, 80, 256, 94], 'Torque of the last cap', 'CAPRUN.LASTTORQUE', 'Nm', 2));
out.push(num(p, [460, 80, 256, 94], 'Tight after', 'CAPRUN.LASTANGLE', 'turns', 2));
out.push(num(p, [192, 186, 256, 94], 'Wanted torque', 'BOTTLE.CAPTORQUE', 'Nm', 2));
out.push(num(p, [460, 186, 256, 94], 'Wrong in a row', 'TRACK.CAPSWRONG', '', 0, {warn_high: '1', alarm_high: '3'}));
out.push(params(p, [728, 80, 532, 200], 'A good cap', [number('Tight no sooner than', 'CAPRUN.ANGLEFROM', 'turns', '0', '2', 2), number('And no later than', 'CAPRUN.ANGLETO', 'turns', '0', '2', 2), value('Caps so far', 'CAPCOUNT', '', 0)]));
out.push(table(p, [192, 292, 524, 170], 'Rejected since the program started', [['For the weight', 'TRACK.BADWEIGHT', '', 0], ['For the cap', 'TRACK.BADCAP', '', 0]]));
out.push(lamps(p, [728, 292, 532, 170], 'The last bottle', [['The weight is good', 'TRACK.WEIGHTOK'], ['The bottle is good', 'TRACK.BOTTLEOK'], ['A bad bottle did not fall into the bin', 'REJECTMISSED', 'high']]));
out.push(trend(p, [192, 474, 524, 226], 'Torque [Nm]', 'SENS.TORQUE'));
out.push(trend(p, [728, 474, 532, 226], 'Tight after [turns]', 'CAPRUN.LASTANGLE'));

p = 'efficiency';
out.push(page(p));
[['OEE [%]', 'FIGURES.OEE'], ['Availability [%]', 'FIGURES.AVAILABILITY'], ['Performance [%]', 'FIGURES.PERFORMANCE'], ['Quality [%]', 'FIGURES.QUALITY']].forEach(([title, path], i) => out.push(gauge(p, [192 + i * 270, 80, 258, 190], title, path)));
out.push(text(p, [192, 280, 524, 40], 'Where the time was lost [% of it]'));
['Empty bottles', 'The packer', 'Juice', 'Caps', 'Open guard', 'Not rejected', 'Emergency stop', 'Change of bottle', 'Compressed air'].forEach((name, i) =>
  out.push(bar(p, [192 + (i % 3) * 178, 326 + (i / 3 | 0) * 98, 168, 90], name, 'BOARD.BOOK.SHARE[' + (i + 1) + ']')));
out.push(table(p, [732, 282, 528, 300], 'Since the reset', [['Planned time', 'FIGURES.PLANNEDMIN', 'min', 1], ['Time it ran', 'FIGURES.RUNMIN', 'min', 1], ['Stops', 'FIGURES.STOPS', '', 0], ['Running time for each stop', 'FIGURES.MINUTESBETWEEN', 'min', 1], ['Bottles', 'FIGURES.TOTAL', '', 0], ['Rejected', 'FIGURES.REJECTED', '', 0]]));
out.push(label(p, [192, 624, 254, 40], 'Costs the most time:'));
out.push(w('status', p, [446, 622, 270, 44], {binding: 'FIGURES.LONGESTSTOP', style: style(CARD, EDGE, TEXT)}));
out.push(button1(p, [732, 594, 528, 72], 'Start again from zero', 'BOARD.RESETFIGURES', '#2b4a6b', true));

p = 'settings';
out.push(page(p));
out.push(params(p, [192, 80, 524, 300], 'Order and filling', [number('Good bottles to make', 'BOARD.ORDERSIZE', '', '1', '1000000'), number('How much one bottle teaches', 'TRACK.SHARE', '', '0', '1', 2), time('The nozzles drip for', 'FILLRUN.DRIPTIME', '0s', '3s'), heading('Change of bottle'), time('It takes', 'LINERUN.CHANGETIME', '5s', '1h')]));
out.push(params(p, [728, 80, 532, 300], 'Buffer tank and belts', [number('Level', 'FLOW.LEVELSETPOINT', '%', '30', '80'), number('Gain', 'FLOW.LEVELKP', '%/%', '0', '20', 1), time('Integral time', 'FLOW.LEVELTI', '1s', '10m'), number('Speed when bottles queue, of full', 'FLOW.SLOW', '', '0.2', '1', 2)]));
out.push(params(p, [192, 392, 524, 308], 'Own bottle', [number('Juice', 'OWNFORMAT.TARGET', 'g', '50', '2000'), number('May be wrong by', 'OWNFORMAT.TOLERANCE', 'g', '1', '100'), number('Empty bottle with cap', 'OWNFORMAT.TARE', 'g', '5', '900'), number('Diameter', 'OWNFORMAT.DIAMETER', 'm', '0.04', '0.12', 3), number('Torque of the cap', 'OWNFORMAT.CAPTORQUE', 'Nm', '0.5', '4', 2), number('Speed of the belts', 'OWNFORMAT.SPEED', 'm/s', '0.2', '0.8', 2), number('Best rate', 'OWNFORMAT.BESTRATE', '1/min', '10', '120')]));
out.push(w('parameters', p, [728, 392, 532, 308], {title: 'Recipes for the own bottle', plc_recipes: 'Own bottle', style: style(CARD, EDGE, '')}));

p = 'plant';
out.push(page(p));
out.push(params(p, [192, 80, 524, 200], 'Demonstration', [sw('Go through the shift', 'DEMORUN.RUN'), value('Rounds', 'DEMORUN.ROUNDS', '', 0), value('Bottles on the line', 'BOTTLES.COUNT', '', 0)]));
out.push(params(p, [728, 80, 532, 380], 'Faults, when it is off', [sw('No empty bottles', 'SCENE.NOBOTTLES'), sw('No caps', 'SCENE.NOCAPS'), sw('No cases', 'SCENE.NOCASES'), sw('No juice to the tank', 'SCENE.NOJUICE'), sw('The pusher is stuck', 'SCENE.PUSHERSTUCK'), sw('A guard is open', 'SCENE.GUARDOPEN'), sw('Emergency stop', 'SCENE.ESTOP'), number('Nozzle 3 is clogged', 'SCENE.CLOG', '%', '0', '40'), button('One crooked cap', 'SCENE.CROOKEDCAP', 'Now')]));
out.push(w('status', p, [192, 292, 524, 60], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, EDGE, SOFT)}));
out.push(lamps(p, [192, 364, 524, 336], 'What holds the line', [['Emergency stop', 'ESTOPTRIP', 'high'], ['Guard', 'GUARDTRIP', 'high'], ['Compressed air', 'AIRTRIP', 'high'], ['Caps', 'CAPTRIP', 'high'], ['Bottle not rejected', 'REJECTTRIP', 'high']]));
out.push(trend(p, [728, 472, 532, 228], 'Compressed air [bar]', 'SENS.AIR'));

p = 'alarms';
out.push(page(p));
out.push(w('alarm_list', p, [192, 80, 1068, 620], {title: 'Alarms', plc_alarms: true, style: style(CARD, EDGE, '')}));

// The big board over the line: every bottle on its way, and the figures.
const big = [];
p = 'board';
big.push(w('panel', p, [0, 0, 1280, 720], {style: style(DEEP, '', '')}));
big.push(text(p, [40, 14, 360, 56], 'Bottling line'));
big.push(w('status', p, [420, 18, 480, 48], {binding: 'BOARD.CAUSETEXT', style: style(DEEP, '', TEXT)}));
tower.forEach(([label, binding, severity], i) => big.push(w('status_list', p, [930 + i * 104, 20, 100, 44], {rows: [{label, binding, severity}], style: style('', '', TEXT)})));
big.push(card(p, [30, 80, 1220, 250]));
const at = m => 40 + m / 5.28 * 1200;
[['Filler', 1.33, 1.67], ['Capper', 2.5, 2.7], ['Scale', 3.27, 3.53], ['Pusher', 3.78, 4.02], ['Packer', 4.75, 5.28]].forEach(([name, from, to]) => {
  big.push(w('rectangle', p, [Math.round(at(from)), 140, Math.round(at(to) - at(from)), 130], {style: style('#223145', '#4a6078', '')}));
  big.push(label(p, [Math.round((at(from) + at(to)) / 2) - 60, 92, 120, 40], name));
});
big.push(w('rectangle', p, [40, 262, 1200, 16], {style: style('#5b6b7d', '', '')}));
const cell = (i, array, color) => big.push({...w('rectangle', p, [40 + (i - 1) * 25 + 4, 196, 17, 66], {style: {background: color, border: '', border_width: 0, radius: 5, text: ''}}), visible_when: 'PICTURE.' + array + '[' + i + ']'});
for (let i = 1; i <= 48; i++) {
  if (i <= 15) cell(i, 'EMPTY', '#c9d4df');
  if (i >= 12) cell(i, 'GOOD', '#f0a52a');
  if (i >= 15) cell(i, 'BAD', '#e0483e');
}
big.push(w('status', p, [40, 284, 1200, 38], {binding: 'DEMORUN.SCENETEXT', style: style(CARD, '', SOFT)}));
[['Good bottles', 'FIGURES.GOOD', '', 0], ['Left to make', 'BOARD.LEFTTOMAKE', '', 0], ['Bottles per minute', 'FIGURES.RATE', '', 1], ['Rejected', 'FIGURES.REJECTED', '', 0], ['Stops', 'FIGURES.STOPS', '', 0], ['Ready in', 'BOARD.READYIN', 'min', 0]]
  .forEach(([name, path, unit, decimals], i) => big.push(num(p, [30 + (i % 3) * 206, 350 + (i / 3 | 0) * 172, 194, 160], name, path, unit, decimals)));
big.push(gauge(p, [652, 350, 292, 332], 'OEE [%]', 'FIGURES.OEE'));
big.push(trend(p, [958, 350, 292, 332], 'Bottles per minute', 'FIGURES.RATE'));
export const hmi = [{name: 'Bottling', design: {canvas: 'wide', start_panel: 'overview', widgets: out}}, {name: 'Board', design: {canvas: 'wide', start_panel: 'board', widgets: big}}];

const alarm = (name, message, nb, severity, variable) => ({name, message, messages: {nb}, severity, condition: 'on', variable});
export const alarms = {program: 'Limits', languages: ['nb'], alarms: [
  alarm('EStop', 'Emergency stop', 'Nødstopp', 'high', 'EStopTrip'),
  alarm('Guard', 'A guard was opened while the line was on', 'Et vern ble åpnet mens linja var på', 'high', 'GuardTrip'),
  alarm('NotRejected', 'A bad bottle was not rejected: find it after the pusher', 'En dårlig flaske ble ikke støtt ut: finn den etter utstøteren', 'high', 'RejectTrip'),
  alarm('Caps', 'Three wrong caps in a row: look in the hopper', 'Tre gale korker på rad: se i korkmagasinet', 'high', 'CapTrip'),
  alarm('Air', 'Too little compressed air', 'For lite trykkluft', 'high', 'AirTrip'),
  alarm('Juice', 'Too little juice in the buffer tank', 'For lite juice i buffertanken', 'medium', 'LevelLow'),
  alarm('Nozzle', 'A nozzle gives too little: clean it', 'En fylledyse gir for lite: rens den', 'medium', 'NozzleClogged'),
  alarm('Bottles', 'No empty bottles to the filler', 'Ingen tomme flasker til fylleren', 'low', 'NoBottles'),
  alarm('Packer', 'The packer holds the line: are there cases?', 'Pakkeren holder linja: er det kasser?', 'low', 'PackerWaits'),
]};

const own = ['TARGET', 'TOLERANCE', 'TARE', 'DIAMETER', 'CAPTORQUE', 'SPEED', 'BESTRATE'];
export const recipes = [{name: 'Own bottle', on_plc: true, program: 'Main', variables: own.map(n => ({path: 'OWNFORMAT.' + n, type: 'REAL'})), recipes: [
  {name: 'Cider 0.75 l', values: ['750.0', '18.0', '32.0', '0.078', '1.6', '0.45', '44.0']},
  {name: 'Syrup 0.25 l', values: ['250.0', '8.0', '18.0', '0.055', '1.1', '0.5', '80.0']},
  {name: 'Oat drink 1 l', values: ['1000.0', '20.0', '36.0', '0.08', '1.7', '0.45', '36.0']},
]}];

const c = (path, unit, more = {}, type = 'REAL') => ({path, type, ...(unit ? {unit} : {}), ...more});
const on = path => c(path, '', {}, 'BOOL');
// Recorded, but left out of the plot until the eye beside its name is chosen: other units.
const hidden = {visible: false};
export const traces = [
  {name: 'Filling', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('INSIDE', '', {}, 'INT'), ...['CMD.ENTRYGATE', 'SENS.ENTRYEYE', 'SENS.FILLERFULL', 'CMD.NOZZLESDOWN', 'CMD.VALVE1', 'CMD.VALVE2', 'CMD.VALVE3', 'CMD.VALVE4', 'CMD.EXITGATE', 'SENS.EXITEYE'].map(on)], view: {board: 'Filling'}},
  {name: 'Cap', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('SENS.ANGLE', 'turns'), c('SENS.TORQUE', 'Nm'), c('BOTTLE.CAPTORQUE', 'Nm'), on('SENS.CAPEYE'), on('CMD.CAPCLAMP'), on('CMD.CAPSPIN'), on('CMD.CAPSTOP'), on('CAPGOOD')],
    trigger: {channel: 'CMD.CAPCLAMP', edge: 'rising', level: 0.5, pre: 10, window: 200}, view: {board: 'Cap'}},
  {name: 'Weights', task: 'Supervision', every: 1, buffer: 60000, mode: 'time', channels: [1, 2, 3, 4].map(n => c('TRACK.JUICE[' + n + ']', 'g')).concat([c('BOTTLE.TARGET', 'g'), c('FLOW3', 'g/s', hidden), c('TRACK.OPENFOR[3]', 's', hidden), c('SENS.LEVEL', '%', hidden), on('TRACK.BOTTLEOK')]), view: {board: 'Weights'}},
  {name: 'Reject', task: 'Control', every: 1, buffer: 60000, mode: 'time', channels: [c('SENS.WEIGHT', 'g'), c('TRACK.LASTJUICE', 'g'), c('SENS.ENCODER', 'm', hidden, 'LREAL'), ...['SENS.SCALEEYE', 'TRACK.WEIGHTOK', 'TRACK.BOTTLEOK', 'CMD.REJECT', 'SENS.REJECTEYE', 'REJECTTRIP', 'CMD.BELTOUT'].map(on)], view: {board: 'Reject'}},
  {name: 'Buffer tank', task: 'Control', every: 10, buffer: 60000, mode: 'time', channels: [c('FLOW.LEVELSETPOINT', '%'), c('SENS.LEVEL', '%'), c('CMD.PUMP', '%'), c('FLOW.LEVELKP', '%/%', hidden), c('FLOW.LEVELTI', '', hidden, 'TIME'), c('FIGURES.RATE', '1/min', hidden), on('FILLING'), on('ORDER.RUNNING')], view: {board: 'Buffer tank'}},
  {name: 'Line', task: 'Supervision', every: 1, buffer: 60000, mode: 'time', channels: [c('FIGURES.RATE', '1/min'), c('BOTTLES.COUNT', '', {}, 'INT'), c('CMD.SPEEDOUT', 'm/s', hidden), c('BOARD.CAUSE', '', hidden, 'INT'), ...['ORDER.RUNNING', 'TRIP', 'STARVED', 'BLOCKED', 'SENS.QUEUEEYE', 'CMD.PACKGRIP'].map(on)], view: {board: 'Line'}},
  {name: 'Efficiency', task: 'Supervision', every: 10, buffer: 60000, mode: 'time', channels: [c('FIGURES.OEE', '%'), c('FIGURES.AVAILABILITY', '%'), c('FIGURES.PERFORMANCE', '%'), c('FIGURES.QUALITY', '%'), c('FIGURES.RATE', '1/min', hidden), c('FIGURES.GOOD', '', hidden, 'UDINT'), c('BOARD.CAUSE', '', hidden, 'INT'), on('ORDER.RUNNING')], view: {board: 'Efficiency'}},
];

const LOOP = 'org.procerion.control/loop', L = n => LOOP + ':' + n;
const level = [{tool: LOOP, inputs: {sp: 'FLOW.LEVELSETPOINT', pv: 'SENS.LEVEL', out: 'CMD.PUMP', kp: 'FLOW.LEVELKP', ti: 'FLOW.LEVELTI'}, settings: {unit: '%', tolerance: '1.5'}}];
const v = (stacked, share, ...parts) => ({stacked, share, parts}), t = (...panels) => ({panels});
const plot = () => v(false, 0.76, t('scope.time'), t('scope.channels', 'scope.events'));
export const views = [
  {name: 'Filling', seconds: 10, layout: plot()},
  {name: 'Cap', seconds: 5, layout: plot()},
  {name: 'Torque over angle', seconds: 20, layout: v(false, 0.6, t('scope.xy'), v(true, 0.55, t('scope.time'), t('scope.channels')))},
  {name: 'Weights', seconds: 180, layout: plot()},
  {name: 'Reject', seconds: 6, layout: plot()},
  {name: 'Buffer tank', seconds: 400, analyses: level, layout: v(false, 0.68, v(true, 0.46, t(L('response')), v(true, 0.55, t(L('output')), t(L('error'), 'scope.time'))), v(true, 0.3, t(L('figures')), v(true, 0.5, t(L('results'), L('steps')), t(L('compare'), L('overlay')))))},
  {name: 'Line', seconds: 120, layout: plot()},
  {name: 'Efficiency', seconds: 3600, layout: plot()},
  {name: 'Compare caps', seconds: 5, layout: v(true, 0.62, t('scope.compare'), v(false, 0.5, t('scope.records'), t('scope.sequence')))},
];
export const blackBox = {format: 1, task: 'Control', every: 1, window: 2000, pre: 80, trigger: {channel: 0, edge: 'rising', level: 0.5},
  channels: [...['TRIP', 'SENS.SCALEEYE', 'TRACK.BOTTLEOK', 'CMD.REJECT', 'SENS.REJECTEYE', 'CMD.CAPCLAMP', 'CAPGOOD', 'FILLING', 'CMD.PACKGRIP', 'SENS.PACKEYE'].map(path => ({path, type: 'BOOL'})), ...['SENS.TORQUE', 'SENS.ANGLE', 'SENS.WEIGHT', 'SENS.AIR', 'SENS.LEVEL'].map(path => ({path, type: 'REAL'}))]};

const R = (at_ms, values) => ({at_ms, values});
export const tests = [
  {name: 'The tracking keeps the bottles in order', pou: 'FB_BottleTrack', cycle_ms: 10, columns: ['Filled', 'Nozzle', 'Seconds', 'Capped', 'CapOk', 'Weighed', 'Count', 'OutNozzle', 'OutSeconds', 'OutCapOk', 'Lost'], rows: [
    R(0, {Filled: 'TRUE', Nozzle: '1', Seconds: '2.1', Count: '1'}), R(10, {Nozzle: '2', Seconds: '2.2', Count: '2'}), R(20, {Filled: 'FALSE', Capped: 'TRUE', CapOk: 'TRUE', Count: '2'}), R(30, {CapOk: 'FALSE'}),
    R(40, {Capped: 'FALSE', Weighed: 'TRUE', Count: '1', OutNozzle: '1', OutSeconds: '2.1 ± 0.001', OutCapOk: 'TRUE'}), R(50, {Count: '0', OutNozzle: '2', OutSeconds: '2.2 ± 0.001', OutCapOk: 'FALSE', Lost: 'FALSE'}), R(60, {OutNozzle: '0', Lost: 'TRUE'})]},
  {name: 'The scale is read after it has settled', pou: 'FB_Checkweigher', cycle_ms: 10, columns: ['Eye', 'Signal', 'Weight', 'Done'], rows: [
    R(0, {Eye: 'TRUE', Signal: '100.0', Done: 'FALSE'}), R(150, {Signal: '520.0'}), R(200, {Signal: '530.0'}), R(250, {Eye: 'FALSE', Weight: '525 ± 0.01', Done: 'TRUE'}), R(260, {Weight: '525 ± 0.01', Done: 'FALSE'})]},
  {name: 'A nozzle that gives less stays open longer', pou: 'FB_NozzleFlow', cycle_ms: 10, columns: ['Weighed', 'Juice', 'Seconds', 'Target', 'Share', 'Flow', 'OpenFor'], rows: [
    R(0, {Weighed: 'FALSE', Juice: '400.0', Seconds: '2.0', Target: '500.0', Share: '0.5', Flow: '230', OpenFor: '2.174 ± 0.001'}), R(10, {Weighed: 'TRUE', Flow: '215 ± 0.01', OpenFor: '2.326 ± 0.001'}), R(20, {Juice: '0.0', Flow: '215 ± 0.01'}), R(30, {Juice: '400.0', Seconds: '0.0', Flow: '215 ± 0.01'})]},
  {name: 'The pusher follows the belt, and the eye checks it', pou: 'FB_RejectTrack', cycle_ms: 10, columns: ['Bad', 'Belt', 'InBin', 'Push', 'Pending', 'Missed'], rows: [
    R(0, {Bad: 'TRUE', Belt: '10.0', Push: 'FALSE', Pending: '1'}), R(10, {Bad: 'FALSE', Belt: '10.36', Push: 'FALSE'}), R(20, {Belt: '10.38', Push: 'TRUE'}), R(30, {InBin: 'TRUE', Push: 'FALSE', Pending: '0', Missed: 'FALSE'}),
    R(40, {InBin: 'FALSE', Bad: 'TRUE', Belt: '11.0', Pending: '1'}), R(50, {Bad: 'FALSE', Belt: '11.4', Push: 'TRUE'}), R(60, {Belt: '11.61', Push: 'FALSE', Pending: '0', Missed: 'TRUE'}), R(70, {Missed: 'FALSE'})]},
  {name: 'OEE is availability, performance and quality together', pou: 'FB_Oee', cycle_ms: 100, columns: ['Reset', 'Seconds', 'Planned', 'Runs', 'Total', 'Good', 'BestSeconds', 'Availability', 'Performance', 'Quality', 'OEE'], rows: [
    R(0, {Reset: 'TRUE', Seconds: '0.0', Planned: 'TRUE', Runs: 'TRUE', Total: '0', Good: '0', BestSeconds: '1.0', OEE: '0'}), R(100, {Reset: 'FALSE', Seconds: '80.0', Total: '60', Good: '54', Availability: '100', Performance: '75 ± 0.01', Quality: '90 ± 0.01', OEE: '67.5 ± 0.01'}),
    R(200, {Seconds: '20.0', Runs: 'FALSE', Availability: '80 ± 0.01', OEE: '54 ± 0.01'}), R(300, {Planned: 'FALSE', Availability: '80 ± 0.01'})]},
  {name: 'The cause that costs the most is found', pou: 'FB_StopBook', cycle_ms: 100, columns: ['Reset', 'Cause', 'Seconds', 'Stops', 'Worst'], rows: [
    R(0, {Reset: 'TRUE', Cause: '0', Seconds: '1.0', Stops: '0', Worst: '0'}), R(100, {Reset: 'FALSE', Cause: '4', Stops: '1', Worst: '4'}), R(200, {Cause: '2', Stops: '2', Worst: '4'}), R(300, {Stops: '2', Worst: '2'}), R(400, {Cause: '0', Stops: '2', Worst: '2'})]},
];

// The faults of a recording are set by hand: the demonstration is off, and the line is started.
const by = (...steps) => [{at_s: 0, set: {'DemoRun.Run': false}}, {at_s: 1, set: {StartCmd: true}}, {at_s: 1.5, set: {StartCmd: false}}, ...steps];
const go = at_s => [{at_s, set: {ResetTrips: true, StartCmd: true}}, {at_s: at_s + 0.5, set: {ResetTrips: false, StartCmd: false}}];
export const recordings = {
  'fillings': {trace: 'Filling', duration_s: 80, record_from_s: 60, sample_ms: 10, steps: by()},
  'caps': {trace: 'Cap', duration_s: 80, record_from_s: 60, sample_ms: 10, steps: by({at_s: 64, set: {'Scene.CrookedCap': true}}, {at_s: 65, set: {'Scene.CrookedCap': false}}, {at_s: 70.2, set: {'Scene.NoCaps': true}}, {at_s: 72.2, set: {'Scene.NoCaps': false}})},
  'nozzle-clogs': {trace: 'Weights', duration_s: 420, record_from_s: 60, sample_ms: 100, steps: by({at_s: 90, set: {'Scene.Clog': 14.0}}, {at_s: 280, set: {'Scene.Clog': 0.0}})},
  'rejected': {trace: 'Reject', duration_s: 80, record_from_s: 60, sample_ms: 10, steps: by({at_s: 60, set: {'Scene.CrookedCap': true}}, {at_s: 61, set: {'Scene.CrookedCap': false}})},
  'not-rejected': {trace: 'Reject', duration_s: 80, record_from_s: 60, sample_ms: 10, steps: by({at_s: 60, set: {'Scene.CrookedCap': true, 'Scene.PusherStuck': true}}, {at_s: 61, set: {'Scene.CrookedCap': false}})},
  'tank-steps': {trace: 'Buffer tank', duration_s: 1500, record_from_s: 260, sample_ms: 200, steps: by({at_s: 300, set: {'Flow.LevelSetpoint': 70.0}}, {at_s: 600, set: {'Flow.LevelSetpoint': 60.0}}, {at_s: 860, set: {'Flow.LevelKp': 8.0, 'Flow.LevelTi': 'T#80s'}}, {at_s: 900, set: {'Flow.LevelSetpoint': 70.0}}, {at_s: 1200, set: {'Flow.LevelSetpoint': 60.0}})},
  'order': {trace: 'Efficiency', duration_s: 3300, sample_ms: 1000, limit_s: 200, steps: by({at_s: 600, set: {'Scene.NoCases': true}}, {at_s: 780, set: {'Scene.NoCases': false}}, {at_s: 1200, set: {'Scene.NoCaps': true}}, {at_s: 1290, set: {'Scene.NoCaps': false}}, ...go(1320), {at_s: 1900, set: {'Scene.GuardOpen': true}}, {at_s: 1960, set: {'Scene.GuardOpen': false}}, ...go(1965), {at_s: 2300, set: {'Scene.NoBottles': true}}, {at_s: 2400, set: {'Scene.NoBottles': false}})},
  'demonstration': {trace: 'Line', duration_s: 600, sample_ms: 100},
};
