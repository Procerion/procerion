// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
// Probes of IEC 61131-3:2025 language elements through STruC++ (docs/IEC61131-3.md).
//
// Each probe is a small ST source; the compiler either takes it (front end and semantic check
// pass and the C++ type-checks) or not. Nothing is run, so «takes» means the language element is
// understood, not that every detail behaves as the standard says.
//
//   node scripts/iec-probes.mjs [path to strucpp] [--markdown] [--zig=<zig.exe>] [--only=id,id]
//
// The compiler is called as Procerion calls it (the API with the standard function blocks the
// source uses, scripts/iec-standard-library.mjs). The compiler defaults to PROCERION_COMPILER, then
// .studio/toolchains/strucpp-0.8.1/node_modules/strucpp. The generated C++ is then checked with
// `zig c++ -c` (PROCERION_ZIG, or the toolchain's zig), since STruC++ lets an unknown
// function through to the C++.
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, rmSync, readdirSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const markdown = args.includes("--markdown");
const given = args.find((a) => !a.startsWith("--"));
const root = resolve(given ?? process.env.PROCERION_COMPILER ?? ".studio/toolchains/strucpp-0.8.1/node_modules/strucpp");
if (!existsSync(join(root, "dist", "index.js"))) {
  console.error(`No STruC++ at ${root}`);
  process.exit(2);
}

// The sync library (MUTEX, SEMA and their functions), as a project that uses it builds it.
const syncDir = resolve("libraries/sync/0.2.0");
const sync = readdirSync(syncDir).filter((f) => f.endsWith(".st") && f !== "Main.st").map((f) => readFileSync(join(syncDir, f), "utf8")).join("\n");

// A program around statements, with declarations.
const prog = (decl, body) => `PROGRAM P\nVAR\n${decl}\nEND_VAR\n${body}\nEND_PROGRAM\n`;

