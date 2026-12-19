import test from 'node:test';
import assert from 'node:assert/strict';
import {locate, report} from './compiler-diagnostics.mjs';
test('compiler locations map to GVL and entry source across CRLF', () => {
  const source = '(* @procerion-source {"source":"GVL","object":2} *)\r\nVAR_GLOBAL\r\nMotor :\r\nEND_VAR\r\n(* @procerion-source {"source":"Main","object":null} *)\r\nPROGRAM Main\r\nEND_PROGRAM';
  const issue = locate(source, {line:4,column:1,message:'Unexpected END_VAR'});
  assert.equal(issue.source,'GVL');
  assert.equal(issue.line,3);
  assert.equal(issue.object,2);
  assert.equal(issue.code_line,'END_VAR');
  assert.equal(locate(source,{line:7}).line,2);
  const output = report(source,[{line:4,column:1,message:'Unexpected END_VAR',suggestion:'Declare a datatype'}]);
  assert.ok(output.includes('GVL:3:1: Unexpected END_VAR'));
  assert.ok(output.includes('Hint: Declare a datatype'));
  assert.ok(output.includes('PROCERION_DIAGNOSTIC '));
});

test('UTF-16 compiler columns convert to editor character columns', () => {
  assert.equal(locate('😀 x',{line:1,column:4}).column,3);
});

test('unsupported inline STRUCT gets actionable help at the original source location', () => {
  const source='(* @procerion-source {"source":"Main","object":null} *)\r\nPROGRAM Main\r\nVAR\r\n    State : STRUCT\r\nEND_VAR';
  const error={line:4,column:13,message:"Expected datatype after ':' while parsing a variable declaration."};
  const issue=locate(source,error);
  assert.equal(issue.source,'Main');
  assert.equal(issue.line,3);
  assert.equal(issue.column,13);
  assert.ok(issue.message.startsWith('Inline STRUCT declarations are not supported'));
  assert.ok(issue.suggestion.includes('State : TState'));
  assert.ok(report(source,[error]).includes('Hint: Create named DUT types'));
  assert.ok(locate(source,{...error,message:'Unexpected `STRUCT` after `:` while parsing a variable declaration.'}).message.startsWith('Inline STRUCT'));
  const unrelated=locate(source,{...error,message:'Unknown datatype'});
  assert.equal(unrelated.message,'Unknown datatype');
  assert.equal(unrelated.suggestion,undefined);
  assert.equal(locate('State : MyType',{...error,line:1,column:9}).message,error.message);
});

test('unsupported UNION points to its DUT without hiding other errors', () => {
  const source='(* @procerion-source {"source":"DUT_1","object":3} *)\r\nTYPE DUT_1 :\r\nUNION\r\n    Raw : DWORD;\r\n    Value : REAL;\r\nEND_UNION\r\nEND_TYPE';
  const error={line:3,column:1,message:"Undefined type 'UNION' in type alias 'DUT_1'"};
  const issue=locate(source,error);
  assert.equal(issue.source,'DUT_1'); assert.equal(issue.object,3); assert.equal(issue.line,2); assert.equal(issue.column,1);
  assert.ok(issue.message.startsWith('UNION data types are not supported'));
  assert.ok(issue.suggestion.includes('shared storage'));
  const output=report(source,[error,{line:7,column:1,message:'Independent error'}]);
  assert.ok(output.includes('DUT_1:2:1: UNION')); assert.ok(output.includes('Independent error'));
  assert.ok(locate(source.replace('UNION','union').replace('END_UNION','end_union'),error).message.startsWith('UNION data types'));
});
test('UNION guidance ignores terminators inside comments and text and stops at object end', () => {
  const message="Undefined type 'UNION' in type alias 'TValue'";
  for(const tail of ["; (* END_UNION *) END_TYPE", "; // END_UNION\nEND_TYPE", "; 'END_UNION' END_TYPE", '; "END_UNION" END_TYPE', '; END_TYPE TYPE Other: UNION END_UNION END_TYPE', '; (* outer (* END_UNION *) comment *) END_TYPE']) {
    const source='TYPE TValue : UNION'+tail;
    const issue=locate(source,{line:1,column:15,message});
    assert.equal(issue.message,message,tail); assert.equal(issue.suggestion,undefined);
  }
  const source='TYPE TValue : UNION (* outer (* nested *) comment *) Raw:DWORD; END_UNION END_TYPE';
  assert.ok(locate(source,{line:1,column:15,message}).message.startsWith('UNION data types'));
  assert.equal(locate(source,{line:1,column:15,message:'Another diagnostic'}).message,'Another diagnostic');
});
