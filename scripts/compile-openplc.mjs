// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so its licence must be
// GPL-compatible; see LICENSING.md.
import {bindGlobalLocations, withGlobals} from './gvl-locations.mjs';
import {prepareSource} from './openplc-configuration.mjs';
import {standardSources} from './iec-standard-library.mjs';
import {rewriteSourceMapped} from './st-rewrite.mjs';
// Independent bridge to a separately installed STruC++ distribution.
import fs from 'node:fs';
import { report } from './compiler-diagnostics.mjs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
const [compilerRoot, sourcePath, output, intervalText = '100', instanceName = 'MainInstance', taskName = 'MainTask'] = process.argv.slice(2);
if (!compilerRoot || !sourcePath || !output) throw Error('Expected compiler package, ST source and output directory');
const { compile, getVersion, analyze, walkAST } = await import(pathToFileURL(path.join(compilerRoot, 'dist/index.js')));
// 0.7.0 builds for OpenPLC; 0.8.1 for the Procerion runtime (Studio 0.999.176).
if (!['0.7.0', '0.8.1'].includes(getVersion())) throw Error('This bridge is verified with STruC++ 0.7.0 and 0.8.1 only');
const intervalMs = Number(intervalText);
if (!/^\d+$/.test(intervalText) || !Number.isSafeInteger(intervalMs) || intervalMs < 1 || intervalMs > 60000) throw Error('Task interval must be between 1 and 60000 ms');
// With 0.8.1 the forms STruC++ does not take are rewritten first (st-rewrite.mjs, Studio 0.999.179);
// OpenPLC builds (0.7.0) stay as they were. Lines keep their numbers.
const written = fs.readFileSync(sourcePath, 'utf8');
const rewritten = getVersion() === '0.7.0' ? { text: written, errors: [], position: (line, column) => ({ line, column }) } : rewriteSourceMapped(written);
if (rewritten.errors.length) {
  console.error('ST compilation failed.');
  console.error(report(written, rewritten.errors));
  process.exit(1);
}
const originalSource = prepareSource(rewritten.text, intervalMs, instanceName, taskName);
const prepared = bindGlobalLocations(originalSource, {analyze,walkAST}, {additionalSources:standardSources(compilerRoot,originalSource)});
const source = prepared.source;
const additionalSources = standardSources(compilerRoot, source);
const md5 = createHash('md5').update(source).update(getVersion()).update(additionalSources.map(s => s.source).join('')).digest('hex');
let result = compile(source, { debug: true, md5, additionalSources });
if (getVersion() !== '0.7.0') {
  const { generateDebugTable } = await import(pathToFileURL(path.join(compilerRoot, 'dist/backend/debug-table-gen.js')));
  result = withGlobals(result, generateDebugTable, md5);
}
if (!result.success || !result.debugTableCpp || !result.debugMap) {
  console.error('ST compilation failed.');
  // Back to the written source: lines keep their numbers, and a moved part (an SFC condition) goes
  // back to its own line.
  const back = (error) => {
    const line = Number(error?.line), column = Number(error?.column);
    return Number.isFinite(line) && Number.isFinite(column) && column > 0 ? { ...error, ...rewritten.position(line, column) } : error;
  };
  const writtenLines = written.split('\n');
  const shown = originalSource.split('\n').map((line, i) => (i < writtenLines.length ? writtenLines[i] : line)).join('\n');
  console.error(report(shown, (result.errors?.length ? result.errors : [{ message: 'Compiler produced no debug information' }]).map(prepared.remap).map(back)));
  process.exit(1);
}
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, 'generated.hpp'), result.headerCode);
for (const file of result.cppFiles) {
  if (path.basename(file.name) !== file.name || !file.name.endsWith('.cpp')) throw Error('Invalid compiler output name');
  fs.writeFileSync(path.join(output, file.name), file.content);
}
fs.writeFileSync(path.join(output, 'generated_debug.cpp'), result.debugTableCpp);
fs.writeFileSync(path.join(output, 'debug-map.json'), JSON.stringify(result.debugMap, null, 2));
// The POUs the profiler measures (runtime v0.90.0), in the order of their guards.
if (rewritten.profile?.length) fs.writeFileSync(path.join(output, 'profile.json'), JSON.stringify(rewritten.profile));
// The debugger's POUs and lines (runtime v0.91.0).
if (rewritten.debug) fs.writeFileSync(path.join(output, 'debug.json'), JSON.stringify(rewritten.debug));
fs.writeFileSync(path.join(output, 'defines.h'), `#pragma once\n#define PROGRAM_MD5 "${md5}"\n`);
fs.cpSync(path.join(compilerRoot, 'src/runtime/include'), path.join(output, 'strucpp_runtime/include'), { recursive: true });
fs.copyFileSync(path.join(compilerRoot, 'COPYING.RUNTIME'), path.join(output, 'COPYING.RUNTIME'));
for (const license of ['COPYING', 'LICENSE']) {
  if (fs.existsSync(path.join(compilerRoot, license))) fs.copyFileSync(path.join(compilerRoot, license), path.join(output, license));
}
console.log(JSON.stringify({ compiler: getVersion(), md5, files: result.cppFiles.map(f => f.name), output }, null, 2));
