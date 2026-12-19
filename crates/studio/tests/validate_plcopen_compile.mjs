// Optional offline check of unmodified Beremiz-generated ST with STruC++.
// Run validate_plcopen_beremiz.py --codegen first. No source rewriting,
// controller connection, implicit downloads or native C++ compilation.
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {createHash} from 'node:crypto';
import {standardSources} from '../../../scripts/iec-standard-library.mjs';

const [compilerRoot, mode] = process.argv.slice(2);
const prefix = mode === "--dynamic-pt" ? "fbd-dynamic-pt" : mode === "--fbd-ctud-chain" ? "fbd-ctud-chain" : mode === "--fbd-ctud" ? "fbd-ctud-core" : mode === "--ctud-cascade" ? "ld-ctud-cascade" : mode === "--ctud-timers" ? "ld-ctud-timer" : mode === "--ld-timer-et" ? "ld-timer-et" : mode === "--falling-edge" ? "fbd-falling" : mode === "--time-comparisons" ? "fbd-time-comparison" : mode === "--dynamic-counters" ? "fbd-dynamic-counter" : mode === "--timer-zero-native" ? "fbd-timer-zero-native" : mode === "--scalar-mux" ? "fbd-scalar-mux" : mode === "--time-selector-st" ? "fbd-time-selector-st" : mode === "--time-selectors" ? "fbd-time-selector" : mode === "--timer-zero" ? "fbd-timer-zero" : mode === "--timer-et" ? "fbd-timer-et" : mode === "--counters" ? "plcopen-counter" : mode === "--timers" ? "plcopen-timer" : mode === "--stateful" ? "plcopen-stateful" : "plcopen";
if (!compilerRoot || (mode !== undefined && mode !== "--dynamic-pt" && mode !== "--fbd-ctud-chain" && mode !== "--fbd-ctud" && mode !== "--ctud-cascade" && mode !== "--ctud-timers" && mode !== "--falling-edge" && mode !== "--time-comparisons" && mode !== "--stateful" && mode !== "--timers" && mode !== "--counters" && mode !== "--timer-et" && mode !== "--ld-timer-et" && mode !== "--timer-zero" && mode !== "--time-selectors" && mode !== "--time-selector-st" && mode !== "--scalar-mux" && mode !== "--timer-zero-native" && mode !== "--dynamic-counters") || process.argv.length > 4) {
  throw Error('Expected one separately installed STruC++ 0.7.0 package directory');
}
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'target');
const input = path.join(root, `${prefix}-beremiz`);
const fixtures = path.join(root, `${prefix}-tests`);
const output = path.join(root, `${prefix}-compile`);
const report = JSON.parse(fs.readFileSync(path.join(input, 'report.json'), 'utf8'));
if (report.consumer !== 'Beremiz' || report.commit !== '09bc6831d0d42fafc4c10c04c3678d57f12cb95b'
    || !report.codegen || !Array.isArray(report.files)) throw Error('Run pinned Beremiz code generation first');
const names = fs.readdirSync(fixtures).filter(n => n.endsWith('.xml')).sort();
if (JSON.stringify(names) !== JSON.stringify(report.files.map(r => r.name))) throw Error('Fixture list changed');
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
for (const record of report.files) {
  if (path.basename(record.name) !== record.name || !record.name.endsWith('.xml')) throw Error('Invalid fixture filename');
  if (hash(path.join(fixtures, record.name)) !== record.input_sha256
      || hash(path.join(input, record.name)) !== record.output_sha256) throw Error(`Stale XML: ${record.name}`);
  if (record.st_sha256 && hash(path.join(input, record.name.replace(/\.xml$/, '.st'))) !== record.st_sha256) {
    throw Error(`Stale generated ST: ${record.name}`);
  }
}
const compiler = path.resolve(compilerRoot);
const {compile, getVersion} = await import(pathToFileURL(path.join(compiler, 'dist/index.js')));
if (getVersion() !== '0.7.0') throw Error('This check is verified with STruC++ 0.7.0 only');
fs.mkdirSync(output, {recursive:true});
const results = [];
for (const record of report.files.filter(r => r.st_sha256)) {
  const source = fs.readFileSync(path.join(input, record.name.replace(/\.xml$/, '.st')), 'utf8');
  const result = compile(source, {additionalSources:standardSources(compiler, source)});
  if (!Array.isArray(record.declaration_diagnostics)) throw Error('Run the current Beremiz declaration audit first');
  const compilerSuccess = result.success === true && !!result.headerCode && result.cppFiles?.length > 0;
  const success = compilerSuccess && record.declaration_diagnostics.length === 0;
  const entry = {name:record.name, st_sha256:record.st_sha256, success,
    compiler_success:compilerSuccess, declaration_diagnostics:record.declaration_diagnostics, errors:result.errors ?? []};
  results.push(entry);
  if (success) {
    const destination = path.join(output, record.name.slice(0, -4));
    fs.mkdirSync(destination, {recursive:true});
    fs.writeFileSync(path.join(destination, 'generated.hpp'), result.headerCode);
    entry.cpp_files = {'generated.hpp':hash(path.join(destination, 'generated.hpp'))};
    for (const file of result.cppFiles) {
      if (path.basename(file.name) !== file.name || !file.name.endsWith('.cpp')) throw Error('Invalid compiler output filename');
      fs.writeFileSync(path.join(destination, file.name), file.content);
      entry.cpp_files[file.name] = hash(path.join(destination, file.name));
    }
  }
}
const failed = results.filter(r => !r.success);
fs.writeFileSync(path.join(output, 'report.json'), JSON.stringify({
  consumer:report.consumer, commit:report.commit, compiler:'STruC++', version:getVersion(),
  scope:'Unmodified consumer ST to C++; no native compilation, configuration, I/O or runtime validation',
  expected_codegen_rejections:report.codegen.expected_rejections, results,
}, null, 2) + '\n');
console.log(`${results.length - failed.length}/${results.length} Beremiz ST files compiled to C++ without detected declaration defects; ${failed.length} failed.`);
for (const record of failed) console.error(`${record.name}: ${JSON.stringify({compiler:record.errors, declarations:record.declaration_diagnostics})}`);
// Retain failures as failures: no normalization or expected-error suppression.
if (failed.length) process.exitCode = 1;