// [id, table, what, source]
const probes = [
  // A control: an unknown function must not be taken.
  ["control", "-", "Control: a function that does not exist", prog("x : INT;", "x := NO_SUCH_FUNCTION(x);")],
  ["comment-paren", "3", "Comment (* … *), nested", prog("x : INT;", "(* a (* nested *) comment *)\nx := 1;")],
  ["comment-line", "3", "Comment //", prog("x : INT;", "// line\nx := 1;")],
  ["comment-slash", "3", "Comment /* … */", prog("x : INT;", "/* block */\nx := 1;")],
  ["pragma", "4", "Pragma { … }", prog("x : INT;", "{ some pragma }\nx := 1;")],
  ["lit-int", "5", "Integer literals 16#, 2#, _", prog("x : DINT;", "x := 16#FF + 2#1010 + 1_000;")],
  ["lit-typed-time", "8", "Typed duration TIME#…, LTIME#…", prog("t : TIME;", "t := TIME#1s;")],
  ["lit-octal", "5", "Octal literal 8# (removed in 2025)", prog("x : DINT;", "x := 8#17;")],
  ["lit-typed", "5", "Typed literal INT#5", prog("x : INT;", "x := INT#5;")],
  ["lit-real-exp", "5", "Real literal with exponent", prog("x : LREAL;", "x := 1.5E3;")],
  ["lit-bool-typed", "5", "BOOL#1", prog("b : BOOL;", "b := BOOL#1;")],
  ["str-single", "6", "STRING literal with $ escapes", prog("s : STRING;", "s := 'a$Nb$27$$';")],
  ["str-double", "6", "WSTRING literal \"…\"", prog("w : WSTRING;", 'w := "abc$0041";')],
  ["str-typed", "6", "Typed STRING#'…'", prog("s : STRING;", "s := STRING#'abc';")],
  ["char", "10", "CHAR and WCHAR", prog("c : CHAR; w : WCHAR;", "c := 'a'; w := \"b\";")],
  ["ustring", "10", "USTRING (UTF-8, new in 2025)", prog("u : USTRING;", "u := 'x';")],
  ["time", "8", "Duration literals T#, TIME#", prog("t : TIME;", "t := T#1h2m3s4ms; t := TIME#5s;")],
  ["ltime", "8", "LTIME", prog("t : LTIME;", "t := LTIME#5s;")],
  ["ltime-type", "10", "LTIME type with T# literal", prog("t : LTIME;", "t := T#5s;")],
  ["date", "9", "DATE, TOD, DT literals", prog("d : DATE; t : TOD; x : DT;", "d := D#2025-05-22; t := TOD#12:00:00; x := DT#2025-05-22-12:00:00;")],
  ["ldate", "9", "LDATE, LTOD, LDT", prog("d : LDATE; t : LTOD; x : LDT;", "d := LDATE#2025-05-22;")],
  ["ldt-type", "10", "LDT and LTOD types", prog("x : LDT; t : LTOD; d : LDATE;", "")],
  ["long-conv", "22", "LTIME_TO_LINT, TIME_TO_LTIME, LDT_TO_LDATE, LT#, LTOD#, LDT#", prog("t : LTIME; s : TIME; n : LINT; x : LDT; d : LDATE; o : LTOD;", "t := LT#1ms; n := LTIME_TO_LINT(t); t := LINT_TO_LTIME(n); s := LTIME_TO_TIME(t); t := TIME_TO_LTIME(s); o := LTOD#12:00:00; x := LDT#2025-05-22-12:00:00; d := LDT_TO_LDATE(x); o := LDT_TO_LTOD(x); n := LDATE_TO_LINT(d);")],
  ["types-int", "10", "SINT … ULINT, BYTE … LWORD, REAL, LREAL", prog("a : SINT; b : USINT; c : LINT; d : ULINT; e : LWORD; f : LREAL;", "a := 1;")],
  ["string-bracket", "10", "STRING[n]", prog("s : STRING[20];", "s := 'x';")],
  ["string-paren", "10", "STRING(n)", prog("s : STRING(20);", "s := 'x';")],
  ["generic", "Fig 5", "Generic ANY_NUM in a function", "FUNCTION F : INT\nVAR_INPUT x : ANY_NUM; END_VAR\nF := 1;\nEND_FUNCTION\n" + prog("y : INT;", "y := F(x := 1);")],
  ["enum", "11", "Enumerated type", "TYPE Colour : (Red, Green, Blue); END_TYPE\n" + prog("c : Colour;", "c := Colour#Green;")],
  ["enum-dot", "11", "Enumerated value as Colour.Green (CODESYS form)", "TYPE Colour : (Red, Green, Blue); END_TYPE\n" + prog("c : Colour;", "c := Colour.Green;")],
  ["enum-plain", "11", "Enumerated value without type prefix", "TYPE Colour : (Red, Green, Blue); END_TYPE\n" + prog("c : Colour;", "c := Green;")],
  ["enum-valued", "11", "Named values with a base type", "TYPE Mode : INT (Off := 0, On := 1); END_TYPE\n" + prog("m : Mode;", "m := Mode#On;")],
  ["subrange", "11", "Subrange", "TYPE Pct : INT (0..100); END_TYPE\n" + prog("p : Pct;", "p := 50;")],
  ["array-type", "11", "Array type with initial values", "TYPE A3 : ARRAY [1..3] OF INT := [1, 2, 3]; END_TYPE\n" + prog("a : A3;", "a[2] := 5;")],
  ["struct", "11", "Structure with initial values", "TYPE S : STRUCT a : INT := 1; b : BOOL; END_STRUCT; END_TYPE\n" + prog("s : S;", "s.a := 2;")],
  ["struct-located", "11", "Structure with relative positions (AT %X…)", "TYPE S : STRUCT a AT %B0 : BYTE; END_STRUCT; END_TYPE\n" + prog("s : S;", "")],
  ["ref", "12", "REF_TO, REF(), ^, NULL", prog("x : INT; r : REF_TO INT;", "r := REF(x); r^ := 3; IF r <> NULL THEN x := 1; END_IF;")],
  ["var-init", "14", "Initial values in declarations", prog("x : INT := 5; a : ARRAY [0..1] OF INT := [2(7)];", "x := a[0];")],
  ["vla", "15", "Variable-length ARRAY [*]", "FUNCTION S : INT\nVAR_IN_OUT a : ARRAY [*] OF INT; END_VAR\nS := UPPER_BOUND(a, 1) - LOWER_BOUND(a, 1);\nEND_FUNCTION\n" + prog("b : ARRAY [0..4] OF INT; n : INT;", "n := S(b);")],
  ["constant", "13", "VAR CONSTANT", "PROGRAM P\nVAR CONSTANT k : INT := 3; END_VAR\nVAR x : INT; END_VAR\nx := k;\nEND_PROGRAM\n"],
  ["var-temp", "13", "VAR_TEMP", "PROGRAM P\nVAR_TEMP t : INT; END_VAR\nt := 1;\nEND_PROGRAM\n"],
  ["located", "16", "Directly represented %IX, %QW, %MD", prog("i AT %IX0.0 : BOOL; q AT %QW1 : WORD; m AT %MD2 : DINT;", "q := 1;")],
  ["located-star", "16", "Incomplete address AT %I* (VAR_CONFIG)", prog("i AT %I* : BOOL;", "") + "VAR_CONFIG\n  P.i AT %IX0.0 : BOOL;\nEND_VAR\n"],
  ["retain", "13", "RETAIN / NON_RETAIN", "PROGRAM P\nVAR RETAIN r : INT; END_VAR\nVAR NON_RETAIN n : INT; END_VAR\nr := n;\nEND_PROGRAM\n"],
  ["partial", "17", "Partial access .%X0, .%B1", prog("w : WORD; b : BOOL; y : BYTE;", "b := w.%X0; y := w.%B1;")],
  ["partial-short", "17", "Bit access w.3 (short form)", prog("w : WORD; b : BOOL;", "b := w.3;")],
  ["en-eno", "18", "EN/ENO on a function call", "FUNCTION F : INT\nVAR_INPUT a : INT; END_VAR\nF := a;\nEND_FUNCTION\n" + prog("y : INT; ok : BOOL;", "y := F(EN := TRUE, a := 1, ENO => ok);")],
  ["func", "19", "Function with VAR_INPUT/OUTPUT/IN_OUT", "FUNCTION F : INT\nVAR_INPUT a : INT; END_VAR\nVAR_OUTPUT o : INT; END_VAR\nVAR_IN_OUT io : INT; END_VAR\no := a; io := io + 1; F := a;\nEND_FUNCTION\n" + prog("y : INT; o : INT; io : INT;", "y := F(a := 1, o => o, io := io);")],
  ["func-void", "19", "Function without result", "FUNCTION F\nVAR_INPUT a : INT; END_VAR\nEND_FUNCTION\n" + prog("", "F(a := 1);")],
  ["call-nonformal", "20", "Non-formal call", "FUNCTION F : INT\nVAR_INPUT a, b : INT; END_VAR\nF := a + b;\nEND_FUNCTION\n" + prog("y : INT;", "y := F(1, 2);")],
  ["conv", "22", "Conversions *_TO_*", prog("i : INT; r : REAL; d : DINT; s : STRING;", "r := INT_TO_REAL(i); d := REAL_TO_DINT(r); s := INT_TO_STRING(i);")],
  ["trunc-typed", "23", "Typed TRUNC_DINT (TRUNC untyped removed?)", prog("r : REAL; d : DINT;", "d := TRUNC_DINT(r);")],
  ["trunc", "23", "TRUNC", prog("r : REAL; d : DINT;", "d := TRUNC(r);")],
  ["bcd", "24", "BCD_TO_INT / INT_TO_BCD (deprecated in 2025?)", prog("w : WORD; i : INT;", "i := WORD_BCD_TO_INT(w);")],
  ["to-bool", "24", "BYTE_TO_BOOL and similar", prog("y : BYTE; b : BOOL;", "b := BYTE_TO_BOOL(y);")],
  ["conv-time", "26", "TIME_TO_DINT, DT_TO_DATE", prog("t : TIME; d : DINT; x : DT; e : DATE;", "d := TIME_TO_DINT(t); e := DT_TO_DATE(x);")],
  ["conv-char", "27", "CHAR_TO_BYTE, STRING_TO_WSTRING", prog("c : CHAR; y : BYTE; s : STRING; w : WSTRING;", "y := CHAR_TO_BYTE(c); w := STRING_TO_WSTRING(s);")],
  ["str-bytes", "Fig 13–14", "STRING to ARRAY OF BYTE and back", prog("s : STRING; a : ARRAY [0..9] OF BYTE;", "a := STRING_TO_ARRAY_OF_BYTE(s); s := ARRAY_OF_BYTE_TO_STRING(a);")],
  ["wstr-bytes", "Fig 13–14", "WSTRING to ARRAY OF BYTE and back", prog("w : WSTRING; a : ARRAY [1..8] OF BYTE; n : INT;", "a := WSTRING_TO_ARRAY_OF_BYTE(w); w := ARRAY_OF_BYTE_TO_WSTRING(a); n := LEN(w);")],
  ["ustr-bytes", "Fig 13–14", "USTRING to ARRAY OF BYTE and back", prog("u : USTRING; a : ARRAY [0..9] OF BYTE;", "a := USTRING_TO_ARRAY_OF_BYTE(u); u := ARRAY_OF_BYTE_TO_USTRING(a);")],
  ["math", "28", "ABS SQRT LN LOG EXP SIN … ATAN2", prog("r : LREAL;", "r := ABS(r) + SQRT(r) + LN(r) + LOG(r) + EXP(r) + SIN(r) + COS(r) + TAN(r) + ASIN(r) + ACOS(r) + ATAN(r) + ATAN2(r, r);")],
  ["arith", "29", "ADD MUL SUB DIV MOD EXPT MOVE", prog("a : INT; r : REAL;", "a := ADD(a, 1, 2); a := MUL(a, 2); a := MOD(a, 3); r := EXPT(r, 2); a := MOVE(a);")],
  ["shift", "30", "SHL SHR ROL ROR", prog("w : WORD;", "w := SHL(w, 1) OR SHR(w, 1) OR ROL(w, 2) OR ROR(w, 2);")],
  ["bitwise", "31", "AND OR XOR NOT (functions)", prog("w : WORD;", "w := AND(w, 1); w := NOT(w);")],
  ["select", "32", "SEL MAX MIN LIMIT MUX", prog("a : INT;", "a := SEL(TRUE, 1, 2) + MAX(1, 2, 3) + MIN(1, 2) + LIMIT(0, a, 9) + MUX(1, 4, 5, 6);")],
  ["compare", "33", "GT GE EQ LE LT NE (functions)", prog("b : BOOL;", "b := GT(3, 2, 1) AND NE(1, 2);")],
  ["string-fn", "34", "LEN LEFT RIGHT MID CONCAT INSERT DELETE REPLACE FIND", prog("s : STRING; i : INT;", "i := LEN(s); s := LEFT(s, 1); s := MID(s, 1, 2); s := CONCAT(s, 'a', 'b'); s := INSERT(s, 'x', 1); s := DELETE(s, 1, 1); s := REPLACE(s, 'y', 1, 1); i := FIND(s, 'a');")],
  ["concat-2", "34", "CONCAT with two inputs", prog("s : STRING;", "s := CONCAT(s, 'a');")],
  ["string-edit", "34", "LEFT RIGHT MID INSERT DELETE REPLACE FIND LEN", prog("s : STRING; i : INT;", "i := LEN(s); s := LEFT(s, 1); s := RIGHT(s, 1); s := MID(s, 1, 2); s := INSERT(s, 'x', 1); s := DELETE(s, 1, 1); s := REPLACE(s, 'y', 1, 1); i := FIND(s, 'a');")],
  ["len-max", "34", "LEN_MAX (2025?)", prog("s : STRING[10]; i : INT;", "i := LEN_MAX(s);")],
  ["time-fn", "35", "ADD_TIME, SUB_DT_DT, MUL_TIME", prog("t : TIME; x, y : DT;", "t := ADD_TIME(t, T#1s); t := SUB_DT_DT(x, y); t := MUL_TIME(t, 2);")],
  ["add-time", "35", "ADD_TIME", prog("t : TIME;", "t := ADD_TIME(t, T#1s);")],
  ["mul-time", "35", "MUL_TIME, DIV_TIME", prog("t : TIME;", "t := MUL_TIME(t, 2); t := DIV_TIME(t, 2);")],
  ["sub-dt", "35", "SUB_DT_DT, ADD_DT_TIME", prog("t : TIME; x, y : DT;", "t := SUB_DT_DT(x, y); x := ADD_DT_TIME(x, T#1s);")],
  ["time-op", "35", "TIME arithmetic with operators", prog("t : TIME; x : DT;", "t := t + T#1s; x := x + T#1h; t := t * 2;")],
  ["concat-split", "36", "CONCAT_DATE_TOD, SPLIT_DT, DAY_OF_WEEK", prog("d : DATE; t : TOD; x : DT; n : INT;", "x := CONCAT_DATE_TOD(d, t); n := DAY_OF_WEEK(d);")],
  ["concat-dt", "36", "CONCAT_DATE_TOD", prog("d : DATE; t : TOD; x : DT;", "x := CONCAT_DATE_TOD(d, t);")],
  ["split-dt", "36", "SPLIT_DATE (outputs)", prog("d : DATE; y, m, n : INT;", "SPLIT_DATE(d, y, m, n);")],
  ["endian", "37", "TO_BIG_ENDIAN, FROM_LITTLE_ENDIAN", prog("d : DINT;", "d := TO_BIG_ENDIAN(d);")],
  ["enum-fn", "38", "Functions of enumerated types (SEL/MUX/compare)", "TYPE Colour : (A, B, D); END_TYPE\n" + prog("c : Colour; b : BOOL;", "c := SEL(TRUE, Colour#A, Colour#B); b := c = Colour#B;")],
  ["is-valid", "39", "IS_VALID", prog("r : REAL; b : BOOL;", "b := IS_VALID(r);")],
  ["assert", "40", "ASSERT (2025)", prog("x : INT;", "ASSERT(x = 0);")],
  ["fb", "41", "Function block with VAR_INPUT/OUTPUT/IN_OUT, R_EDGE", "FUNCTION_BLOCK FB\nVAR_INPUT go : BOOL R_EDGE; END_VAR\nVAR_OUTPUT n : INT; END_VAR\nIF go THEN n := n + 1; END_IF;\nEND_FUNCTION_BLOCK\n" + prog("f : FB;", "f(go := TRUE);")],
  ["fb-edge-kw", "41", "R_EDGE / F_EDGE on an input", "FUNCTION_BLOCK FB\nVAR_INPUT a : BOOL R_EDGE; b : BOOL F_EDGE; END_VAR\nEND_FUNCTION_BLOCK\n" + prog("f : FB;", "f(a := TRUE, b := FALSE);")],
  ["fb-access", "43", "FB output read and call", "FUNCTION_BLOCK FB\nVAR_OUTPUT q : BOOL; END_VAR\nq := TRUE;\nEND_FUNCTION_BLOCK\n" + prog("f : FB; b : BOOL;", "f(); b := f.q; f(q => b);")],
  ["std-fb", "44-47", "SR RS R_TRIG F_TRIG CTU CTD CTUD TON TOF TP", prog("a : SR; b : RS; c : R_TRIG; d : F_TRIG; e : CTU; f : CTD; g : CTUD; h : TON; i : TOF; j : TP;", "h(IN := TRUE, PT := T#1s); e(CU := TRUE, PV := 3);")],
  ["program", "48", "PROGRAM with VAR_INPUT/OUTPUT", "PROGRAM P\nVAR_INPUT a : INT; END_VAR\nVAR_OUTPUT b : INT; END_VAR\nb := a;\nEND_PROGRAM\n"],
  ["class", "49", "CLASS with METHOD", "CLASS Counter\nVAR x : INT; END_VAR\nMETHOD PUBLIC Inc\nx := x + 1;\nEND_METHOD\nEND_CLASS\n" + prog("c : Counter;", "c.Inc();")],
  ["class-extends", "49", "CLASS EXTENDS, IMPLEMENTS, ABSTRACT, FINAL", "INTERFACE IShape\nMETHOD Area : REAL\nEND_METHOD\nEND_INTERFACE\nCLASS ABSTRACT Shape IMPLEMENTS IShape\nMETHOD PUBLIC ABSTRACT Area : REAL\nEND_METHOD\nEND_CLASS\nCLASS FINAL Square EXTENDS Shape\nVAR PUBLIC Side : REAL; END_VAR\nMETHOD PUBLIC Area : REAL\nArea := Side * Side;\nEND_METHOD\nEND_CLASS\n" + prog("q : Square; s : IShape; a : REAL;", "q.Side := 2.0; s := q; a := s.Area();")],
  ["fb-method", "54", "FUNCTION_BLOCK with METHOD and THIS", "FUNCTION_BLOCK FB\nVAR x : INT; END_VAR\nMETHOD PUBLIC Inc : INT\nTHIS.x := THIS.x + 1; Inc := x;\nEND_METHOD\nEND_FUNCTION_BLOCK\n" + prog("f : FB; n : INT;", "n := f.Inc();")],
  ["fb-extends", "54", "EXTENDS, OVERRIDE, SUPER()", "FUNCTION_BLOCK A\nMETHOD PUBLIC M : INT\nM := 1;\nEND_METHOD\nEND_FUNCTION_BLOCK\nFUNCTION_BLOCK B EXTENDS A\nMETHOD PUBLIC OVERRIDE M : INT\nM := SUPER.M() + 1;\nEND_METHOD\nEND_FUNCTION_BLOCK\n" + prog("x : B; n : INT;", "n := x.M();")],
  ["fb-super-body", "Fig 24", "SUPER() calls the base body", "FUNCTION_BLOCK A\nVAR n : INT; END_VAR\nn := n + 1;\nEND_FUNCTION_BLOCK\nFUNCTION_BLOCK B EXTENDS A\nSUPER();\nEND_FUNCTION_BLOCK\n" + prog("x : B;", "x();")],
  ["fb-abstract", "54", "ABSTRACT and FINAL", "FUNCTION_BLOCK ABSTRACT A\nMETHOD PUBLIC ABSTRACT M : INT\nEND_METHOD\nEND_FUNCTION_BLOCK\nFUNCTION_BLOCK FINAL B EXTENDS A\nMETHOD PUBLIC M : INT\nM := 2;\nEND_METHOD\nEND_FUNCTION_BLOCK\n" + prog("b : B;", "")],
  ["access", "49", "PROTECTED / PRIVATE / INTERNAL", "FUNCTION_BLOCK FB\nMETHOD PRIVATE A\nEND_METHOD\nMETHOD PROTECTED B\nEND_METHOD\nMETHOD INTERNAL C\nEND_METHOD\nEND_FUNCTION_BLOCK\n" + prog("f : FB;", "")],
  ["interface", "52", "INTERFACE and IMPLEMENTS, interface variable", "INTERFACE IThing\nMETHOD M : INT\nEND_METHOD\nEND_INTERFACE\nFUNCTION_BLOCK FB IMPLEMENTS IThing\nMETHOD PUBLIC M : INT\nM := 1;\nEND_METHOD\nEND_FUNCTION_BLOCK\n" + prog("f : FB; i : IThing; n : INT;", "i := f; n := i.M();")],
  ["property", "54", "PROPERTY with GET and SET", "FUNCTION_BLOCK FB\nVAR v : INT; END_VAR\nPROPERTY PUBLIC Value : INT\nGET\nValue := v;\nEND_GET\nSET\nv := Value;\nEND_SET\nEND_PROPERTY\nEND_FUNCTION_BLOCK\n" + prog("f : FB; n : INT;", "f.Value := 3; n := f.Value;")],
  ["attempt", "53", "Assignment attempt ?=", "INTERFACE I\nEND_INTERFACE\nINTERFACE J\nEND_INTERFACE\n" + prog("x : I; y : J;", "y ?= x;")],
  ["attempt-ref", "53", "Assignment attempt ?= to a reference of a block type", "INTERFACE IThing\nEND_INTERFACE\nFUNCTION_BLOCK FB IMPLEMENTS IThing\nEND_FUNCTION_BLOCK\n" + prog("f : FB; i : IThing; r : REF_TO FB; ok : BOOL;", "i := f; r ?= i; ok := r <> NULL;")],
  ["sfc-text", "55-62", "SFC in text (STEP, TRANSITION, ACTION)", "PROGRAM P\nVAR a : BOOL; END_VAR\nINITIAL_STEP S1 : A1(N); END_STEP\nSTEP S2 : END_STEP\nTRANSITION FROM S1 TO S2 := a; END_TRANSITION\nACTION A1 : a := TRUE; END_ACTION\nEND_PROGRAM\n"],
  ["config", "63", "CONFIGURATION, RESOURCE, TASK, PROGRAM WITH", prog("x : INT;", "x := 1;") + "CONFIGURATION C\nRESOURCE R ON PLC\nTASK T(INTERVAL := T#10ms, PRIORITY := 1);\nPROGRAM I WITH T : P;\nEND_RESOURCE\nEND_CONFIGURATION\n"],
  ["config-single", "64", "Event task (SINGLE)", "VAR_GLOBAL e : BOOL; END_VAR\n" + prog("x : INT;", "x := 1;") + "CONFIGURATION C\nRESOURCE R ON PLC\nTASK T(SINGLE := e, PRIORITY := 1);\nPROGRAM I WITH T : P;\nEND_RESOURCE\nEND_CONFIGURATION\n"],
  ["var-access", "63", "VAR_ACCESS and VAR_CONFIG", prog("x : INT;", "x := x + 1;") + "CONFIGURATION C\nVAR_CONFIG R.I.x : INT := 5; END_VAR\nVAR_ACCESS a : R.I.x : INT READ_ONLY; END_VAR\nRESOURCE R ON PLC\nTASK T(INTERVAL := T#10ms, PRIORITY := 1);\nPROGRAM I WITH T : P;\nEND_RESOURCE\nEND_CONFIGURATION\n"],
  ["mutex", "65", "MUTEX with LOCK/UNLOCK (2025, library sync 0.2.0)", sync + prog("m : MUTEX; b : BOOL;", "IF LOCK(m) THEN b := UNLOCK(m); END_IF;")],
  ["sema", "66", "SEMA with ACQUIRE/RELEASE (2025, library sync 0.2.0)", sync + prog("s : SEMA; b : BOOL;", "s(INIT := 2); IF ACQUIRE(s) THEN b := RELEASE(s); END_IF;")],
  ["namespace", "67", "NAMESPACE", "NAMESPACE Lib\nFUNCTION F : INT\nF := 1;\nEND_FUNCTION\nEND_NAMESPACE\n" + prog("y : INT;", "y := Lib.F();")],
  ["using", "69", "USING", "NAMESPACE Lib\nFUNCTION F : INT\nF := 1;\nEND_FUNCTION\nEND_NAMESPACE\nUSING Lib;\n" + prog("y : INT;", "y := F();")],
  ["endian-all", "37", "TO_/FROM_ BIG/LITTLE_ENDIAN on DINT, WORD, REAL", prog("d : DINT; w : WORD; r : REAL;", "d := TO_BIG_ENDIAN(d); w := FROM_BIG_ENDIAN(w); r := TO_LITTLE_ENDIAN(r); d := FROM_LITTLE_ENDIAN(d);")],
  ["is-valid-bcd", "39", "IS_VALID_BCD", prog("w : WORD; b : BOOL;", "b := IS_VALID_BCD(w);")],
  ["trunc-all", "23", "TRUNC_SINT … TRUNC_ULINT", prog("r : LREAL; a : SINT; b : INT; c : LINT; d : USINT; e : UINT; f : UDINT; g : ULINT;", "a := TRUNC_SINT(r); b := TRUNC_INT(r); c := TRUNC_LINT(r); d := TRUNC_USINT(r); e := TRUNC_UINT(r); f := TRUNC_UDINT(r); g := TRUNC_ULINT(r);")],
  ["time-more", "35", "ADD_TOD_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME", prog("t : TIME; tod : TOD; d1, d2 : DATE; x : DT;", "tod := ADD_TOD_TIME(tod, T#1h); t := SUB_DATE_DATE(d1, d2); tod := SUB_TOD_TIME(tod, T#1s); t := SUB_TOD_TOD(tod, tod); x := SUB_DT_TIME(x, T#1m);")],
  ["concat-parts", "36", "CONCAT_DATE, CONCAT_TOD, CONCAT_DT", prog("d : DATE; t : TOD; x : DT;", "d := CONCAT_DATE(2025, 5, 22); t := CONCAT_TOD(12, 30, 0, 0); x := CONCAT_DT(2025, 5, 22, 12, 30, 0, 0);")],
  ["split-all", "36", "SPLIT_TOD, SPLIT_DT, DAY_OF_WEEK", prog("t : TOD; x : DT; d : DATE; y, mo, dd, h, mi, s, ms : INT; w : INT;", "SPLIT_TOD(t, h, mi, s, ms); SPLIT_DT(x, y, mo, dd, h, mi, s, ms); w := DAY_OF_WEEK(d);")],
  ["assert-if", "40", "ASSERT as a statement and in an expression", prog("x : INT; ok : BOOL;", "ASSERT(x >= 0); ok := ASSERT(x < 100) AND ok;")],
  ["st-ops", "70", "Operators ** & = <> AND_THEN?", prog("r : REAL; b : BOOL; w : WORD;", "r := 2.0 ** 3.0; b := TRUE & FALSE; w := w AND 16#F;")],
  ["st-statements", "71", "IF CASE FOR WHILE REPEAT EXIT RETURN", prog("i : INT; n : INT;", "FOR i := 1 TO 10 BY 2 DO IF i = 5 THEN EXIT; END_IF; END_FOR;\nCASE n OF 1, 2: n := 0; 3..5: n := 1; ELSE n := 2; END_CASE;\nWHILE n < 3 DO n := n + 1; END_WHILE;\nREPEAT n := n - 1; UNTIL n <= 0 END_REPEAT;\nRETURN;")],
  ["st-continue", "71", "CONTINUE", prog("i : INT;", "FOR i := 1 TO 3 DO CONTINUE; END_FOR;")],
  ["st-empty", "71", "Empty statement ;", prog("x : INT;", ";")],
  ["bcd-all", "24", "INT_TO_BCD_WORD, BYTE_BCD_TO_USINT, DWORD_BCD_TO_DINT", prog("w : WORD; b : BYTE; d : DWORD; i : INT; u : USINT; n : DINT;", "w := INT_TO_BCD_WORD(i); u := BYTE_BCD_TO_USINT(b); n := DWORD_BCD_TO_DINT(d);")],
  ["concat-many", "34", "CONCAT with four arguments", prog("s : STRING;", "s := CONCAT('a', 'b', 'c', 'd');")],
  ["edge-use", "41", "R_EDGE input read in the body", "FUNCTION_BLOCK FB\nVAR_INPUT go : BOOL R_EDGE; stop : BOOL F_EDGE; END_VAR\nVAR_OUTPUT n : INT; END_VAR\nIF go THEN n := n + 1; END_IF;\nIF stop THEN n := 0; END_IF;\nEND_FUNCTION_BLOCK\n" + prog("f : FB;", "f(go := TRUE, stop := FALSE);")],
  ["st-call-fb", "71", "FB call with output assignment =>", "FUNCTION_BLOCK FB\nVAR_OUTPUT q : INT; END_VAR\nq := 1;\nEND_FUNCTION_BLOCK\n" + prog("f : FB; n : INT;", "f(q => n);")],
];

