// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
// Detect a declaration terminator without treating strings or comments as syntax.
function hasUnionTerminator(source) {
  let commentDepth = 0;
  let quote = null;
  for (let i=0; i<source.length;) {
    if (commentDepth) {
      if (source.startsWith('(*',i)) { commentDepth++; i+=2; }
      else if (source.startsWith('*)',i)) { commentDepth--; i+=2; }
      else i++;
    } else if (quote) {
      if (source[i]==='$') i+=2;
      else if (source[i]===quote && source[i+1]===quote) i+=2;
      else if (source[i]===quote) { quote=null; i++; }
      else i++;
    } else if (source.startsWith('(*',i)) { commentDepth=1; i+=2; }
    else if (source.startsWith('//',i)) { const end=source.indexOf('\n',i); i=end<0?source.length:end+1; }
    else if (source[i] === "'" || source[i] === '"') { quote=source[i]; i++; }
    else if (/[A-Za-z_]/.test(source[i])) {
      const start=i++;
      while(i<source.length && /[A-Za-z_0-9]/.test(source[i])) i++;
      const token=source.slice(start,i).toUpperCase();
      if(token==='END_UNION') return true;
      if(['END_TYPE','END_PROGRAM','END_FUNCTION','END_FUNCTION_BLOCK'].includes(token)) return false;
    } else i++;
  }
  return false;
}
// Preserve original editor-object locations in compiler diagnostics.
export function locate(source, error) {
  const lines = source.split(/\r?\n/);
  const line = Math.max(1, Number(error.line) || 1);
  let origin = { source: 'ST source', object: null };
  let base = 0;
  for (let i = 0; i < Math.min(line, lines.length); i++) {
    const match = lines[i].match(/^\(\* @procerion-source (.*) \*\)$/);
    if (match) {
      try { origin = JSON.parse(match[1]); base = i + 1; } catch {}
    }
  }
  const code_line = lines[line-1] || '';
  const utf16Column = Math.max(1, Number(error.column)||1);
  const column = [...code_line.slice(0,utf16Column-1)].length+1;
  const inlineStruct = (/Expected datatype after ':'/i.test(error.message || '')
    || /Unexpected `STRUCT` after `:` while parsing a variable declaration/i.test(error.message || ''))
    && /^STRUCT\b/i.test([...code_line].slice(column-1).join(''));
  const union = /Undefined type 'UNION' in type alias/i.test(error.message || '')
    && /^UNION\b/i.test(code_line.slice(utf16Column-1))
    && hasUnionTerminator([code_line.slice(utf16Column-1), ...lines.slice(line)].join('\n'));
  return { ...origin, ...(union ? {
    suggestion: 'UNION needs compiler and runtime support for shared storage. Use supported DUT types for now; STRUCT fields have separate storage and are not a UNION replacement.'
  } : inlineStruct ? {
    suggestion: "Create named DUT types for the structures, then declare the variable as State : TState. Nested members should use another named type."
  } : {}), line: Math.max(1, line-base), column,
    message: union
      ? 'UNION data types are not supported by this compiler. This declaration cannot be built with the current compiler profile.'
      : inlineStruct
      ? 'Inline STRUCT declarations are not supported by this compiler. Define a named STRUCT type in a DUT and use that type in the variable declaration.'
      : error.message || 'Compiler error', code_line };
}
export function report(source, errors) {
  return errors.map(error => {
    const issue = locate(source, error);
    const suggestion = issue.suggestion || error.suggestion;
    const hint = suggestion ? 'Hint: '+suggestion+'\n' : '';
    return `${issue.source}:${issue.line}:${issue.column}: ${issue.message}\n    ${issue.code_line}\n${hint}PROCERION_DIAGNOSTIC ${JSON.stringify(issue)}`;
  }).join('\n');
}
