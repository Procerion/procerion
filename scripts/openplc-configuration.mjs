// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
// Configure the current one-program lab build without rewriting its source lines.
import {identifiers} from './st-source-scan.mjs';
export function prepareSource(source, intervalMs, instanceName, taskName = 'MainTask') {
  if (!Number.isSafeInteger(intervalMs) || intervalMs < 1 || intervalMs > 60000) throw Error('Task interval must be between 1 and 60000 ms');
  if (typeof instanceName !== 'string' || instanceName.trim() !== instanceName || !/^[A-Za-z_][A-Za-z_0-9]{0,63}$/.test(instanceName)) throw Error('Invalid program instance name');
  if (typeof taskName !== 'string' || taskName.trim() !== taskName || !/^[A-Za-z_][A-Za-z_0-9]{0,63}$/.test(taskName)) throw Error('Invalid task name');
  const words = [...identifiers(source)];
  if (words.some(word => word.toUpperCase() === 'CONFIGURATION')) return source;
  const programs = [];
  for (let index = 0; index < words.length; index++) {
    if (words[index].toUpperCase() === 'PROGRAM' && words[index + 1]) programs.push(words[index + 1]);
  }
  if (programs.length !== 1) throw Error('Editor build requires exactly one PROGRAM or an explicit CONFIGURATION');
  return source + `\nCONFIGURATION Config0\nRESOURCE Res0 ON PLC\nTASK ${taskName}(INTERVAL := T#${intervalMs}ms, PRIORITY := 0);\nPROGRAM ${instanceName} WITH ${taskName} : ${programs[0]};\nEND_RESOURCE\nEND_CONFIGURATION\n`;
}
