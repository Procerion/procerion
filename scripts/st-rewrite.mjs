// IEC 61131-3 forms STruC++ 0.8.1 does not take, rewritten into ones it does before it sees the
// source (Studio 0.999.179). Every line keeps its number, so diagnostics point at the user's text.
//
//   /* comment */            blanked (table 3)
//   { pragma }               blanked, except {external ...}, which STruC++ uses (table 4)
//   STRING#'abc'             'abc', and WSTRING#"abc" likewise (table 6)
//   w.%X3                    w.3 (table 17)
//   y := w.%B1;              y := PROCERION_PART_B(w, 1); and %W, %D, %L likewise (table 17)
//   w.%B1 := y;              w := PROCERION_SET_B(w, 1, y);
//   CONCAT(a, b, c)          PROCERION_CONCAT(PROCERION_CONCAT(a, b), c) (table 34: CONCAT is
//                            extensible, and its result holds both strings; from 0.999.185)
//   x : BOOL R_EDGE;         x : BOOL; inside the block x reads as its rising edge (table 41)
//
// From Studio 0.999.180 (see keywords and attempts):
//   CLASS ... END_CLASS      FUNCTION_BLOCK ... END_FUNCTION_BLOCK (table 48)
//   FUNCTION F               FUNCTION F : BOOL, a function without result (table 19)
//   SUPER.M(), SUPER()       SUPER^.M(), SUPER^() (table 54)
//   LTIME, LT#, LDATE, LD#, LTOD, LDT   TIME, T#, DATE, D#, TOD, DT (tables 8–10)
//   a ?= b;                  a := PROCERION_ATTEMPT(a, b); (table 53)
//
// From Studio 0.999.185:
//   c : CHAR, w : WCHAR      c : STRING[1], w : WSTRING[1] (tables 10 and 27): a character is a
//                            string of one, the character 0 an empty one; CHAR#'A' is 'A'
//
// From Studio 0.999.184 (see divisions):
//   a / b, a MOD b           PROCERION_DIV(a, b), PROCERION_MOD(a, b) in bodies, so an integer
//   DIV(a, b), MOD(a, b)     division by zero stops the program instead of the runtime, and MOD
//                            by zero gives 0 (tables 29 and 69). A divisor that is a number other
//                            than 0 is left as it is.
//
// From Studio 0.999.186 (see namespaces):
//   NAMESPACE Lib ... END_NAMESPACE, USING Lib;   blanked; an element F declared in the namespace
//                            is renamed Lib__F, and so are Lib.F and the plain F where the
//                            namespace or a USING reaches (tables 64–66 of 2013, 67–69 of 2025)
//
// From Studio 0.999.190 (see relativeStructs):
//   TYPE C : STRUCT head AT %B0 : INT; flag AT %X2.0 : BOOL; END_STRUCT; END_TYPE and
//   com AT %IB100 : C;       the members' AT goes, and the program copies each member to and
//                            from a located variable at the variable's address plus its own
//                            (table 11 of 2013)
//
// From Studio 0.999.189 (see charts):
//   INITIAL_STEP S1 : A1(N); END_STEP, STEP, TRANSITION FROM S1 TO S2 := c; END_TRANSITION,
//   ACTION A1 : … END_ACTION   SFC in text (tables 54–61 of 2013) becomes ST as Studio compiles a
//                            graphical chart: S1_X, S1_T, action activity, transitions in order
//
// From Studio 0.999.188:
//   u : USTRING, USTRING#'x' u : STRING, 'x': the bytes are the UTF-8 of the source (table 10 of
//                            2025); USTRING_TO_INT and the like become STRING_TO_INT, and the
//                            conversions to and from WSTRING and STRING are in procerion_std.hpp
//
// From Studio 0.999.187 (see configurations):
//   x AT %I* : BOOL;         with VAR_CONFIG Res0.Main.x AT %IX0.0 : BOOL; END_VAR: the address
//                            goes into the declaration, or for a member of a function block
//                            instance into a variable of the program copied to and from it
//                            (tables 16 and 63); VAR_CONFIG ... := value sets an initial value,
//                            VAR_ACCESS is taken and blanked
//
// From Studio 0.999.246 (see unions):
//   TYPE U : UNION a : DWORD; r : REAL; END_UNION; END_TYPE   a STRUCT with one byte array all
//                            members share; v.r reads as PROCERION_UNION_REAL(v.ProcerionUnion, 0)
//                            and v.r := e; writes through PROCERION_UNION_PUT_REAL
//
// Used by compile-openplc.mjs (STruC++ 0.8.1 only, so OpenPLC builds stay as they were),
// st-language-service.mjs and iec-probes.mjs.
//
// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs in the same Node process as the STruC++ compiler (GPL-3.0); see LICENSING.md.

const CODE = 0, COMMENT = 1, STRING = 2;

