// Makes PowerQuality.procerion and the recordings from the sources in this folder, through the MCP
// server as an AI assistant does it:
//
//   node templates/16-power-quality/src/make.mjs
//
// It needs Studio built with --release (or PROCERION_CLI) and the tools Studio downloads for a build.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {open} from '../../../scripts/mcp-client.mjs';
import {alarms, blackBox, hmi, tests, traces, views} from './setups.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const read = file => fs.readFileSync(path.join(here, file), 'utf8').replaceAll('\r\n', '\n');
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'procerion-power-quality-'));
const project = path.join(folder, 'PowerQuality.procerion');
const {call, close} = await open(project);
const good = (what, answer) => {
  if (answer.ok === false) throw Error(`${what}: ${JSON.stringify(answer, null, 2)}`);
  console.log(what);
  return answer;
};

await call('new_project', {name: 'Power quality'});
for (const item of ['object:1:FB_Permit', 'object:1:FB_PulseCounter']) await call('remove_item', {item, force: true});
const items = {
  dut: ['ST_Plant', 'ST_Power'],
  gvl: ['GVL_Board'],
  function_block: ['FB_GridModel', 'FB_PowerMeter', 'FB_PeriodRms', 'FB_VoltageEvents', 'FB_CapacitorBank', 'FB_EnergyMeter'],
  function: ['FC_ClockText'],
  program: ['Measurement'],
};
for (const [kind, names] of Object.entries(items))
  for (const name of names) await call('add_item', {kind, name, text: read(name + '.st')});
await call('write_item', {item: 'main:1', text: read('Main.st')});
for (const [name, language] of [['Demo', 'sfc'], ['Limits', 'fbd']]) {
  const {declarations, ...diagram} = JSON.parse(read(name.toLowerCase() + '.json'));
  const {problems} = await call('add_item', {kind: 'program', name, language, declarations, diagram});
  if (problems?.length) throw Error(`${name}: ${problems.join('\n')}`);
}
await call('set_tasks', {tasks: [
  {name: 'Fast', interval_ms: 1, priority: 0, calls: [{program: 'Measurement', instance: 'Measure'}]},
  {name: 'Slow', interval_ms: 100, priority: 5, calls: [
    {program: 'Demo', instance: 'DemoRun'}, {program: 'Main', instance: 'Board'}, {program: 'Limits', instance: 'Limit'}]},
]});
for (const [setup, value] of Object.entries({alarms, visualizations: hmi, traces, scope_views: views, black_box: blackBox}))
  await call('write_setup', {setup, value});
await call('set_tests', {tests});
good('check', await call('check'));
const built = good('build', await call('build', {target: 'pc'}));
if (built.warnings.length) throw Error(built.warnings.join('\n'));
good('tests', await call('run_tests'));

// The recordings: seconds of the demonstration, at every scan where the waves matter.
const recordings = path.join(here, '../recordings');
fs.mkdirSync(recordings, {recursive: true});
for (const [name, trace, from, to, sample_ms] of [
  ['voltage-dip', 'Voltage event', 72, 74, 1],
  ['short-circuit', 'Voltage event', 121.8, 123.3, 1],
  ['motor-start', 'Motor start', 15, 18.5, 1],
  ['harmonics', 'Waves', 50, 52, 1],
  ['sequence', 'Day log', 0, 135, 100],
]) {
  const file = name + '.pscope';
  good(file, await call('simulate', {duration_s: to, record_from_s: from, trace, sample_ms, start_utc: '2026-12-29T08:00:00Z', save_as: file}));
  fs.copyFileSync(path.join(folder, 'exports', file), path.join(recordings, file));
}
await close();
fs.copyFileSync(project, path.join(here, '../PowerQuality.procerion'));
fs.rmSync(folder, {recursive: true});
