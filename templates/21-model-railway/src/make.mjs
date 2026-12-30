// Makes ModelRailway.procerion and the recordings from the sources in this folder, through the
// MCP server as an AI assistant does it:
//
//   node templates/21-model-railway/src/make.mjs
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
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'procerion-railway-'));
const project = path.join(folder, 'ModelRailway.procerion');
const {call, close} = await open(project);
const good = (what, answer) => {
  if (answer.ok === false) throw Error(`${what}: ${JSON.stringify(answer, null, 2)}`);
  console.log(what);
  return answer;
};

await call('new_project', {name: 'Model railway'});
for (const item of ['object:1:FB_Permit', 'object:1:FB_PulseCounter']) await call('remove_item', {item, force: true});
await call('add_library', {library: 'org.procerion.library.model-railway'});
const items = {
  dut: ['ST_Rail', 'ST_Track', 'ST_Order', 'ST_Train', 'ST_Lights', 'ST_Scene', 'ST_Figures'],
  gvl: ['GVL_Railway'],
  function: ['FC_TrainText'],
  function_block: ['FB_Z21_SIM', 'FB_TrackModel'],
  program: ['Layout', 'Connection', 'Dispatch'],
};
for (const [kind, names] of Object.entries(items))
  for (const name of names) await call('add_item', {kind, name, text: read(name + '.st')});
await call('write_item', {item: 'main:1', text: read('Main.st')});
for (const [name, language] of [['Service', 'sfc'], ['Ways', 'fbd'], ['Lamps', 'ladder'], ['Demo', 'sfc'], ['Limits', 'fbd']]) {
  const {declarations, ...diagram} = JSON.parse(read(name.toLowerCase() + '.json'));
  const {problems} = await call('add_item', {kind: 'program', name, language, declarations, diagram});
  if (problems?.length) throw Error(`${name}: ${problems.join('\n')}`);
}
await call('set_tasks', {tasks: [
  {name: 'Control', interval_ms: 20, priority: 1, calls: [
    {program: 'Layout', instance: 'Model'}, {program: 'Connection', instance: 'Link'}, {program: 'Service', instance: 'ServiceRun'},
    {program: 'Dispatch', instance: 'Dispatcher'}, {program: 'Ways', instance: 'Way'}, {program: 'Lamps', instance: 'Lamp'}]},
  {name: 'Supervision', interval_ms: 500, priority: 5, calls: [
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
fs.copyFileSync(project, path.join(here, '../ModelRailway.procerion'));
fs.rmSync(folder, {recursive: true});