const zig = resolve(args.find((a) => a.startsWith("--zig="))?.slice(6) ?? process.env.PROCERION_ZIG ?? ".studio/toolchains/zig-0.17.1/zig-x86_64-windows-0.17.1/zig.exe");
const checkCpp = existsSync(zig);
const { compile, getVersion } = await import(pathToFileURL(join(root, "dist", "index.js")));
const { standardSources } = await import(pathToFileURL(resolve("scripts/iec-standard-library.mjs")));
// The forms Procerion rewrites before STruC++ 0.8.1 sees them (scripts/st-rewrite.mjs, Studio 0.999.179).
const { rewriteSourceMapped } = await import(pathToFileURL(resolve("scripts/st-rewrite.mjs")));
const include = join(root, "src", "runtime", "include");
// The standard functions Procerion adds, included first as its toolchain does (runtime v0.32.1).
const abi = resolve("crates/procerion-runtime/abi");
const work = mkdtempSync(join(tmpdir(), "iec-probes-"));
const only = args.find((a) => a.startsWith("--only="))?.slice(7).split(",");
const results = [];
for (const [id, table, what, written] of probes) {
  if (only && !only.includes(id)) continue;
  const rewritten = getVersion() === "0.7.0" ? { text: written, errors: [] } : rewriteSourceMapped(written);
  const source = rewritten.text;
  let ok = false;
  let reason = "";
  try {
    if (rewritten.errors.length) throw Error(rewritten.errors[0].message);
    const result = compile(source, { additionalSources: standardSources(root, source) });
    if (!result.success) {
      reason = (result.errors?.[0]?.message ?? "compile failed").split("\n")[0];
    } else if (!checkCpp) {
      ok = true;
    } else {
      // The C++ must also hold together: a function STruC++ does not know passes its front end.
      const dir = join(work, id);
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, "generated.hpp"), result.headerCode);
      const files = result.cppFiles.map((file) => {
        writeFileSync(join(dir, file.name), file.content);
        return join(dir, file.name);
      });
      // Compiled to an object file (-fsyntax-only fails to rename its output on Windows), one file at a time, with its own cache (the user cache may sit on a path with spaces).
      // A relative cache shared by the probes: an absolute one fails to rename its files on Windows.
      const env = { ...process.env, ZIG_LOCAL_CACHE_DIR: "zc", ZIG_GLOBAL_CACHE_DIR: "zc" };
      const runs = files.map((file) => spawnSync(zig, ["c++", "-std=c++17", "-I", id, "-I", include, "-I", abi, "-include", "procerion_std.hpp", "-c", file, "-o", file + ".o"], { encoding: "utf8", env, cwd: work }));
      const run = runs.find((r) => r.status !== 0) ?? runs[0] ?? { status: 0, stderr: "" };
      ok = run.status === 0;
      if (!ok) reason = "C++: " + ((run.stderr.split("\n").find((l) => / error: /.test(l)) ?? run.stderr.split("\n")[0] ?? "").replace(/^.*? error: /, ""));
    }
  } catch (error) {
    reason = String(error.message ?? error).split("\n")[0];
  }
  results.push({ id, table, what, ok, reason: reason.slice(0, 140) });
}
rmSync(work, { recursive: true, force: true });
console.error(`STruC++ ${getVersion()}${checkCpp ? ", C++ checked with " + zig : ", C++ not checked (no zig)"}`);

if (markdown) {
  console.log("| Probe | Table | Element | STruC++ |\n|---|---|---|---|");
  for (const r of results) console.log(`| \`${r.id}\` | ${r.table} | ${r.what} | ${r.ok ? "takes it" : "no: " + r.reason.replace(/\|/g, "/")} |`);
} else {
  for (const r of results) console.log(`${r.ok ? "OK  " : "NO  "} ${r.id.padEnd(16)} T${r.table.padEnd(6)} ${r.what}${r.ok ? "" : "  — " + r.reason}`);
  console.log(`\n${results.filter((r) => r.ok).length} of ${results.length} taken`);
}