// The kind of every character, and the source with /* */ comments and pragmas blanked.
function scan(source) {
  const out = source.split('');
  const kinds = new Uint8Array(source.length);
  const blank = (from, to) => {
    for (let i = from; i < to; i++) {
      if (out[i] !== '\n' && out[i] !== '\r') out[i] = ' ';
      kinds[i] = COMMENT;
    }
  };
  let i = 0;
  while (i < source.length) {
    const start = i;
    if (source.startsWith('//', i)) {
      const end = source.indexOf('\n', i);
      i = end < 0 ? source.length : end;
      kinds.fill(COMMENT, start, i);
    } else if (source.startsWith('(*', i)) {
      let depth = 1;
      i += 2;
      while (i < source.length && depth) {
        if (source.startsWith('(*', i)) { depth++; i += 2; }
        else if (source.startsWith('*)', i)) { depth--; i += 2; }
        else i++;
      }
      kinds.fill(COMMENT, start, i);
    } else if (source.startsWith('/*', i)) {
      const end = source.indexOf('*/', i + 2);
      i = end < 0 ? source.length : end + 2;
      blank(start, i);
    } else if (source[i] === '{') {
      let depth = 0;
      while (i < source.length) {
        if (source[i] === "'" || source[i] === '"') {
          const quote = source[i++];
          while (i < source.length && source[i] !== quote) i++;
        } else if (source[i] === '{') depth++;
        else if (source[i] === '}' && --depth === 0) { i++; break; }
        i++;
      }
      if (/^\{\s*external\b/i.test(source.slice(start, start + 40))) kinds.fill(COMMENT, start, i);
      else blank(start, i);
    } else if (source[i] === "'" || source[i] === '"') {
      const quote = source[i++];
      while (i < source.length) {
        if (source[i] === '$') { i += 2; continue; }
        if (source[i++] === quote) break;
      }
      kinds.fill(STRING, start, i);
    } else i++;
  }
  return { text: out.join(''), kinds };
}

// Identifier tokens in code: {text, start, end}.
function words(text, kinds) {
  const list = [];
  for (let i = 0; i < text.length;) {
    if (kinds[i] === CODE && /[A-Za-z_]/.test(text[i]) && (i === 0 || !/[A-Za-z_0-9]/.test(text[i - 1]))) {
      const start = i++;
      while (i < text.length && /[A-Za-z_0-9]/.test(text[i])) i++;
      list.push({ text: text.slice(start, i), upper: text.slice(start, i).toUpperCase(), start, end: i });
    } else i++;
  }
  return list;
}

const nextCode = (text, kinds, from) => {
  let i = from;
  while (i < text.length && (kinds[i] !== CODE || /\s/.test(text[i]))) i++;
  return i;
};
const previousCode = (text, kinds, from) => {
  let i = from - 1;
  while (i >= 0 && (kinds[i] !== CODE || /\s/.test(text[i]))) i--;
  return i;
};

// STRING#'x' and WSTRING#"x": the prefix goes.
function typedStrings(text, kinds) {
  let result = text;
  for (const word of words(text, kinds).reverse()) {
    if (/^([WU]?STRING|W?CHAR)$/.test(word.upper) && text[word.end] === '#' && kinds[word.end + 1] === STRING) {
      result = result.slice(0, word.start) + result.slice(word.end + 1);
    }
  }
  return result;
}

// w.%X3 becomes w.3.
function partialBits(text, kinds) {
  let result = '';
  for (let i = 0; i < text.length; i++) {
    if (kinds[i] === CODE && text[i] === '.' && text[i + 1] === '%' && /[Xx]/.test(text[i + 2] ?? '') && /[0-9]/.test(text[i + 3] ?? '')) {
      result += '.';
      i += 2;
    } else result += text[i];
  }
  return result;
}

// w.%B1, w.%W0, w.%D0, w.%L0 (byte, word, double word, long word n of the variable): a read
// becomes PROCERION_PART_B(w, 1); `w.%B1 := x;` becomes `w := PROCERION_SET_B(w, 1, x);`
// (templates in procerion_std.hpp, Procerion runtime v0.36.0). The variable is a name, a path
// with dots or an array element.
function partialParts(text) {
  for (;;) {
    const { kinds } = scan(text);
    let found = null;
    for (let i = text.length - 1; i >= 0; i--) {
      if (kinds[i] === CODE && text[i] === '.' && text[i + 1] === '%' && /[BWDLbwdl]/.test(text[i + 2] ?? '') && /[0-9]/.test(text[i + 3] ?? '')) {
        found = i;
        break;
      }
    }
    if (found === null) return text;
    const dot = found;
    let end = dot + 3;
    while (/[0-9]/.test(text[end] ?? '')) end++;
    const size = text[dot + 2].toUpperCase();
    const index = text.slice(dot + 3, end);
    // The variable: back over names, dots and balanced [ ].
    let start = dot;
    for (let depth = 0; start > 0;) {
      const c = text[start - 1];
      if (c === ']') depth++;
      else if (c === '[') { if (depth === 0) break; depth--; }
      else if (depth === 0 && !/[A-Za-z0-9_.]/.test(c)) break;
      start--;
    }
    const path = text.slice(start, dot);
    if (!/^[A-Za-z_]/.test(path)) return text;
    const next = nextCode(text, kinds, end);
    if (text.startsWith(':=', next)) {
      let stop = next + 2, depth = 0;
      for (; stop < text.length; stop++) {
        if (kinds[stop] !== CODE) continue;
        if ('([' .includes(text[stop])) depth++;
        else if (')]'.includes(text[stop])) depth--;
        else if (text[stop] === ';' && depth === 0) break;
      }
      const value = text.slice(next + 2, stop).trim();
      text = text.slice(0, start) + `${path} := PROCERION_SET_${size}(${path}, ${index}, ${value})` + text.slice(stop);
    } else {
      text = text.slice(0, start) + `PROCERION_PART_${size}(${path}, ${index})` + text.slice(end);
    }
  }
}

// The arguments of a call whose '(' is at `open`: [{from, to}], and the index of ')'.
function argumentsAt(text, kinds, open) {
  const list = [];
  let depth = 0, from = open + 1;
  for (let i = open; i < text.length; i++) {
    if (kinds[i] !== CODE) continue;
    if (text[i] === '(' || text[i] === '[') depth++;
    else if (text[i] === ')' || text[i] === ']') {
      if (--depth === 0) { list.push({ from, to: i }); return { list, close: i }; }
    } else if (text[i] === ',' && depth === 1) { list.push({ from, to: i }); from = i + 1; }
  }
  return null;
}

// CONCAT becomes PROCERION_CONCAT, whose result holds both strings, and with more than two
// arguments nested calls, innermost first. `shifts` gets where the name grew, as in divisions().
function concat(text, shifts = []) {
  for (;;) {
    const { kinds } = scan(text);
    let changed = false;
    for (const word of words(text, kinds).reverse()) {
      if (word.upper !== 'CONCAT' || text[previousCode(text, kinds, word.start)] === '.') continue;
      const open = nextCode(text, kinds, word.end);
      if (text[open] !== '(') continue;
      const call = argumentsAt(text, kinds, open);
      if (!call || call.list.length < 2) continue;
      const parts = call.list.map(({ from, to }) => text.slice(from, to));
      if (parts.some((part) => /:=|=>/.test(part))) continue;
      const name = 'PROCERION_CONCAT';
      let nested = `${name}(${parts[0]},${parts[1]})`;
      for (const part of parts.slice(2)) nested = `${name}(${nested},${part})`;
      const at = (index) => ({
        line: text.slice(0, index).split('\n').length,
        column: index - (text.lastIndexOf('\n', index - 1) + 1),
      });
      const removed = call.list[0].from - word.start, added = nested.indexOf(parts[0]);
      shifts.push({ ...at(word.start), removed, added });
      // With more than two arguments the closing parentheses grow too.
      const tail = nested.length - (call.close + 1 - word.start) - (added - removed);
      if (tail) shifts.push({ ...at(call.close), removed: 1, added: 1 + tail });
      text = text.slice(0, word.start) + nested + text.slice(call.close + 1);
      changed = true;
      break;
    }
    if (!changed) return text;
  }
}

// R_EDGE / F_EDGE on BOOL inputs of a function block. The input keeps its name for the callers;
// inside the block (body and methods) a read of it is a hidden variable set at the start of the
// body, so the edge is the change since the last call of the block.
function edges(text) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  const edits = [];
  for (let b = 0; b < list.length; b++) {
    if (list[b].upper !== 'FUNCTION_BLOCK') continue;
    const end = list.findIndex((w, k) => k > b && w.upper === 'END_FUNCTION_BLOCK');
    if (end < 0) break;
    const inputs = [];
    let section = null, sectionStart = 0, nesting = 0, declarations = -1, body = -1;
    const declared = new Set();
    for (let k = b + 1; k < end; k++) {
      const w = list[k];
      if (/^VAR(_INPUT|_OUTPUT|_IN_OUT|_TEMP|_EXTERNAL|_STAT|_INST)?$/.test(w.upper)) { section = w.upper; sectionStart = w.end; continue; }
      if (w.upper === 'END_VAR') {
        if (nesting === 0) { declarations = Math.max(declarations, k); body = Math.max(body, k); }
        section = null;
        continue;
      }
      if (w.upper === 'METHOD' || w.upper === 'PROPERTY') nesting++;
      if (w.upper === 'END_METHOD' || w.upper === 'END_PROPERTY') { nesting--; body = Math.max(body, k); }
      if (section && (w.upper === 'R_EDGE' || w.upper === 'F_EDGE') && section === 'VAR_INPUT' && nesting === 0) {
        // This declaration: from the previous ';' (or the section keyword) to the edge word.
        let from = w.start - 1;
        while (from >= sectionStart && !(kinds[from] === CODE && text[from] === ';')) from--;
        const code = [...text.slice(from + 1, w.start)].map((c, n) => (kinds[from + 1 + n] === CODE ? c : ' ')).join('');
        const match = /^\s*([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*)\s*:\s*BOOL\s*$/i.exec(code);
        if (!match) continue;
        for (const name of match[1].split(',').map((n) => n.trim())) {
          inputs.push({ name, upper: name.toUpperCase(), rising: w.upper === 'R_EDGE' });
        }
        edits.push({ from: w.start, to: w.end, text: '' });
      }
      if (section) declared.add(k);
    }
    if (!inputs.length || declarations < 0) continue;
    const hidden = (input) => `ProcerionEdge_${input.name}`;
    const previous = (input) => `ProcerionEdgeOld_${input.name}`;
    const vars = ' VAR ' + inputs.map((input) => `${hidden(input)} : BOOL; ${previous(input)} : BOOL;`).join(' ') + ' END_VAR';
    const start = ' ' + inputs.map((input) => input.rising
      ? `${hidden(input)} := ${input.name} AND NOT ${previous(input)}; ${previous(input)} := ${input.name};`
      : `${hidden(input)} := NOT ${input.name} AND ${previous(input)}; ${previous(input)} := ${input.name};`).join(' ');
    edits.push({ from: list[declarations].end, to: list[declarations].end, text: vars });
    edits.push({ from: list[body].end, to: list[body].end, text: start, after: true });
    for (let k = b + 1; k < end; k++) {
      if (declared.has(k)) continue;
      const input = inputs.find((i) => i.upper === list[k].upper);
      if (!input) continue;
      if (text[previousCode(text, kinds, list[k].start)] === '.') continue;
      const next = nextCode(text, kinds, list[k].end);
      if (text.startsWith(':=', next) || text.startsWith('=>', next)) continue;
      edits.push({ from: list[k].start, to: list[k].end, text: hidden(input) });
    }
  }
  edits.sort((x, y) => y.from - x.from || (x.after ? -1 : 1) - (y.after ? -1 : 1));
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// Long time types: the type and literal prefix of the short one (same storage in STruC++).
const LONG_TYPES = new Map([
  ['LTIME', 'TIME'], ['LDATE', 'DATE'], ['LTOD', 'TOD'], ['LTIME_OF_DAY', 'TIME_OF_DAY'],
  ['LDT', 'DT'], ['LDATE_AND_TIME', 'DATE_AND_TIME'],
]);
const LONG_PREFIXES = new Map([['LT', 'T'], ['LD', 'D']]);

// Where a declaration may start: at the start of the source or after the end of another one.
function declarationStart(text, kinds, list, k) {
  const before = previousCode(text, kinds, list[k].start);
  if (before < 0) return true;
  const previous = list[k - 1];
  return (previous && previous.end === before + 1 && /^END_/.test(previous.upper)) || text[before] === ';';
}

// Namespaces (2013 tables 64–66, 2025 tables 67–69). STruC++ has none, so the elements of a
// namespace get flat names: F in NAMESPACE Lib becomes Lib__F (two underscores, which an IEC
// identifier cannot have, so it never meets a name of the user's), A.B.F becomes A__B__F.
// `NAMESPACE [INTERNAL] A.B`, `END_NAMESPACE` and `USING A, B.C;` are blanked. A reference
// becomes the flat name when it is
//   - qualified: Lib.F, or B.F inside NAMESPACE A for A.B.F (the longest path that names an
//     element; what follows stays, so Lib.Color#Red and Lib.Point.x work);
//   - plain, F, inside the namespace that declares it or one nested in it, nearest first, or
//     where a USING of the namespace reaches: the POU it stands in, else the rest of the
//     namespace, else the rest of the file.
// Elements are the POUs (FUNCTION, FUNCTION_BLOCK, CLASS, INTERFACE, PROGRAM) and the types of
// TYPE blocks in a namespace. `shifts` gets where names grew, as in divisions().
const POU_ENDS = new Map([['FUNCTION', 'END_FUNCTION'], ['FUNCTION_BLOCK', 'END_FUNCTION_BLOCK'], ['CLASS', 'END_CLASS'], ['INTERFACE', 'END_INTERFACE'], ['PROGRAM', 'END_PROGRAM']]);
const POU_MODIFIERS = /^(ABSTRACT|FINAL|PUBLIC|INTERNAL|PRIVATE|PROTECTED)$/;

function namespaces(text, shifts = []) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  if (!list.some((w) => w.upper === 'NAMESPACE' || w.upper === 'USING')) return text;
  const edits = [];
  const blank = (from, to) => edits.push({ from, to, text: text.slice(from, to).replace(/[^\r\n]/g, ' ') });
  const dotted = (k) => text[previousCode(text, kinds, list[k].start)] === '.';
  // The words k, k+1, … joined by dots: the index of the last one.
  const chainEnd = (k) => {
    let j = k;
    while (list[j + 1]) {
      const dot = nextCode(text, kinds, list[j].end);
      if (text[dot] !== '.' || nextCode(text, kinds, dot + 1) !== list[j + 1].start) break;
      j++;
    }
    return j;
  };
  const elements = new Map(); // 'LIB.F' → 'Lib__F'
  const names = new Set(); // word indexes of declarations
  const spaces = []; // {path, names, start, end}
  const usings = []; // {paths, from, owner}
  const stack = [];
  let pou = null;
  const declare = (k) => {
    const space = stack[stack.length - 1];
    const key = [...space.path, list[k].upper].join('.');
    const flat = [...space.names, list[k].text].join('__');
    elements.set(key, flat);
    names.add(k);
    edits.push({ from: list[k].start, to: list[k].end, text: flat });
  };
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    if (dotted(k)) continue;
    if (w.upper === 'NAMESPACE' && !pou) {
      let j = k + 1;
      if (list[j]?.upper === 'INTERNAL') j++;
      if (!list[j]) break;
      const last = chainEnd(j);
      const parts = list.slice(j, last + 1);
      const outer = stack[stack.length - 1] ?? { path: [], names: [] };
      const space = { path: [...outer.path, ...parts.map((p) => p.upper)], names: [...outer.names, ...parts.map((p) => p.text)], start: w.start, end: text.length };
      stack.push(space);
      spaces.push(space);
      blank(w.start, list[last].end);
      k = last;
    } else if (w.upper === 'END_NAMESPACE' && !pou && stack.length) {
      const semicolon = nextCode(text, kinds, w.end);
      const end = text[semicolon] === ';' ? semicolon + 1 : w.end;
      stack.pop().end = end;
      blank(w.start, end);
    } else if (w.upper === 'USING') {
      let semicolon = w.end;
      while (semicolon < text.length && !(kinds[semicolon] === CODE && text[semicolon] === ';')) semicolon++;
      const paths = text.slice(w.end, semicolon).split(',').map((p) => p.replace(/\s+/g, '').toUpperCase()).filter(Boolean).map((p) => p.split('.'));
      usings.push({ paths, from: w.start, owner: pou ?? stack[stack.length - 1] ?? null });
      blank(w.start, Math.min(semicolon + 1, text.length));
      while (list[k + 1] && list[k + 1].start < semicolon) k++;
    } else if (!pou && POU_ENDS.has(w.upper)) {
      let j = k + 1;
      while (list[j] && POU_MODIFIERS.test(list[j].upper)) j++;
      pou = { end: POU_ENDS.get(w.upper), start: w.start, stop: text.length };
      if (stack.length && list[j]) declare(j);
      k = j;
    } else if (pou && w.upper === pou.end) {
      pou.stop = w.end;
      pou = null;
    } else if (!pou && w.upper === 'TYPE' && stack.length) {
      let depth = 0, j = k + 1;
      for (; list[j] && list[j].upper !== 'END_TYPE'; j++) {
        if (list[j].upper === 'STRUCT') depth++;
        else if (list[j].upper === 'END_STRUCT') depth--;
        else if (depth === 0 && !dotted(j)) {
          const before = previousCode(text, kinds, list[j].start);
          const after = nextCode(text, kinds, list[j].end);
          if ((text[before] === ';' || before === list[j - 1].end - 1) && text[after] === ':' && text[after + 1] !== '=') declare(j);
        }
      }
      k = j;
    }
  }
  if (!elements.size) {
    edits.sort((x, y) => y.from - x.from);
    for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
    return text;
  }
  const scopeOf = (using) => {
    if (!using.owner) return [using.from, text.length];
    if ('stop' in using.owner) return [using.owner.start, using.owner.stop];
    return [using.from, using.owner.end];
  };
  const blanked = (at) => edits.some((e) => e.from <= at && at < e.to);
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    if (names.has(k) || dotted(k) || blanked(w.start)) continue;
    if (/^(METHOD|PROPERTY)$/.test(list[k - 1]?.upper ?? '')) continue;
    const last = chainEnd(k);
    const enclosing = spaces.filter((space) => space.start <= w.start && w.start < space.end).sort((a, b) => b.path.length - a.path.length).map((space) => space.path);
    enclosing.push([]);
    const reached = usings.filter((using) => { const [from, to] = scopeOf(using); return from <= w.start && w.start < to; }).flatMap((using) => using.paths);
    let found = null;
    for (let end = last; end >= k && !found; end--) {
      const path = list.slice(k, end + 1).map((p) => p.upper);
      const after = nextCode(text, kinds, list[end].end);
      if (end === k && text[after] === ':' && text[after + 1] !== '=') break;
      for (const base of [...enclosing, ...reached]) {
        const flat = elements.get([...base, ...path].join('.'));
        if (flat) { found = { end, flat }; break; }
      }
    }
    if (!found) { k = last; continue; }
    edits.push({ from: w.start, to: list[found.end].end, text: found.flat });
    k = found.end;
  }
  edits.sort((x, y) => y.from - x.from);
  for (const edit of edits) {
    if (edit.text.length !== edit.to - edit.from) {
      const lineStart = text.lastIndexOf('\n', edit.from - 1) + 1;
      shifts.push({ line: text.slice(0, edit.from).split('\n').length, column: edit.from - lineStart, removed: edit.to - edit.from, added: edit.text.length });
    }
  }
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// SFC in text (tables 54–61 of 2013): STEP, INITIAL_STEP, TRANSITION and ACTION in the body of a
// PROGRAM or FUNCTION_BLOCK that has an INITIAL_STEP. STruC++ has no SFC, so the chart becomes
// ST the way Studio compiles a graphical chart (sfc.rs): per step S the variables S_X, S_T (and
// S.X, S.T read as them), a step timer; per action the activity Q from its associations
//   N (or none), S, R, P (P1), P0, L, D, SD, DS, SL with a time where it takes one
// and per transition a condition and a firing flag, in priority order (PRIORITY := n, lowest
// first, else as written; a step left by an earlier transition is not left again). An ACTION
// body stays where it is written, as IF its activity (or once more after it ends, the final
// scan) THEN … END_IF; A.Q reads its activity. An association with a name that is not an ACTION
// of the block drives that BOOL variable. A transition condition stays in place too, so
// diagnostics point at the user's lines; the rest is added on the line of the last END_VAR and
// before END_PROGRAM / END_FUNCTION_BLOCK. `errors` and `shifts` as in configurations().
const SFC = 'ProcerionSfc';
function charts(text, errors = [], shifts = [], moves = []) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  if (!list.some((w) => w.upper === 'INITIAL_STEP')) return text;
  const code = (from, to) => [...text.slice(from, to)].map((c, n) => (kinds[from + n] === CODE ? c : ' ')).join('');
  const where = (at) => {
    const lineStart = text.lastIndexOf('\n', at - 1) + 1;
    return { line: text.slice(0, at).split('\n').length, column: at - lineStart + 1 };
  };
  const fail = (at, message) => errors.push({ ...where(at), message });
  const edits = [];
  const blank = (from, to) => edits.push({ from, to, text: text.slice(from, to).replace(/[^\r\n]/g, ' ') });
  const startsElement = (k) => {
    const before = previousCode(text, kinds, list[k].start);
    if (before < 0) return true;
    const previous = list[k - 1];
    return text[before] === ';' || (previous && previous.end === before + 1 && /^END_/.test(previous.upper));
  };
  for (let b = 0; b < list.length; b++) {
    if (list[b].upper !== 'PROGRAM' && list[b].upper !== 'FUNCTION_BLOCK') continue;
    const endWord = 'END_' + list[b].upper;
    const end = list.findIndex((w, n) => n > b && w.upper === endWord);
    if (end < 0) break;
    const first = list.findIndex((w, n) => n > b && n < end && w.upper === 'INITIAL_STEP');
    if (first < 0) { b = end; continue; }
    let lastVar = -1, nesting = 0;
    for (let n = b + 1; n < first; n++) {
      const u = list[n].upper;
      if (u === 'METHOD' || u === 'PROPERTY') nesting++;
      else if (u === 'END_METHOD' || u === 'END_PROPERTY') nesting--;
      else if (u === 'END_VAR' && nesting === 0) lastVar = list[n].end;
    }
    const steps = []; // {name, upper, initial, at, associations: [{action, qualifier, time, at}]}
    const transitions = []; // {from: [], to: [], priority, index, at}
    const actions = new Map(); // 'UPPER' → name (declared ACTION)
    const bodies = []; // {name, from, to (header), close: [from, to] of END_ACTION}
    const elementStart = [];
    for (let k = first; k < end; k++) {
      const w = list[k];
      if (!/^(INITIAL_STEP|STEP|TRANSITION|ACTION)$/.test(w.upper) || !startsElement(k)) continue;
      const closeWord = w.upper === 'INITIAL_STEP' ? 'END_STEP' : 'END_' + w.upper;
      const close = list.findIndex((x, n) => n > k && n < end && x.upper === closeWord);
      if (close < 0) { fail(w.start, `${w.text} without ${closeWord}`); break; }
      elementStart.push(w.start);
      if (w.upper === 'INITIAL_STEP' || w.upper === 'STEP') {
        const name = list[k + 1];
        const colon = nextCode(text, kinds, name?.end ?? w.end);
        if (!name || text[colon] !== ':') { fail(w.start, `Expected ${w.text} Name : … END_STEP`); k = close; continue; }
        const step = { name: name.text, upper: name.upper, initial: w.upper === 'INITIAL_STEP', at: w.start, associations: [] };
        const body = code(colon + 1, list[close].start);
        let offset = colon + 1;
        for (const part of body.split(';')) {
          const at = offset + part.search(/\S|$/);
          offset += part.length + 1;
          if (!part.trim()) continue;
          const match = /^\s*([A-Za-z_]\w*)\s*(?:\(\s*([A-Za-z_]\w*)\s*(?:,\s*([^,)]+?))?\s*\))?\s*$/.exec(part);
          if (!match) { fail(at, 'Expected an action association: Action(N); or Action(L, T#5s);'); continue; }
          const qualifier = (match[2] ?? 'N').toUpperCase();
          const timed = /^(L|D|SD|DS|SL)$/.test(qualifier);
          if (!/^(N|S|R|P|P1|P0|L|D|SD|DS|SL)$/.test(qualifier)) { fail(at, `Unknown action qualifier ${match[2]}`); continue; }
          if (timed !== Boolean(match[3])) {
            fail(at, timed ? `The qualifier ${qualifier} needs a time: ${match[1]}(${qualifier}, T#5s)` : `Indicator variables are not supported: ${match[1]}(${qualifier})`);
            continue;
          }
          step.associations.push({ action: match[1], upper: match[1].toUpperCase(), qualifier: qualifier === 'P' ? 'P1' : qualifier, time: match[3]?.trim(), at });
        }
        if (steps.some((s) => s.upper === step.upper)) fail(w.start, `The step ${step.name} is declared twice`);
        steps.push(step);
        blank(w.start, list[close].end);
      } else if (w.upper === 'TRANSITION') {
        const header = code(w.end, list[close].start);
        const match = /^\s*(?:[A-Za-z_]\w*\s*)?(?:\(\s*PRIORITY\s*:=\s*(\d+)\s*\)\s*)?FROM\s+(\(\s*[\w\s,]+\)|[A-Za-z_]\w*)\s*TO\s+(\(\s*[\w\s,]+\)|[A-Za-z_]\w*)\s*(:=|:)/i.exec(header);
        if (!match) { fail(w.start, 'Expected TRANSITION FROM Step TO Step := condition; END_TRANSITION'); k = close; continue; }
        if (match[4] === ':') { fail(w.start, 'Write the transition condition as := condition;'); k = close; continue; }
        const names = (s) => s.replace(/[()]/g, '').split(',').map((n) => n.trim()).filter(Boolean);
        const index = transitions.length + 1;
        // The condition, up to its ';', moves to the end of the block with where each of its
        // characters came from (comments and line breaks become spaces).
        const headerEnd = w.end + match[0].length;
        let stop = list[close].start;
        while (stop > headerEnd && !(kinds[stop - 1] === CODE && text[stop - 1] === ';')) stop--;
        if (stop === headerEnd) { fail(w.start, 'The transition condition must end with ;'); k = close; continue; }
        let condition = '';
        const origins = [];
        for (let i = headerEnd; i < stop - 1; i++) {
          condition += kinds[i] === COMMENT || text[i] === '\n' || text[i] === '\r' ? ' ' : text[i];
          origins.push(i);
        }
        if (!condition.trim()) { fail(w.start, 'The transition has no condition'); k = close; continue; }
        transitions.push({ from: names(match[2]), to: names(match[3]), priority: match[1] === undefined ? null : Number(match[1]), index, at: w.start, condition, origins });
        blank(w.start, list[close].end);
      } else {
        const name = list[k + 1];
        const colon = nextCode(text, kinds, name?.end ?? w.end);
        if (!name || text[colon] !== ':') { fail(w.start, 'Expected ACTION Name : statements END_ACTION'); k = close; continue; }
        actions.set(name.upper, name.text);
        bodies.push({ name: name.text, from: w.start, to: colon + 1, close: [list[close].start, list[close].end] });
      }
      k = close;
    }
    if (!steps.length) { b = end; continue; }
    const byName = new Map(steps.map((s) => [s.upper, s]));
    for (const t of transitions) {
      for (const n of [...t.from, ...t.to]) if (!byName.has(n.toUpperCase())) fail(t.at, `The transition names a step that does not exist: ${n}`);
      t.from = t.from.map((n) => byName.get(n.toUpperCase())?.name ?? n);
      t.to = t.to.map((n) => byName.get(n.toUpperCase())?.name ?? n);
    }
    for (const body of bodies) {
      edits.push({ from: body.from, to: body.to, text: `IF ${SFC}Q_${body.name} OR ${SFC}Qp_${body.name} THEN` });
      edits.push({ from: body.close[0], to: body.close[1], text: 'END_IF;' });
    }
    // Step.X, Step.T and Action.Q in the block, and in the moved conditions.
    const member = (name, part) => {
      const upper = name.toUpperCase(), field = part.toUpperCase();
      if (byName.has(upper) && (field === 'X' || field === 'T')) return `${byName.get(upper).name}_${field}`;
      if (actions.has(upper) && field === 'Q') return `${SFC}Q_${actions.get(upper)}`;
      return null;
    };
    for (const t of transitions) {
      let condition = '';
      const origins = [];
      let last = 0;
      for (const m of t.condition.matchAll(/(?<![\w.])([A-Za-z_]\w*)\s*\.\s*([A-Za-z_]\w*)(?!\w)/g)) {
        const renamed = member(m[1], m[2]);
        if (!renamed) continue;
        condition += t.condition.slice(last, m.index);
        origins.push(...t.origins.slice(last, m.index));
        condition += renamed;
        origins.push(...Array(renamed.length).fill(t.origins[m.index]));
        last = m.index + m[0].length;
      }
      t.condition = condition + t.condition.slice(last);
      t.origins = [...origins, ...t.origins.slice(last)];
    }
    const moved = (at) => transitions.some((t) => t.at <= at && at <= t.origins[t.origins.length - 1]);
    for (let k = b + 1; k < end; k++) {
      const w = list[k];
      if (moved(w.start)) continue;
      if (text[previousCode(text, kinds, w.start)] === '.') continue;
      const dot = nextCode(text, kinds, w.end);
      const next = list[k + 1];
      if (text[dot] !== '.' || !next || nextCode(text, kinds, dot + 1) !== next.start) continue;
      const renamed = member(w.text, next.text);
      if (renamed) edits.push({ from: w.start, to: next.end, text: renamed });
    }
    // Every action named in an association, declared or a BOOL variable.
    const used = new Map();
    for (const step of steps) for (const a of step.associations) if (!used.has(a.upper)) used.set(a.upper, actions.get(a.upper) ?? a.action);
    for (const [upper, name] of actions) if (!used.has(upper)) used.set(upper, name);
    const vars = [];
    for (const s of steps) vars.push(`${s.name}_X : BOOL${s.initial ? ' := TRUE' : ''};`, `${s.name}_Xp : BOOL;`, `${s.name}_T : TIME;`, `${SFC}Timer_${s.name} : TON;`);
    for (const t of transitions) vars.push(`${SFC}Fire${t.index} : BOOL;`);
    for (const [upper, name] of used) {
      vars.push(`${SFC}Q_${name} : BOOL;`, `${SFC}S_${name} : BOOL;`);
      if (actions.has(upper)) vars.push(`${SFC}Qp_${name} : BOOL;`);
    }
    const start = [];
    for (const s of steps) start.push(`${SFC}Timer_${s.name}(IN := ${s.name}_X, PT := T#24d); ${s.name}_T := ${SFC}Timer_${s.name}.ET;`);
    const terms = new Map([...used.keys()].map((u) => [u, []]));
    const runs = new Map([...used.keys()].map((u) => [u, []]));
    const resets = [];
    let timer = 0;
    for (const s of steps) {
      const x = `${s.name}_X`, entry = `(${s.name}_X AND NOT ${s.name}_Xp)`;
      for (const a of s.associations) {
        const flag = `${SFC}S_${used.get(a.upper)}`;
        switch (a.qualifier) {
          case 'N': terms.get(a.upper).push(x); break;
          case 'P1': terms.get(a.upper).push(entry); break;
          case 'P0': terms.get(a.upper).push(`(NOT ${s.name}_X AND ${s.name}_Xp)`); break;
          case 'L': terms.get(a.upper).push(`(${x} AND ${s.name}_T < ${a.time})`); break;
          case 'D': terms.get(a.upper).push(`(${x} AND ${s.name}_T >= ${a.time})`); break;
          case 'S': start.push(`IF ${x} THEN ${flag} := TRUE; END_IF;`); break;
          case 'DS': start.push(`IF ${x} AND ${s.name}_T >= ${a.time} THEN ${flag} := TRUE; END_IF;`); break;
          case 'SD': case 'SL': {
            const k = ++timer, run = `${SFC}Run${k}`, t = `${SFC}ActTimer${k}`;
            vars.push(`${run} : BOOL;`, `${t} : TON;`);
            runs.get(a.upper).push(run);
            start.push(a.qualifier === 'SD'
              ? `IF ${entry} THEN ${run} := TRUE; END_IF; ${t}(IN := ${run}, PT := ${a.time}); IF ${t}.Q THEN ${flag} := TRUE; ${run} := FALSE; END_IF;`
              : `IF ${entry} THEN ${flag} := TRUE; ${run} := TRUE; END_IF; ${t}(IN := ${run}, PT := ${a.time}); IF ${t}.Q THEN ${flag} := FALSE; ${run} := FALSE; END_IF;`);
            break;
          }
          case 'R': resets.push([x, a.upper]); break;
        }
      }
    }
    // Resets after sets: R wins, and cancels a waiting SD or SL.
    for (const [x, upper] of resets) start.push(`IF ${x} THEN ${SFC}S_${used.get(upper)} := FALSE; ${runs.get(upper).map((r) => `${r} := FALSE; `).join('')}END_IF;`);
    for (const [upper, name] of used) {
      const q = [...terms.get(upper), `${SFC}S_${name}`].join(' OR ');
      start.push(`${SFC}Q_${name} := ${q};`);
      if (!actions.has(upper)) start.push(`${name} := ${SFC}Q_${name};`);
    }
    const ordered = [...transitions].sort((x, y) => (x.priority ?? Infinity) - (y.priority ?? Infinity) || x.index - y.index);
    const finish = [];
    for (const [upper, name] of used) if (actions.has(upper)) finish.push(`${SFC}Qp_${name} := ${SFC}Q_${name};`);
    for (const s of steps) finish.push(`${s.name}_Xp := ${s.name}_X;`);
    // The conditions, after the actions: where each one lands in the added text, for moves.
    const placed = [];
    ordered.forEach((t, n) => {
      const earlier = ordered.slice(0, n).filter((o) => o.from.some((f) => t.from.includes(f))).map((o) => ` AND NOT ${SFC}Fire${o.index}`).join('');
      const head = `${SFC}Fire${t.index} := ${t.from.map((f) => `${f}_X`).join(' AND ')} AND (`;
      placed.push({ offset: finish.join(' ').length + (finish.length ? 1 : 0) + head.length, t });
      finish.push(`${head}${t.condition})${earlier};`);
    });
    for (const t of ordered) finish.push(`IF ${SFC}Fire${t.index} THEN ${t.from.map((f) => `${f}_X := FALSE; `).join('')}END_IF;`);
    for (const t of ordered) finish.push(`IF ${SFC}Fire${t.index} THEN ${t.to.map((f) => `${f}_X := TRUE; `).join('')}END_IF;`);
    const at = lastVar >= 0 ? lastVar : elementStart[0];
    edits.push({ from: at, to: at, text: ` VAR ${vars.join(' ')} END_VAR ${start.join(' ')} ` });
    edits.push({ from: list[end].start, to: list[end].start, text: finish.join(' ') + ' ', placed });
    b = end;
  }
  edits.sort((x, y) => y.from - x.from);
  for (const edit of edits) {
    if (edit.text.length !== edit.to - edit.from) {
      const lineStart = text.lastIndexOf('\n', edit.from - 1) + 1;
      shifts.push({ line: text.slice(0, edit.from).split('\n').length, column: edit.from - lineStart, removed: edit.to - edit.from, added: edit.text.length });
    }
  }
  // Where the moved conditions are in the result: {line, from, to} (0-based columns) and the
  // original line and column of each of their characters.
  const original = text;
  const grown = (at) => edits.filter((e) => e.to <= at && e.from < at).reduce((sum, e) => sum + e.text.length - (e.to - e.from), 0);
  for (const edit of edits.filter((e) => e.placed)) {
    const base = edit.from + grown(edit.from);
    for (const { offset, t } of edit.placed) {
      moves.push({ base: base + offset, length: t.condition.length, origins: t.origins.map((i) => where(i)) });
    }
  }
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  for (const move of moves.filter((m) => m.line === undefined)) {
    const lineStart = text.lastIndexOf('\n', move.base - 1) + 1;
    move.line = text.slice(0, move.base).split('\n').length;
    move.from = move.base - lineStart;
    move.to = move.from + move.length;
  }
  void original;
  return text;
}

