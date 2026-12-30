// Makes HydronicHeating.procerion and the recordings from the sources in this folder, through the
// MCP server as an AI assistant does it:
//
//   node templates/18-hydronic-heating/src/make.mjs
//
// It needs Studio built with --release (or PROCERION_CLI) and the tools Studio downloads for a build.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {open} from '../../../scripts/mcp-client.mjs';
import {alarms, blackBox, hmi, recordings, tests, traces, views} from './setups.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const read = file => fs.readFileSync(path.join(here, file), 'utf8').replaceAll('\r\n', '\n');
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'procerion-heating-'));
const project = path.join(folder, 'HydronicHeating.procerion');
const {call, close} = await open(project);
const good = (what, answer) => {
  if (answer.ok === false) throw Error(`${what}: ${JSON.stringify(answer, null, 2)}`);
  console.log(what);
  return answer;
};

await call('new_project', {name: 'Hydronic heating with a heat pump'});
for (const item of ['object:1:FB_Permit', 'object:1:FB_PulseCounter']) await call('remove_item', {item, force: true});
const items = {
  dut: ['ST_Water', 'ST_Circuit', 'ST_Commands', 'ST_Order', 'ST_Figures', 'ST_Scene'],
  gvl: ['GVL_Heating'],
  function: ['FC_HeatingCurve', 'FC_HourText', 'FC_Taps'],
  function_block: ['FB_PI', 'FB_OutdoorSensor', 'FB_DegreeMinutes', 'FB_PowerGuard', 'FB_Compressor', 'FB_TankModel', 'FB_HeatPumpModel', 'FB_CircuitModel', 'FB_RoomModel'],
  program: ['PlantModel', 'Demand'],
};
for (const [kind, names] of Object.entries(items))
  for (const name of names) await call('add_item', {kind, name, text: read(name + '.st')});
await call('write_item', {item: 'main:1', text: read('Main.st')});
for (const [name, language] of [['Circuits', 'fbd'], ['Pumps', 'ladder'], ['HeatSource', 'sfc'], ['Demo', 'sfc'], ['Limits', 'fbd']]) {
  const {declarations, ...diagram} = JSON.parse(read(name.toLowerCase() + '.json'));
  const {problems} = await call('add_item', {kind: 'program', name, language, declarations, diagram});
  if (problems?.length) throw Error(`${name}: ${problems.join('\n')}`);
}
await call('set_tasks', {tasks: [
  {name: 'Control', interval_ms: 100, priority: 1, calls: [
    {program: 'PlantModel', instance: 'Model'}, {program: 'Demand', instance: 'Need'}, {program: 'Circuits', instance: 'Loops'},
    {program: 'Pumps', instance: 'Pump'}, {program: 'HeatSource', instance: 'Source'}]},
  {name: 'Supervision', interval_ms: 1000, priority: 5, calls: [
    {program: 'Demo', instance: 'DemoRun'}, {program: 'Main', instance: 'Board'}, {program: 'Limits', instance: 'Limit'}]},
]});
for (const [setup, value] of Object.entries({alarms, visualizations: hmi, traces, scope_views: views, black_box: blackBox}))
  await call('write_setup', {setup, value});
await call('set_tests', {tests});
good('check', await call('check'));
const built = good('build', await call('build', {target: 'pc'}));
if (built.warnings.length) throw Error(built.warnings.join('\n'));
good('tests', await call('run_tests'));

const kept = path.join(here, '../recordings');
fs.mkdirSync(kept, {recursive: true});
for (const [name, given] of Object.entries(recordings)) {
  const file = name + '.pscope';
  good(file, await call('simulate', {start_utc: '2026-12-29T05:00:00Z', ...given, save_as: file}));
  fs.copyFileSync(path.join(folder, 'exports', file), path.join(kept, file));
}
await close();
fs.copyFileSync(project, path.join(here, '../HydronicHeating.procerion'));
fs.rmSync(folder, {recursive: true});
