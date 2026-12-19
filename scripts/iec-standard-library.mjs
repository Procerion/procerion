// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
import {identifiers} from './st-source-scan.mjs';
// Shared standard-library selection for analysis and compilation.
// Library implementation stays in the separately installed compiler distribution.
import fs from 'node:fs';
import path from 'node:path';

export function usesStandardLibrary(source) {
  for (const name of identifiers(source)) {
    if (/^(?:SR|RS|TON|TOF|TP|CTU|CTD|CTUD|CT(?:U|D|UD)_(?:DINT|LINT|UDINT|ULINT)|R_TRIG|F_TRIG)$/i.test(name)) return true;
  }
  return false;
}

export function standardSources(root, source) {
  if (!usesStandardLibrary(source)) return [];
  const files = ['edge_detection.st', 'timer.st', 'counter.st'];
  if ([...identifiers(source)].some(name => /^(?:SR|RS)$/i.test(name))) files.push('bistable.st');
  return files.map(fileName => ({
    fileName, source: fs.readFileSync(path.join(root, 'libs/sources/iec-standard-fb', fileName), 'utf8')
  }));
}