// VAR_CONFIG and incomplete addresses (tables 16 and 63), and VAR_ACCESS (table 63). STruC++ has
// none of them.
//   x AT %I* : BOOL;         in a PROGRAM or FUNCTION_BLOCK: the address comes from VAR_CONFIG
//   VAR_CONFIG Res0.Inst.Fb.x AT %IX1.0 : BOOL; Res0.Inst.n : INT := 5; END_VAR
//                            in the CONFIGURATION, or (as in CODESYS) at the top of a source,
//                            with or without the resource
// A variable of the program itself gets the address in its declaration. A variable inside a
// function block instance loses `AT %I*` and the program gets a located variable of its own that
// is copied into the member at the start of the body (%I, %M) and out of it at the end (%Q, %M).
// An initial value is set by the program the first time its body runs. VAR_CONFIG and VAR_ACCESS
// blocks are blanked; access paths are taken but not used (nothing reads them yet). `errors`
// gets {line, column, message} for what cannot be configured; `shifts` as in divisions().
function configurations(text, errors = [], shifts = []) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  const code = (from, to) => [...text.slice(from, to)].map((c, n) => (kinds[from + n] === CODE ? c : ' ')).join('');
  const incomplete = /%[IQM]\*/i;
  if (!list.some((w) => w.upper === 'VAR_CONFIG' || w.upper === 'VAR_ACCESS') && !incomplete.test(code(0, text.length))) return text;
  const where = (at) => {
    const lineStart = text.lastIndexOf('\n', at - 1) + 1;
    return { line: text.slice(0, at).split('\n').length, column: at - lineStart + 1 };
  };
  const fail = (at, message) => errors.push({ ...where(at), message });
  const edits = [];
  const blank = (from, to) => edits.push({ from, to, text: text.slice(from, to).replace(/[^\r\n]/g, ' ') });
  // The pieces between the ';' of a section: [from, to) in text.
  const pieces = (from, to) => {
    const out = [];
    let start = from;
    for (let i = from; i < to; i++) {
      if (kinds[i] === CODE && text[i] === ';') { out.push([start, i]); start = i + 1; }
    }
    if (code(start, to).trim()) out.push([start, to]);
    return out;
  };
  const normal = (type) => type.replace(/\s+/g, '').toUpperCase();
  const pous = new Map(); // 'NAME' → {kind, name, nameEnd, lastVar, end, declarations: Map}
  const blocks = []; // {kind: 'VAR_CONFIG' | 'VAR_ACCESS', from, to (text positions of the entries)}
  const instances = new Map(); // 'INSTANCE' → 'TYPE'
  const resources = new Set();
  const loose = []; // incomplete addresses outside a program or function block
  let configuration = false;
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    if ((w.upper === 'PROGRAM' && !configuration) || w.upper === 'FUNCTION_BLOCK' || w.upper === 'FUNCTION') {
      const endWord = w.upper === 'PROGRAM' ? 'END_PROGRAM' : w.upper === 'FUNCTION' ? 'END_FUNCTION' : 'END_FUNCTION_BLOCK';
      let j = k + 1;
      while (list[j] && POU_MODIFIERS.test(list[j].upper)) j++;
      const end = list.findIndex((x, n) => n > j && x.upper === endWord);
      if (!list[j] || end < 0) break;
      const pou = { kind: w.upper, name: list[j].text, nameEnd: list[j].end, lastVar: -1, end: list[end].start, declarations: new Map() };
      pous.set(list[j].upper, pou);
      let nesting = 0;
      for (let n = j + 1; n < end; n++) {
        const x = list[n];
        if (x.upper === 'METHOD' || x.upper === 'PROPERTY') nesting++;
        else if (x.upper === 'END_METHOD' || x.upper === 'END_PROPERTY') nesting--;
        else if (/^VAR(_INPUT|_OUTPUT|_IN_OUT|_TEMP|_EXTERNAL|_STAT|_INST|_GLOBAL)?$/.test(x.upper)) {
          const close = list.findIndex((y, m) => m > n && y.upper === 'END_VAR');
          if (close < 0 || close > end) break;
          if (nesting === 0) pou.lastVar = list[close].end;
          let from = x.end;
          while (list[n + 1] && list[n + 1].start < from + 1 && /^(CONSTANT|RETAIN|NON_RETAIN|PERSISTENT)$/.test(list[n + 1].upper)) from = list[++n].end;
          for (const [a, b] of pieces(from, list[close].start)) {
            const piece = code(a, b);
            const match = /^(\s*)([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*)\s*(AT\s*(%[A-Za-z]*\*?[\w.]*))?\s*:\s*([^]*?)\s*(:=[^]*)?$/id.exec(piece);
            if (!match) continue;
            const type = match[5];
            const declaration = {
              pou, type, typeName: (/^[A-Za-z_]\w*/.exec(type) ?? [''])[0].toUpperCase(),
              at: match[3] ? [a + match.indices[3][0], a + match.indices[3][1]] : null,
              address: match[4] ? [a + match.indices[4][0], a + match.indices[4][1]] : null,
              area: match[4] && incomplete.test(match[4]) ? match[4][1].toUpperCase() : null,
              configured: false, start: a + match.indices[2][0],
            };
            if (declaration.area && (nesting || /_(INPUT|OUTPUT|IN_OUT|TEMP|EXTERNAL)$/.test(x.upper) || match[2].includes(','))) {
              fail(declaration.address[0], 'An incomplete address (AT %I*, %Q*, %M*) needs a variable of its own in VAR of a PROGRAM or FUNCTION_BLOCK');
              continue;
            }
            if (nesting === 0) for (const name of match[2].split(',')) pou.declarations.set(name.trim().toUpperCase(), declaration);
          }
          n = close;
        }
      }
      k = end;
    } else if (w.upper === 'CONFIGURATION') configuration = true;
    else if (w.upper === 'END_CONFIGURATION') configuration = false;
    else if (w.upper === 'RESOURCE' && list[k + 1]) resources.add(list[k + 1].upper);
    else if (w.upper === 'PROGRAM' && configuration) {
      let semicolon = w.end;
      while (semicolon < text.length && !(kinds[semicolon] === CODE && text[semicolon] === ';')) semicolon++;
      const match = /^\s*(?:RETAIN\s+|NON_RETAIN\s+)?([A-Za-z_]\w*)(?:\s+WITH\s+[A-Za-z_]\w*)?\s*:\s*([A-Za-z_]\w*)/i.exec(code(w.end, semicolon));
      if (match) instances.set(match[1].toUpperCase(), match[2].toUpperCase());
    } else if (w.upper === 'VAR_CONFIG' || w.upper === 'VAR_ACCESS') {
      const close = list.findIndex((y, m) => m > k && y.upper === 'END_VAR');
      if (close < 0) break;
      blocks.push({ kind: w.upper, from: w.end, to: list[close].start });
      blank(w.start, list[close].end);
      k = close;
    } else if (/^VAR(_GLOBAL)?$/.test(w.upper)) {
      const close = list.findIndex((y, m) => m > k && y.upper === 'END_VAR');
      if (close < 0) break;
      const found = incomplete.exec(code(w.end, list[close].start));
      if (found) loose.push(w.end + found.index);
      k = close;
    }
  }
  for (const at of loose) fail(at, 'An incomplete address (AT %I*, %Q*, %M*) needs a variable of its own in VAR of a PROGRAM or FUNCTION_BLOCK');
  const programs = [...pous.values()].filter((p) => p.kind === 'PROGRAM');
  const uses = (type) => [...instances.values()].filter((t) => t === type).length;
  const added = new Map(); // program → {vars: [], first: [], before: [], after: []}
  const work = (program) => {
    if (!added.has(program)) added.set(program, { vars: [], first: [], before: [], after: [] });
    return added.get(program);
  };
  const paths = new Set();
  let copies = 0;
  for (const block of blocks.filter((b) => b.kind === 'VAR_CONFIG')) {
    for (const [a, b] of pieces(block.from, block.to)) {
      const piece = code(a, b);
      const at = a + piece.search(/\S/);
      const match = /^\s*([A-Za-z_]\w*(?:\s*\.\s*[A-Za-z_]\w*)*)\s*(?:AT\s*(%[\w.*]+)\s*)?:\s*([^]*?)\s*(?::=\s*([^]*?))?\s*$/i.exec(piece);
      if (!match) { fail(at, 'Expected a VAR_CONFIG entry: Resource.Instance.Variable AT %IX0.0 : BOOL; or ... : INT := 5;'); continue; }
      const parts = match[1].split('.').map((p) => p.trim());
      const [, , address, type, initial] = match;
      let i = 0;
      if (parts.length > 2 && resources.has(parts[0].toUpperCase())) i++;
      const first = parts[i].toUpperCase();
      let program = pous.get(instances.get(first) ?? '');
      if (!program && pous.get(first)?.kind === 'PROGRAM' && uses(first) <= 1) program = pous.get(first);
      if (!program && !instances.size && programs.length === 1) program = programs[0];
      if (!program) { fail(at, `No program instance named ${parts[i]}`); continue; }
      if (uses(program.name.toUpperCase()) > 1) { fail(at, `The program ${program.name} has several instances; VAR_CONFIG through it is not supported`); continue; }
      let pou = program, declaration = null;
      const members = parts.slice(i + 1);
      if (!members.length) { fail(at, 'The path names a program, not a variable'); continue; }
      for (let m = 0; m < members.length; m++) {
        declaration = pou.declarations.get(members[m].toUpperCase());
        if (!declaration) { fail(at, `${pou.name} has no variable ${members[m]}`); break; }
        if (m < members.length - 1) {
          pou = pous.get(declaration.typeName);
          if (pou?.kind !== 'FUNCTION_BLOCK') { fail(at, `${members[m]} is not a function block instance`); declaration = null; break; }
        }
      }
      if (!declaration) continue;
      const key = [program.name, ...members].join('.').toUpperCase();
      if (paths.has(key)) { fail(at, `${match[1].replace(/\s+/g, '')} is configured twice`); continue; }
      if (normal(type) !== normal(declaration.type)) { fail(at, `The type ${type.trim()} differs from the declaration, ${declaration.type.trim()}`); continue; }
      const target = members.join('.');
      const owned = members.length === 1;
      if (address) {
        if (!declaration.area) { fail(at, `${target} has no incomplete address (AT %I*, %Q*, %M*) to configure`); continue; }
        if (!/^%[IQM][XBWDL]?\d+(\.\d+)*$/i.test(address) || address[1].toUpperCase() !== declaration.area) {
          fail(at, `The address must be a complete %${declaration.area} address, like %${declaration.area}X0.0 or %${declaration.area}W1`);
          continue;
        }
        if (owned) {
          edits.push({ from: declaration.address[0], to: declaration.address[1], text: address });
        } else {
          if (!declaration.configured) blank(declaration.at[0], declaration.at[1]);
          const own = `ProcerionConfig_${++copies}`;
          const add = work(program);
          add.vars.push(`${own} AT ${address} : ${type.trim()};`);
          if (declaration.area !== 'Q') add.before.push(`${target} := ${own};`);
          if (declaration.area !== 'I') add.after.push(`${own} := ${target};`);
        }
        declaration.configured = true;
      } else if (declaration.area) {
        fail(at, `${target} has an incomplete address; give it one with AT`);
        continue;
      }
      paths.add(key);
      if (initial !== undefined && initial !== '') work(program).first.push(`${target} := ${initial.replace(/\s+/g, ' ')};`);
      else if (!address) fail(at, 'A VAR_CONFIG entry needs an address (AT) or an initial value (:=)');
    }
  }
  for (const pou of pous.values()) {
    for (const declaration of new Set(pou.declarations.values())) {
      if (declaration.area && !declaration.configured) fail(declaration.address[0], `AT %${declaration.area}* needs an address from VAR_CONFIG`);
    }
  }
  for (const [program, add] of added) {
    let start = ' ';
    if (add.first.length) {
      add.vars.push('ProcerionConfigDone : BOOL;');
      start += `IF NOT ProcerionConfigDone THEN ${add.first.join(' ')} ProcerionConfigDone := TRUE; END_IF; `;
    }
    start += add.before.join(' ');
    const at = program.lastVar >= 0 ? program.lastVar : program.nameEnd;
    edits.push({ from: at, to: at, text: (add.vars.length ? ` VAR ${add.vars.join(' ')} END_VAR` : '') + start.trimEnd() });
    if (add.after.length) edits.push({ from: program.end, to: program.end, text: add.after.join(' ') + ' ' });
  }
  edits.sort((x, y) => y.from - x.from);
  for (const edit of edits) {
    if (edit.text.length !== edit.to - edit.from) {
      const lineStart = text.lastIndexOf('\n', edit.from - 1) + 1;
      shifts.push({ line: text.slice(0, edit.from).split('\n').length, column: edit.from - lineStart, removed: edit.to - edit.from, added: edit.text.length });
    }
  }
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// Structures with relative addresses (table 11 of 2013): the members of a STRUCT get a place in
// the structure, `head AT %B0 : INT; flag AT %X3.0 : BOOL;`, and a variable of the type declared
// at an address, `com AT %IB100 : COM_DATA;`, has each member at that address plus its own. STruC++
// has neither, so `AT %…` goes from the members, and the variable loses its address: the program
// gets a located variable per member, copied into the member at the start of the body (%I, %M)
// and out of it at the end (%Q, %M). In VAR of a PROGRAM that program does it, in VAR_GLOBAL every
// PROGRAM of the source. %B is a byte, %W, %D and %L count 2, 4 and 8 bytes (as the runtime
// counts %IW and so on), %Xn.m is bit m of byte n; a member must sit on a whole number of its own
// size, so an INT at an odd byte is an error. `errors` and `shifts` as in configurations().
const REL_SIZES = new Map([
  ['SINT', 1], ['USINT', 1], ['BYTE', 1], ['INT', 2], ['UINT', 2], ['WORD', 2], ['DINT', 4], ['UDINT', 4],
  ['DWORD', 4], ['REAL', 4], ['LINT', 8], ['ULINT', 8], ['LWORD', 8], ['LREAL', 8],
]);
const REL_LETTERS = new Map([[1, 'B'], [2, 'W'], [4, 'D'], [8, 'L']]);
function relativeStructs(text, errors = [], shifts = []) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  if (!list.some((w) => w.upper === 'STRUCT')) return text;
  const code = (from, to) => [...text.slice(from, to)].map((c, n) => (kinds[from + n] === CODE ? c : ' ')).join('');
  const where = (at) => {
    const lineStart = text.lastIndexOf('\n', at - 1) + 1;
    return { line: text.slice(0, at).split('\n').length, column: at - lineStart + 1 };
  };
  const fail = (at, message) => errors.push({ ...where(at), message });
  const edits = [];
  const blank = (from, to) => edits.push({ from, to, text: text.slice(from, to).replace(/[^\r\n]/g, ' ') });
  const pieces = (from, to) => {
    const out = [];
    let start = from;
    for (let i = from; i < to; i++) if (kinds[i] === CODE && text[i] === ';') { out.push([start, i]); start = i + 1; }
    return out;
  };
  // The structures with relative addresses: 'NAME' → [{name, size (0 = BOOL), byte, bit}].
  const layouts = new Map();
  for (let k = 0; k < list.length; k++) {
    if (list[k].upper !== 'STRUCT') continue;
    const close = list.findIndex((w, n) => n > k && w.upper === 'END_STRUCT');
    if (close < 0) break;
    // The type name: `Name : STRUCT`.
    const colon = previousCode(text, kinds, list[k].start);
    const name = text[colon] === ':' ? list[k - 1] : null;
    const members = [];
    let relative = 0, plain = 0;
    for (const [a, b] of pieces(list[k].end, list[close].start)) {
      const piece = code(a, b);
      const match = /^(\s*)([A-Za-z_]\w*)\s*(AT\s*%([XBWDL])(\d+)(?:\.(\d+))?)?\s*:\s*([A-Za-z_]\w*)\s*(:=[^]*)?$/id.exec(piece);
      if (!match || !match[3]) { if (piece.trim()) plain++; continue; }
      relative++;
      const at = a + match.indices[3][0];
      const type = match[7].toUpperCase();
      const unit = match[4].toUpperCase();
      const n = Number(match[5]);
      let member;
      if (type === 'BOOL') {
        if (unit !== 'X') { fail(at, `A BOOL member takes a bit address, like AT %X${n}.0`); continue; }
        member = match[6] === undefined ? { byte: Math.floor(n / 8), bit: n % 8 } : { byte: n, bit: Number(match[6]) };
        if (member.bit > 7) { fail(at, 'A bit number goes from 0 to 7'); continue; }
        member.size = 0;
      } else {
        const size = REL_SIZES.get(type);
        if (!size) { fail(at, `A member with a relative address must be BOOL or a number type, not ${match[7]}`); continue; }
        if (unit === 'X' || match[6] !== undefined) { fail(at, `${match[7]} takes a byte address, like AT %B${n}`); continue; }
        member = { byte: n * { B: 1, W: 2, D: 4, L: 8 }[unit], bit: 0, size };
      }
      member.name = match[2];
      member.type = match[7];
      members.push(member);
      blank(at, a + match.indices[3][1]);
    }
    if (relative && plain) fail(list[k].start, 'Either every member of the structure has a relative address (AT %B0 …) or none');
    if (relative && name) layouts.set(name.upper, members);
    k = close;
  }
  if (!layouts.size) {
    edits.sort((x, y) => y.from - x.from);
    for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
    return text;
  }
  // Located variables of those types, and where their copies go.
  const programs = []; // {lastVar, end, nameEnd, vars: [], before: [], after: [], own: bool}
  const global = { vars: [], before: [], after: [] };
  let pou = null, nesting = 0, count = 0, configuration = false;
  const located = (from, to, owner, globalBlock) => {
    for (const [a, b] of pieces(from, to)) {
      const piece = code(a, b);
      const match = /^(\s*)([A-Za-z_]\w*)\s*(AT\s*%([IQM])([BWDL]?)(\d+))\s*:\s*([A-Za-z_]\w*)\s*$/id.exec(piece);
      if (!match || !layouts.has(match[7].toUpperCase())) {
        const any = /AT\s*%[IQM]\S*\s*:\s*([A-Za-z_]\w*)/i.exec(piece);
        if (any && layouts.has(any[1].toUpperCase())) fail(a + any.index, 'A structure with relative addresses goes at a byte address, like AT %IB100');
        continue;
      }
      const at = a + match.indices[3][0];
      if (!owner) { fail(at, 'A structure with relative addresses can have an address in VAR of a PROGRAM or in VAR_GLOBAL'); continue; }
      const area = match[4].toUpperCase();
      const base = Number(match[6]) * ({ '': 1, B: 1, W: 2, D: 4, L: 8 }[match[5].toUpperCase()]);
      blank(at, a + match.indices[3][1]);
      for (const member of layouts.get(match[7].toUpperCase())) {
        const byte = base + member.byte;
        let address;
        if (member.size === 0) address = `%${area}X${byte}.${member.bit}`;
        else if (byte % member.size) { fail(at, `${match[2]}.${member.name} (${member.type}) would start at byte ${byte}, which is not a multiple of ${member.size}`); continue; }
        else address = `%${area}${REL_LETTERS.get(member.size)}${byte / member.size}`;
        const own = `ProcerionRel_${++count}`;
        owner.vars.push(`${own} AT ${address} : ${member.type};`);
        const target = `${match[2]}.${member.name}`;
        if (area !== 'Q') owner.before.push(`${target} := ${own};`);
        if (area !== 'I') owner.after.push(`${own} := ${target};`);
      }
      if (globalBlock) globalBlock.used = true;
    }
  };
  const blocks = []; // VAR_GLOBAL blocks with such variables: {end}
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    if (!pou && w.upper === 'CONFIGURATION') configuration = true;
    else if (!pou && w.upper === 'END_CONFIGURATION') configuration = false;
    else if (!pou && !configuration && /^(PROGRAM|FUNCTION_BLOCK|FUNCTION|CLASS|INTERFACE)$/.test(w.upper)) {
      let j = k + 1;
      while (list[j] && POU_MODIFIERS.test(list[j].upper)) j++;
      const end = list.findIndex((x, n) => n > j && x.upper === 'END_' + w.upper);
      if (end < 0) break;
      pou = { kind: w.upper, nameEnd: list[j]?.end ?? w.end, lastVar: -1, end: list[end].start, endIndex: end, vars: [], before: [], after: [] };
      if (w.upper === 'PROGRAM') programs.push(pou);
      nesting = 0;
      k = j;
    } else if (pou && k === pou.endIndex) {
      pou = null;
    } else if (pou && (w.upper === 'METHOD' || w.upper === 'PROPERTY')) nesting++;
    else if (pou && (w.upper === 'END_METHOD' || w.upper === 'END_PROPERTY')) nesting--;
    else if (/^VAR(_GLOBAL)?$/.test(w.upper)) {
      const close = list.findIndex((x, n) => n > k && x.upper === 'END_VAR');
      if (close < 0) break;
      let from = w.end;
      while (list[k + 1] && list[k + 1].start < list[close].start && /^(RETAIN|NON_RETAIN|PERSISTENT)$/.test(list[k + 1].upper)) from = list[++k].end;
      if (pou && nesting === 0) pou.lastVar = list[close].end;
      if (w.upper === 'VAR_GLOBAL' && !pou) {
        const block = { end: list[close].start, used: false };
        located(from, list[close].start, global, block);
        if (block.used) blocks.push(block);
      } else {
        located(from, list[close].start, pou && pou.kind === 'PROGRAM' && nesting === 0 ? pou : null, null);
      }
      k = close;
    }
  }
  if (global.vars.length) {
    if (!programs.length) fail(0, 'A structure with relative addresses in VAR_GLOBAL needs a PROGRAM to copy it');
    edits.push({ from: blocks[0].end, to: blocks[0].end, text: ` ${global.vars.join(' ')} ` });
  }
  for (const program of programs) {
    const before = [...global.before, ...program.before];
    const after = [...program.after, ...global.after];
    if (!program.vars.length && !before.length && !after.length) continue;
    const at = program.lastVar >= 0 ? program.lastVar : program.nameEnd;
    edits.push({ from: at, to: at, text: (program.vars.length ? ` VAR ${program.vars.join(' ')} END_VAR` : '') + (before.length ? ' ' + before.join(' ') : '') });
    if (after.length) edits.push({ from: program.end, to: program.end, text: after.join(' ') + ' ' });
  }
  edits.sort((x, y) => y.from - x.from);
  for (const edit of edits) {
    if (edit.text.length !== edit.to - edit.from) {
      const lineStart = text.lastIndexOf('\n', edit.from - 1) + 1;
      shifts.push({ line: text.slice(0, edit.from).split('\n').length, column: edit.from - lineStart, removed: edit.to - edit.from, added: edit.text.length });
    }
  }
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// UNION (Studio 0.999.246; IEC 61131-3 has no UNION, CODESYS and TwinCAT have it, and projects
// imported from them use it). STruC++ has none, so
//   TYPE U : UNION a : DWORD; r : REAL; b : ARRAY[0..3] OF BYTE; END_UNION; END_TYPE
// becomes a STRUCT with one member, `ProcerionUnion : ARRAY[0..n-1] OF BYTE`, n the largest
// member's bytes, and every member starts at its byte 0, little-endian as on the PLCs Procerion
// runs on. A member read anywhere in a body, `x := v.r;`, becomes
// `x := PROCERION_UNION_REAL(v.ProcerionUnion, 0);`, a member written, `v.r := e;`, becomes
// `v.ProcerionUnion := PROCERION_UNION_PUT_REAL(v.ProcerionUnion, 0, e);`, and an element of an
// array member gives its index from 0 (procerion_std.hpp, runtime v0.63.0). The variable's type is
// followed through variables of the POU and VAR_GLOBAL, members of structures and function block
// instances, and array elements, so `plant.zone[i].u.r` works. Members are elementary (BOOL, the
// integers, bit strings, REAL, LREAL) or arrays of them with constant bounds; one member may have
// an initial value, which becomes the storage's. A whole array member, an output (=>) or a bit of
// a member cannot be reached; those are errors with their place. `errors` and `shifts` as in
// configurations().
const UNION_SIZES = new Map([['BOOL', 1], ...REL_SIZES]);
function unions(text, errors = [], shifts = []) {
  let { kinds } = scan(text);
  if (!words(text, kinds).some((w) => w.upper === 'UNION')) return text;
  const T = tokens(text, kinds);
  const where = (at) => {
    const lineStart = text.lastIndexOf('\n', at - 1) + 1;
    return { line: text.slice(0, at).split('\n').length, column: at - lineStart + 1 };
  };
  const fail = (at, message) => errors.push({ ...where(at), message });
  const edits = [];
  const blank = (from, to) => edits.push({ from, to, text: text.slice(from, to).replace(/[^\r\n]/g, ' ') });
  const is = (k, s) => T[k] && T[k].upper === s;
  const closing = (k) => {
    // The ']' or ')' that closes the bracket at k.
    const open = T[k].text, close = open === '[' ? ']' : ')';
    let depth = 0;
    for (let j = k; j < T.length; j++) {
      if (T[j].kind !== 'op') continue;
      if (T[j].text === open) depth++;
      else if (T[j].text === close && --depth === 0) return j;
    }
    return -1;
  };
  // Pieces of a declaration list between `from` and `to` (token indices), split at ';'.
  const pieces = (from, to) => {
    const out = [];
    let start = from, depth = 0;
    for (let j = from; j < to; j++) {
      if (T[j].kind !== 'op') continue;
      if (T[j].text === '[' || T[j].text === '(') depth++;
      else if (T[j].text === ']' || T[j].text === ')') depth--;
      else if (T[j].text === ';' && depth === 0) { if (j > start) out.push([start, j]); start = j + 1; }
    }
    if (to > start) out.push([start, to]);
    return out;
  };
  // A declaration `a, b AT %IX0.0 : TYPE := init`: names, type tokens [from, to), init start.
  const declaration = (a, b) => {
    const colon = T.slice(a, b).findIndex((t) => t.text === ':');
    if (colon < 0) return null;
    const names = [];
    for (let j = a; j < a + colon; j++) {
      if (is(j, 'AT')) break;
      if (T[j].kind === 'id') names.push(T[j]);
    }
    let end = b, depth = 0;
    for (let j = a + colon + 1; j < b; j++) {
      if (T[j].text === '[' || T[j].text === '(') depth++;
      else if (T[j].text === ']' || T[j].text === ')') depth--;
      else if (T[j].text === ':=' && depth === 0) { end = j; break; }
    }
    return { names, type: [a + colon + 1, end], init: end < b ? end + 1 : -1, end: b };
  };
  // A type as tokens [from, to) → {array: element type or null, name}.
  const typeOf = ([from, to]) => {
    if (from >= to) return null;
    if (is(from, 'ARRAY') && T[from + 1]?.text === '[') {
      const close = closing(from + 1);
      if (close < 0 || !is(close + 1, 'OF')) return null;
      return { array: typeOf([close + 2, to]), bounds: [from + 2, close] };
    }
    if (is(from, 'STRING') || is(from, 'WSTRING')) return { name: T[from].upper };
    return to - from === 1 && T[from].kind === 'id' ? { name: T[from].upper } : null;
  };
  // A constant integer bound: digits, possibly signed.
  const bound = (from, to) => {
    const text = T.slice(from, to).map((t) => t.text).join('');
    return /^[+-]?\d+$/.test(text) ? Number(text) : null;
  };

  // The unions: NAME → {size, members: Map(MEMBER → {type, count, low})}.
  const defined = new Map();
  for (let k = 2; k < T.length; k++) {
    if (!is(k, 'UNION') || T[k - 1].text !== ':' || T[k - 2].kind !== 'id') continue;
    const close = T.findIndex((t, j) => j > k && t.upper === 'END_UNION');
    if (close < 0) { fail(T[k].start, 'UNION without END_UNION'); break; }
    const name = T[k - 2].upper;
    const members = new Map();
    let size = 0, initial = null;
    for (const [a, b] of pieces(k + 1, close)) {
      const decl = declaration(a, b);
      const type = decl && typeOf(decl.type);
      if (!decl || !decl.names.length) { fail(T[a].start, 'A member of a UNION is declared as name : type;'); continue; }
      let element = type?.name, count = 1, low = 0;
      if (type?.array) {
        const dots = T.slice(type.bounds[0], type.bounds[1]).findIndex((t) => t.text === '..') + type.bounds[0];
        low = dots < type.bounds[0] ? null : bound(type.bounds[0], dots);
        const high = dots < type.bounds[0] ? null : bound(dots + 1, type.bounds[1]);
        element = type.array.name;
        if (low === null || high === null || high < low || type.array.array) {
          fail(T[a].start, 'An array member of a UNION has one dimension with constant bounds, like ARRAY[0..3] OF BYTE');
          continue;
        }
        count = high - low + 1;
      }
      const unit = UNION_SIZES.get(element);
      if (!unit) {
        fail(T[decl.type[0]].start, `A member of a UNION is BOOL, an integer, a bit string, REAL or LREAL, or an array of them (not ${T.slice(decl.type[0], decl.type[1]).map((t) => t.text).join(' ') || '?'})`);
        continue;
      }
      for (const n of decl.names) members.set(n.upper, { name: n.text, type: element, count, low, unit });
      size = Math.max(size, unit * count);
      if (decl.init >= 0) {
        if (initial) fail(T[decl.init].start, 'Only one member of a UNION can have an initial value');
        else initial = { at: T[decl.init].start, type: element, unit, values: T.slice(decl.init, decl.end) };
      }
    }
    if (!members.size) { fail(T[k].start, 'A UNION needs at least one member'); continue; }
    defined.set(name, { size, members });
    let init = '';
    if (initial) {
      const bytes = unionBytes(initial, size);
      if (typeof bytes === 'string') fail(initial.at, bytes);
      else init = ` := [${bytes.join(', ')}]`;
    }
    edits.push({ from: T[k].start, to: T[k].end, text: `STRUCT ProcerionUnion : ARRAY[0..${size - 1}] OF BYTE${init};` });
    blank(T[k].end, T[close].start);
    edits.push({ from: T[close].start, to: T[close].end, text: 'END_STRUCT' });
    k = close;
  }
  if (!defined.size) return apply(text, edits, shifts);

  // Where types are followed: structures and blocks by name, each POU's variables, VAR_GLOBAL.
  const composite = new Map(); // NAME → Map(MEMBER → type)
  const globals = new Map();
  const scopes = []; // {from, to, vars: Map, bodies: [[from, to)]}
  const VAR = /^VAR(_INPUT|_OUTPUT|_IN_OUT|_TEMP|_STAT|_EXTERNAL|_INST|_GLOBAL)?$/;
  const declare = (into, from, to) => {
    for (const [a, b] of pieces(from, to)) {
      const decl = declaration(a, b);
      const type = decl && typeOf(decl.type);
      if (decl && type) for (const n of decl.names) into.set(n.upper, type);
    }
  };
  for (let k = 0; k < T.length; k++) {
    if (is(k, 'STRUCT') && T[k - 1]?.text === ':' && T[k - 2]?.kind === 'id') {
      const close = T.findIndex((t, j) => j > k && t.upper === 'END_STRUCT');
      if (close < 0) break;
      const members = new Map();
      declare(members, k + 1, close);
      composite.set(T[k - 2].upper, members);
      k = close;
    } else if (/^(PROGRAM|FUNCTION_BLOCK|FUNCTION|CLASS)$/.test(T[k].upper) && T[k].kind === 'id') {
      let j = k + 1;
      while (T[j] && POU_MODIFIERS.test(T[j].upper)) j++;
      const end = T.findIndex((t, n) => n > j && t.upper === 'END_' + T[k].upper);
      if (end < 0) break;
      const scope = { vars: new Map(), bodies: [] };
      let start = j + 1;
      for (let n = j + 1; n < end; n++) {
        if (VAR.test(T[n].upper)) {
          const close = T.findIndex((t, m) => m > n && t.upper === 'END_VAR');
          if (close < 0 || close > end) break;
          if (n > start) scope.bodies.push([start, n]);
          let from = n + 1;
          while (T[from] && /^(RETAIN|NON_RETAIN|PERSISTENT|CONSTANT|PUBLIC|PRIVATE|PROTECTED|INTERNAL)$/.test(T[from].upper)) from++;
          declare(scope.vars, from, close);
          n = close;
          start = close + 1;
        }
      }
      if (end > start) scope.bodies.push([start, end]);
      scopes.push(scope);
      if (T[k].upper !== 'FUNCTION') composite.set(T[j].upper, scope.vars);
      k = end;
    } else if (is(k, 'VAR_GLOBAL')) {
      const close = T.findIndex((t, m) => m > k && t.upper === 'END_VAR');
      if (close < 0) break;
      declare(globals, k + 1, close);
      k = close;
    }
  }

  // The accesses in the bodies.
  const statementEnd = (from) => {
    let depth = 0;
    for (let j = from; j < T.length; j++) {
      if (T[j].kind !== 'op') continue;
      if (T[j].text === '(' || T[j].text === '[') depth++;
      else if (T[j].text === ')' || T[j].text === ']') depth--;
      else if (T[j].text === ';' && depth <= 0) return j;
    }
    return -1;
  };
  for (const scope of scopes) {
    for (const [from, to] of scope.bodies) {
      for (let k = from; k < to; k++) {
        if (T[k].kind !== 'id' || T[k - 1]?.text === '.') continue;
        let type = scope.vars.get(T[k].upper) ?? globals.get(T[k].upper);
        let j = k + 1;
        while (type && j < to) {
          if (T[j].text === '[' && type.array) {
            const close = closing(j);
            if (close < 0) break;
            type = type.array;
            j = close + 1;
          } else if (T[j].text === '.' && T[j + 1]?.kind === 'id' && type.name && defined.has(type.name)) {
            const union = defined.get(type.name);
            const member = union.members.get(T[j + 1].upper);
            if (!member) { fail(T[j + 1].start, `The UNION ${type.name} has no member ${T[j + 1].text}`); type = null; break; }
            const prefix = text.slice(T[k].start, T[j].start).trim();
            const storage = `${prefix}.ProcerionUnion`;
            let end = j + 2, offset = '0';
            if (member.count > 1 || T[end]?.text === '[') {
              if (T[end]?.text !== '[') { fail(T[j + 1].start, `${member.name} is an array: a UNION member is reached an element at a time, like ${member.name}[${member.low}]`); type = null; break; }
              const close = closing(end);
              const index = text.slice(T[end].end, T[close].start).trim();
              offset = member.low ? `(${index}) - (${member.low})` : `${index}`;
              end = close + 1;
            }
            if (T[end]?.text === '.') { fail(T[end].start, 'A bit of a UNION member is reached through a variable: copy the member first'); type = null; break; }
            if (T[k - 1]?.text === '=>') { fail(T[k].start, 'An output cannot go to a UNION member; give it a variable and assign that'); type = null; break; }
            if (T[end]?.text === ':=') {
              const semicolon = statementEnd(end + 1);
              if (semicolon < 0) { fail(T[end].start, 'The assignment has no ;'); type = null; break; }
              edits.push({ from: T[k].start, to: T[end].end, text: `${storage} := PROCERION_UNION_PUT_${member.type}(${storage}, ${offset}, ` });
              edits.push({ from: T[semicolon].start, to: T[semicolon].start, text: ')' });
            } else {
              edits.push({ from: T[k].start, to: T[end - 1].end, text: `PROCERION_UNION_${member.type}(${storage}, ${offset})` });
            }
            k = end - 1;
            type = null;
          } else if (T[j].text === '.' && T[j + 1]?.kind === 'id' && type.name && composite.has(type.name)) {
            type = composite.get(type.name).get(T[j + 1].upper);
            j += 2;
          } else break;
        }
      }
    }
  }
  return apply(text, edits, shifts);
}

