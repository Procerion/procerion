// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so its licence must be
// GPL-compatible; see LICENSING.md.
// Lightweight identifier scan; this is not an ST parser or syntax validator.
// Comments (including nested comments) and quoted string contents are skipped.
export function* identifierTokens(source) {
  let index = 0;
  while (index < source.length) {
    if (source.startsWith('//', index)) {
      const end = source.indexOf('\n', index + 2);
      index = end < 0 ? source.length : end;
    } else if (source.startsWith('(*', index)) {
      let depth = 1;
      index += 2;
      while (index < source.length && depth) {
        if (source.startsWith('(*', index)) { depth++; index += 2; }
        else if (source.startsWith('*)', index)) { depth--; index += 2; }
        else index++;
      }
    } else if (source[index] === "'" || source[index] === '"') {
      const quote = source[index++];
      while (index < source.length) {
        if (source[index] === '$') { index += 2; continue; }
        if (source[index++] === quote) {
          if (source[index] === quote) { index++; continue; }
          break;
        }
      }
    } else if (/[A-Za-z_]/.test(source[index])) {
      const start = index++;
      while (index < source.length && /[A-Za-z_0-9]/.test(source[index])) index++;
      yield {text:source.slice(start, index), start, end:index};
    } else index++;
  }
}
export function* identifiers(source) {
  for (const token of identifierTokens(source)) yield token.text;
}