// The storage's bytes for a member's initial value: numbers (integers in any base, reals, TRUE
// and FALSE), one or a list in [ ] for an array member; or what is wrong.
function unionBytes(initial, size) {
  const items = initial.values.filter((t) => !['[', ']', ','].includes(t.text));
  const values = [];
  for (let n = 0; n < items.length; n++) {
    let sign = 1;
    if (items[n].text === '-' || items[n].text === '+') { sign = items[n].text === '-' ? -1 : 1; n++; }
    const literal = (items[n]?.text ?? '').replace(/_/g, '').replace(/^[A-Za-z_]+#(?=[0-9+-])/, '');
    if (/^TRUE$/i.test(literal)) values.push(1);
    else if (/^FALSE$/i.test(literal)) values.push(0);
    else if (/^(2|8|16)#[0-9A-Fa-f]+$/.test(literal)) values.push(BigInt(sign) * BigInt(`0${{ 2: 'b', 8: 'o', 16: 'x' }[literal.split('#')[0]]}${literal.split('#')[1]}`));
    else if (/^\d+$/.test(literal)) values.push(BigInt(sign) * BigInt(literal));
    else if (/^\d+(\.\d+)?([eE][+-]?\d+)?$/.test(literal)) values.push(sign * Number(literal));
    else return 'The initial value of a UNION member is a number, or a list of numbers in [ ] for an array member';
  }
  const bytes = new Array(size).fill(0);
  const view = new DataView(new ArrayBuffer(8));
  values.forEach((value, n) => {
    if (initial.type === 'REAL') view.setFloat32(0, Number(value), true);
    else if (initial.type === 'LREAL') view.setFloat64(0, Number(value), true);
    else view.setBigUint64(0, BigInt.asUintN(64, typeof value === 'bigint' ? value : BigInt(Math.trunc(value))), true);
    for (let b = 0; b < initial.unit && n * initial.unit + b < size; b++) bytes[n * initial.unit + b] = view.getUint8(b);
  });
  return bytes;
}

// Applies edits ({from, to, text}) last first and notes the shifts they make on their lines.
function apply(text, edits, shifts) {
  edits.sort((x, y) => y.from - x.from || y.to - x.to);
  for (const edit of edits) {
    if (edit.text.length !== edit.to - edit.from) {
      const lineStart = text.lastIndexOf('\n', edit.from - 1) + 1;
      shifts.push({ line: text.slice(0, edit.from).split('\n').length, column: edit.from - lineStart, removed: edit.to - edit.from, added: edit.text.length });
    }
  }
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// Words of the 2025 standard with a counterpart STruC++ has.
//   CLASS C ... END_CLASS     FUNCTION_BLOCK C ... END_FUNCTION_BLOCK (table 48)
//   VAR PUBLIC (or PRIVATE …) VAR: STruC++ has no access on variables, so they are all reachable
//   FUNCTION F (no result)    FUNCTION F : BOOL (table 19; the result is never read)
//   SUPER.M(), SUPER()        SUPER^.M(), SUPER^() (table 54, figure 24)
//   x : LTIME, LT#5s          x : TIME, T#5s; LDATE, LTOD and LDT likewise (tables 8–10)
function keywords(text) {
  const { kinds } = scan(text);
  const list = words(text, kinds);
  const edits = [];
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    const before = text[previousCode(text, kinds, w.start)];
    if (w.upper === 'CLASS' && declarationStart(text, kinds, list, k)) {
      edits.push({ from: w.start, to: w.end, text: 'FUNCTION_BLOCK' });
    } else if (w.upper === 'END_CLASS') {
      edits.push({ from: w.start, to: w.end, text: 'END_FUNCTION_BLOCK' });
    } else if (w.upper === 'FUNCTION' && list[k + 1] && declarationStart(text, kinds, list, k)) {
      const name = list[k + 1];
      if (text[nextCode(text, kinds, name.end)] !== ':') edits.push({ from: name.end, to: name.end, text: ' : BOOL' });
    } else if (/^(PUBLIC|PRIVATE|PROTECTED|INTERNAL)$/.test(w.upper) && list[k - 1]?.upper === 'VAR' && previousCode(text, kinds, w.start) === list[k - 1].end - 1) {
      edits.push({ from: list[k - 1].end, to: w.end, text: '' });
    } else if (w.upper === 'SUPER' && before !== '.') {
      const next = nextCode(text, kinds, w.end);
      if (text[next] === '.' || text[next] === '(') edits.push({ from: w.end, to: w.end, text: '^' });
    } else if (before !== '.' && text[w.end] === '#' && LONG_PREFIXES.has(w.upper)) {
      edits.push({ from: w.start, to: w.end, text: LONG_PREFIXES.get(w.upper) });
    } else if ((w.upper === 'CHAR' || w.upper === 'WCHAR') && before !== '.' && text[w.end] !== '#' && text[nextCode(text, kinds, w.end)] !== '(') {
      edits.push({ from: w.start, to: w.end, text: w.upper === 'CHAR' ? 'STRING[1]' : 'WSTRING[1]' });
    } else if (w.upper === 'USTRING' && before !== '.' && text[w.end] !== '#' && text[nextCode(text, kinds, w.end)] !== '(') {
      edits.push({ from: w.start, to: w.end, text: 'STRING' });
    } else if (before !== '.' && /^USTRING_TO_\w+$/.test(w.upper) && !/^USTRING_TO_W?STRING$/.test(w.upper)) {
      edits.push({ from: w.start, to: w.start + 1, text: '' });
    } else if (before !== '.' && /^\w+_TO_USTRING$/.test(w.upper) && !/^W?STRING_TO_USTRING$/.test(w.upper)) {
      edits.push({ from: w.end - 7, to: w.end - 6, text: '' });
    } else if (before !== '.' && LONG_TYPES.has(w.upper)) {
      edits.push({ from: w.start, to: w.end, text: LONG_TYPES.get(w.upper) });
    }
  }
  edits.sort((x, y) => y.from - x.from);
  for (const edit of edits) text = text.slice(0, edit.from) + edit.text + text.slice(edit.to);
  return text;
}

// The assignment attempt `a ?= b;` becomes `a := PROCERION_ATTEMPT(a, b);` (table 53; template in
// procerion_std.hpp, runtime v0.37.0). `a` is a name, a path with dots or an array element.
function attempts(text) {
  for (;;) {
    const { kinds } = scan(text);
    let at = -1;
    for (let i = 0; i + 1 < text.length; i++) {
      if (kinds[i] === CODE && text[i] === '?' && text[i + 1] === '=') { at = i; break; }
    }
    if (at < 0) return text;
    let end = previousCode(text, kinds, at) + 1;
    let start = end;
    for (let depth = 0; start > 0;) {
      const c = text[start - 1];
      if (c === ']') depth++;
      else if (c === '[') { if (depth === 0) break; depth--; }
      else if (depth === 0 && !/[A-Za-z0-9_.^]/.test(c)) break;
      start--;
    }
    const target = text.slice(start, end);
    let stop = at + 2;
    for (let depth = 0; stop < text.length; stop++) {
      if (kinds[stop] !== CODE) continue;
      if ('(['.includes(text[stop])) depth++;
      else if (')]'.includes(text[stop])) depth--;
      else if (text[stop] === ';' && depth === 0) break;
    }
    if (!/^[A-Za-z_]/.test(target)) return text;
    const source = text.slice(at + 2, stop).trim();
    text = text.slice(0, start) + `${target} := PROCERION_ATTEMPT(${target}, ${source})` + text.slice(stop);
  }
}

// Tokens of the code for divisions: {kind: 'id' | 'lit' | 'op', text, upper, start, end}.
function tokens(text, kinds) {
  const list = [];
  const push = (kind, start, end) => list.push({ kind, text: text.slice(start, end), upper: text.slice(start, end).toUpperCase(), start, end });
  const DATED = /^(D|DATE|DT|DATE_AND_TIME|TOD|TIME_OF_DAY)$/i;
  for (let i = 0; i < text.length;) {
    if (kinds[i] === STRING) {
      const start = i;
      while (i < text.length && kinds[i] === STRING) i++;
      push('lit', start, i);
    } else if (kinds[i] !== CODE || /\s/.test(text[i])) i++;
    else if (/[A-Za-z_]/.test(text[i]) || /[0-9]/.test(text[i])) {
      const start = i;
      const number = /[0-9]/.test(text[i]);
      while (i < text.length && /[A-Za-z_0-9]/.test(text[i])) {
        i++;
        if (number && text[i] === '.' && /[0-9]/.test(text[i + 1] ?? '')) i++;
        if (number && /[eE]/.test(text[i - 1]) && /[+-]/.test(text[i] ?? '') && /[0-9]/.test(text[i + 1] ?? '')) i++;
      }
      if (text[i] === '#' && kinds[i] === CODE) {
        const dated = DATED.test(text.slice(start, i));
        i++;
        if (/[+-]/.test(text[i] ?? '')) i++;
        while (i < text.length && kinds[i] === CODE && (/[A-Za-z_0-9.:]/.test(text[i]) || (dated && text[i] === '-' && /[0-9]/.test(text[i + 1] ?? '')))) i++;
        push('lit', start, i);
      } else push(number ? 'lit' : 'id', start, i);
    } else {
      const two = text.slice(i, i + 2);
      const size = [':=', '=>', '**', '<=', '>=', '<>', '..'].includes(two) && kinds[i + 1] === CODE ? 2 : 1;
      push('op', i, i + size);
      i += size;
    }
  }
  return list;
}

const NOT_OPERANDS = new Set(['AND', 'OR', 'XOR', 'NOT', 'MOD', 'IF', 'THEN', 'ELSIF', 'ELSE', 'END_IF', 'CASE', 'OF',
  'END_CASE', 'FOR', 'TO', 'BY', 'DO', 'END_FOR', 'WHILE', 'END_WHILE', 'REPEAT', 'UNTIL', 'END_REPEAT', 'RETURN',
  'EXIT', 'CONTINUE', 'AND_THEN', 'OR_ELSE']);

// Integer divisions in bodies: `a / b` becomes `PROCERION_DIV(a, b)` and `a MOD b` becomes
// `PROCERION_MOD(a, b)` (templates in procerion_std.hpp, runtime v0.39.0), with the operands as
// the standard binds them: * / MOD from the left, ** and unary - and NOT closer. DIV(a, b) and
// MOD(a, b) are renamed likewise. Declarations (array bounds, initial values) and divisors that
// are numbers other than 0 are left alone.
function divisions(text, shifts = []) {
  const { kinds } = scan(text);
  const tok = tokens(text, kinds);
  const match = new Array(tok.length).fill(-1);
  const open = [];
  tok.forEach((t, k) => {
    if (t.kind !== 'op') return;
    if (t.text === '(' || t.text === '[') open.push(k);
    else if ((t.text === ')' || t.text === ']') && open.length) { const o = open.pop(); match[o] = k; match[k] = o; }
  });
  const is = (k, text) => tok[k] && tok[k].kind === 'op' && tok[k].text === text;
  const word = (k, upper) => tok[k] && tok[k].kind === 'id' && tok[k].upper === upper;
  const ends = (k) => {
    const t = tok[k];
    if (!t) return false;
    if (t.kind === 'lit') return true;
    if (t.kind === 'id') return !NOT_OPERANDS.has(t.upper);
    return t.text === ')' || t.text === ']' || t.text === '^';
  };
  // A call of DIV or MOD: the word, '(' after it, and no operand before it.
  const call = (k) => (word(k, 'DIV') || word(k, 'MOD')) && is(k + 1, '(') && !ends(k - 1) && !is(k - 1, '.');
  const operator = (k) => is(k, '/') || (word(k, 'MOD') && ends(k - 1) && !is(k - 1, '.'));
  const backPrimary = (j) => {
    let k = j;
    for (let guard = 0; k >= 0 && guard < tok.length; guard++) {
      const t = tok[k];
      if (t.kind === 'op' && (t.text === ')' || t.text === ']')) {
        if (match[k] < 0) return -1;
        k = match[k];
        const p = k - 1;
        if (tok[p] && ((tok[p].kind === 'id' && (!NOT_OPERANDS.has(tok[p].upper) || call(p))) || is(p, ']') || is(p, ')') || is(p, '^'))) { k = p; continue; }
        return k;
      }
      if (t.kind === 'op' && t.text === '^') { k--; continue; }
      if (t.kind === 'id' || t.kind === 'lit') {
        if (is(k - 1, '.')) { k -= 2; continue; }
        return k;
      }
      return -1;
    }
    return -1;
  };
  const backUnary = (j) => {
    let s = backPrimary(j);
    while (s > 1 && is(s - 1, '**')) s = backPrimary(s - 2);
    while (s > 0 && (((is(s - 1, '-') || is(s - 1, '+')) && !ends(s - 2)) || word(s - 1, 'NOT'))) s--;
    return s;
  };
  const leftStart = (op) => {
    let s = backUnary(op - 1);
    while (s > 1 && (is(s - 1, '*') || operator(s - 1))) s = backUnary(s - 2);
    return s;
  };
  const forwardPrimary = (i) => {
    const t = tok[i];
    if (!t) return -1;
    let e;
    if (is(i, '(')) e = match[i];
    else if (t.kind === 'id' || t.kind === 'lit') e = i;
    else return -1;
    while (e >= 0) {
      if (is(e + 1, '.') && tok[e + 2] && tok[e + 2].kind !== 'op') e += 2;
      else if (is(e + 1, '[')) e = match[e + 1];
      else if (is(e + 1, '(') && tok[e].kind === 'id') e = match[e + 1];
      else if (is(e + 1, '^')) e++;
      else break;
    }
    return e;
  };
  const forwardUnary = (i) => {
    while (is(i, '-') || is(i, '+') || word(i, 'NOT')) i++;
    let e = forwardPrimary(i);
    while (e >= 0 && is(e + 1, '**')) e = forwardUnary(e + 2);
    return e;
  };
  // A divisor that is a number other than 0 cannot divide by zero.
  const nonzero = (k) => {
    const t = tok[k];
    if (t.kind !== 'lit' || /^['"]/.test(t.text)) return false;
    const hash = t.text.lastIndexOf('#');
    const prefix = hash < 0 ? '' : t.text.slice(0, hash);
    const digits = t.text.slice(hash + 1).replace(/^[+-]/, '');
    if (/^(2|8|16)$/.test(prefix)) return /[1-9A-Fa-f]/.test(digits);
    if (!/^[0-9]/.test(digits)) return false;
    return /[1-9]/.test(digits.replace(/[eE][+-]?[0-9]+$/, ''));
  };
  // Bodies only: not between VAR… and END_VAR, TYPE and END_TYPE, CONFIGURATION and END_CONFIGURATION.
  const edits = [];
  let closing = null;
  tok.forEach((t, k) => {
    if (t.kind === 'id' && !is(k - 1, '.')) {
      if (closing) { if (t.upper === closing) closing = null; return; }
      if (/^VAR(_[A-Z]+)?$/.test(t.upper)) { closing = 'END_VAR'; return; }
      if (t.upper === 'TYPE') { closing = 'END_TYPE'; return; }
      if (t.upper === 'CONFIGURATION') { closing = 'END_CONFIGURATION'; return; }
    }
    if (closing) return;
    if (call(k)) {
      let named = false;
      for (let a = k + 2; a < match[k + 1]; a++) named ||= is(a, ':=') || is(a, '=>');
      if (match[k + 1] > 0 && !named) {
        edits.push({ at: t.start, to: t.end, text: `PROCERION_${t.upper}`, order: 0 });
      }
      return;
    }
    if (!operator(k)) return;
    const right = forwardUnary(k + 1);
    if (right < 0) return;
    if (right === k + 1 && nonzero(k + 1)) return;
    const left = leftStart(k);
    if (left < 0) return;
    const name = is(k, '/') ? 'PROCERION_DIV' : 'PROCERION_MOD';
    // Later operators enclose earlier ones that start at the same place (a / b / c).
    edits.push({ at: tok[left].start, to: tok[left].start, text: `${name}(`, order: -k });
    edits.push({ at: t.start, to: t.end, text: ',', order: 0 });
    edits.push({ at: tok[right].end, to: tok[right].end, text: ')', order: -k });
  });
  edits.sort((x, y) => y.at - x.at || y.order - x.order);
  // Where each edit lands, for columns in diagnostics: (line, column before it, removed, added).
  for (const edit of edits) {
    const lineStart = text.lastIndexOf('\n', edit.at - 1) + 1;
    const line = text.slice(0, edit.at).split('\n').length;
    shifts.push({ line, column: edit.at - lineStart, removed: edit.to - edit.at, added: edit.text.length });
  }
  for (const edit of edits) text = text.slice(0, edit.at) + edit.text + text.slice(edit.to);
  return text;
}

// The profiler (runtime v0.90.0), only with a line `// procerion:profile` in the source: first
// in the body of every PROGRAM, FUNCTION_BLOCK (and CLASS, a FUNCTION_BLOCK by now), FUNCTION and
// METHOD goes a C++ guard, `{external ::procerion_profile::Scope procerion_profile_scope(N);}`,
// which measures each call until the body is left (procerion_std.hpp). N is the place of the
// POU's name in `names` (`Block.Method` for a method), which compile-openplc.mjs writes to
// profile.json. The body starts after the last END_VAR (in a block also after its last
// END_METHOD or END_PROPERTY), else after the header's line. Interfaces, abstract methods,
// properties and the configuration get none. `shifts` gets where lines grew, as in divisions().
export const PROFILE_LINE = /^[ \t]*\/\/[ \t]*procerion:profile\b/m;
// The bodies of the POUs in `text`, in source order: {name, start, end} with `start` where a
// body begins (after the last END_VAR, in a block also after its last END_METHOD or
// END_PROPERTY, else after the header's line) and `end` where its END_ keyword starts. A method
// comes before its block and is named `Block.Method`. Interfaces, types, the configuration,
// abstract methods and properties have none.
function pouBodies(text, kinds) {
  const list = words(text, kinds);
  const bodies = [];
  // After the last code character on the line where `from` is.
  const lineEnd = (from) => {
    let end = text.indexOf('\n', from);
    if (end < 0) end = text.length;
    let i = end - 1;
    while (i >= from && (kinds[i] !== CODE || /\s/.test(text[i]))) i--;
    return i + 1;
  };
  const ending = (from, word) => list.findIndex((w, j) => j > from && w.upper === word);
  // The name after a keyword and its modifiers: its index, and whether ABSTRACT was among them.
  const named = (k) => {
    let n = k + 1, abstract = false;
    while (n < list.length && POU_MODIFIERS.test(list[n].upper)) {
      if (list[n].upper === 'ABSTRACT') abstract = true;
      n++;
    }
    return { n, abstract };
  };
  for (let k = 0; k < list.length; k++) {
    const w = list[k];
    if (w.upper === 'CONFIGURATION' || w.upper === 'INTERFACE' || w.upper === 'TYPE') {
      const close = ending(k, 'END_' + w.upper);
      if (close < 0) break;
      k = close;
      continue;
    }
    if (!['PROGRAM', 'FUNCTION_BLOCK', 'FUNCTION'].includes(w.upper) || !declarationStart(text, kinds, list, k)) continue;
    const { n } = named(k);
    const close = ending(n, POU_ENDS.get(w.upper));
    if (n >= list.length || close < 0) break;
    const owner = list[n].text;
    let body = -1;
    for (let j = n + 1; j < close; j++) {
      const u = list[j].upper;
      if (u === 'END_VAR') body = j;
      else if (u === 'PROPERTY') {
        const shut = ending(j, 'END_PROPERTY');
        if (shut < 0 || shut > close) break;
        body = shut;
        j = shut;
      } else if (u === 'METHOD') {
        const shut = ending(j, 'END_METHOD');
        if (shut < 0 || shut > close) break;
        const method = named(j);
        if (!method.abstract && method.n < shut) {
          let first = -1;
          for (let m = method.n + 1; m < shut; m++) if (list[m].upper === 'END_VAR') first = m;
          bodies.push({
            name: `${owner}.${list[method.n].text}`,
            start: first >= 0 ? list[first].end : lineEnd(list[method.n].end),
            end: list[shut].start,
          });
        }
        body = shut;
        j = shut;
      }
    }
    bodies.push({ name: owner, start: body >= 0 ? list[body].end : lineEnd(list[n].end), end: list[close].start });
    k = close;
  }
  return bodies;
}

function profile(text, names, shifts = []) {
  const { kinds } = scan(text);
  const edits = pouBodies(text, kinds).map((body, n) => {
    names.push(body.name);
    return { from: body.start, to: body.start, text: `{external ::procerion_profile::Scope procerion_profile_scope(${n});}` };
  });
  return apply(text, edits, shifts);
}

// The debugger (runtime v0.91.0), only with a line `// procerion:debug` in the source: first in
// every body (as the profiler's) a frame, `{external ::procerion_debug::Frame
// procerion_debug_frame(N);}`, so the runtime knows the call stack, and before the first
// statement of each line L a probe, `{external ::procerion_debug::line(L);}`, where a task can
// stop. A statement starts after the body's start, `;`, THEN, ELSE, DO, REPEAT or a CASE label
// (`1, 3..5:`); the words that close or continue a statement (END_IF, ELSIF, UNTIL …) do not
// start one. `info` gets {names, lines (with a probe), starts and ends (the first and last line
// of each body)}; lines
// keep their numbers, `shifts` gets where they grew.
export const DEBUG_LINE = /^[ \t]*\/\/[ \t]*procerion:debug\b/m;
const CONTINUING = new Set(['END_IF', 'END_FOR', 'END_WHILE', 'END_CASE', 'END_REPEAT', 'ELSE', 'ELSIF', 'UNTIL', 'THEN', 'DO', 'OF']);
const OPENING = new Set(['IF', 'CASE', 'FOR', 'WHILE', 'REPEAT']);
function debug(text, info, shifts = []) {
  const { kinds } = scan(text);
  const all = tokens(text, kinds);
  const lineOf = (at) => text.slice(0, at).split('\n').length;
  const edits = [];
  for (const [n, body] of pouBodies(text, kinds).entries()) {
    info.names.push(body.name);
    info.starts.push(lineOf(body.start));
    info.ends.push(lineOf(body.end));
    edits.push({ from: body.start, to: body.start, text: `{external ::procerion_debug::Frame procerion_debug_frame(${n});}` });
    const inside = all.filter((tok) => tok.start >= body.start && tok.end <= body.end);
    const blocks = [];
    let starts = true;
    let probed = 0;
    for (let i = 0; i < inside.length; i++) {
      const tok = inside[i];
      const u = tok.kind === 'id' ? tok.upper : tok.text;
      // A CASE label: values up to a ':' that is not ':='.
      if (starts && blocks.at(-1) === 'CASE' && u !== 'ELSE' && u !== 'END_CASE') {
        let j = i;
        while (j < inside.length && inside[j].text !== ':' && (inside[j].kind === 'lit' || inside[j].kind === 'id' || [',', '..', '-', '+'].includes(inside[j].text))) j++;
        if (j < inside.length && inside[j].text === ':' && j > i) {
          i = j;
          starts = true;
          continue;
        }
      }
      if (starts && !CONTINUING.has(u) && u !== ';') {
        const line = lineOf(tok.start);
        if (line !== probed) {
          edits.push({ from: tok.start, to: tok.start, text: `{external ::procerion_debug::line(${line});}` });
          info.lines.push(line);
          probed = line;
        }
      }
      if (tok.kind === 'id' && OPENING.has(u)) blocks.push(u);
      else if (tok.kind === 'id' && /^END_(IF|CASE|FOR|WHILE|REPEAT)$/.test(u)) blocks.pop();
      starts = u === ';' || (tok.kind === 'id' && ['THEN', 'ELSE', 'DO', 'REPEAT', 'OF'].includes(u));
    }
  }
  return apply(text, edits, shifts);
}

// The column (1-based) in the source before divisions() (or concat()) of a column on `line` of
// its result.
function unshift(shifts, line, column) {
  let shift = 0;
  for (const edit of shifts.filter((e) => e.line === line).sort((x, y) => x.column - y.column)) {
    const start = edit.column + shift;
    if (column - 1 < start) break;
    if (column - 1 < start + edit.added) return edit.column + 1;
    shift += edit.added - edit.removed;
  }
  return column - shift;
}

export function rewriteSource(source) {
  return rewriteSourceMapped(source).text;
}

// The rewritten source, `column(line, column)`, which takes a column of it back past the
// rewrites that add text before code on a line (both 1-based), and `errors` ({line, column,
// message}) for what the rewrite found wrong (VAR_CONFIG), and `profile`: the names of the POUs
// measured, in the order of their guards (empty without `// procerion:profile`), and `debug`: the
// debugger's {names, lines, starts, ends} (null without `// procerion:debug`).
export function rewriteSourceMapped(source) {
  let { text, kinds } = scan(source);
  const spaces = [];
  text = namespaces(text, spaces);
  const errors = [];
  const charted = [];
  const moves = [];
  text = charts(text, errors, charted, moves);
  const configured = [];
  text = configurations(text, errors, configured);
  const related = [];
  text = relativeStructs(text, errors, related);
  const unioned = [];
  text = unions(text, errors, unioned);
  text = keywords(text);
  text = attempts(text);
  ({ kinds } = scan(text));
  text = typedStrings(text, kinds);
  ({ kinds } = scan(text));
  text = partialBits(text, kinds);
  text = partialParts(text);
  const joins = [];
  text = concat(text, joins);
  text = edges(text);
  const profiled = [];
  const names = [];
  if (PROFILE_LINE.test(source)) text = profile(text, names, profiled);
  const debugged = [];
  const debugInfo = { names: [], lines: [], starts: [], ends: [] };
  if (DEBUG_LINE.test(source)) text = debug(text, debugInfo, debugged);
  const shifts = [];
  text = divisions(text, shifts);
  // A position of the result in the source: a moved SFC condition goes back to its own line.
  const position = (line, column) => {
    const at = unshift(configured, line, unshift(related, line, unshift(unioned, line, unshift(joins, line, unshift(profiled, line, unshift(debugged, line, unshift(shifts, line, column)))))));
    const move = moves.find((m) => m.line === line && m.from <= at - 1 && at - 1 < m.to);
    if (move) {
      const origin = move.origins[at - 1 - move.from];
      return { line: origin.line, column: unshift(spaces, origin.line, origin.column) };
    }
    return { line, column: unshift(spaces, line, unshift(charted, line, at)) };
  };
  return { text, errors, position, column: (line, column) => position(line, column).column, profile: names, debug: debugInfo.names.length ? debugInfo : null };
}
