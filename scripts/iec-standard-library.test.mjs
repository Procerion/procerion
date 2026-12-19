import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {usesStandardLibrary} from './iec-standard-library.mjs';

test('standard FB detection ignores comments, strings and longer identifiers', () => {
  for (const source of ["// TON\nPROGRAM Main", "(* outer (* CTUD *) R_TRIG *)", "'TON'", '"CTUD"', "'escaped $' TON'", "'double '' CTUD'", 'MyTON CTUD_EXTRA MySR RS_EXTRA', "(* SR RS *) 'SR'"]) assert.equal(usesStandardLibrary(source), false, source);
  for (const type of ['SR','RS','TON','TOF','TP','R_TRIG','F_TRIG','CTU','CTD','CTUD', ...['CTU','CTD','CTUD'].flatMap(base=>['DINT','LINT','UDINT','ULINT'].map(type=>`${base}_${type}`))]) assert.equal(usesStandardLibrary(`VAR Instance:${type.toLowerCase()}; END_VAR`), true, type);
});

test('real build bridge compiles standalone counter variants and edge detectors', {skip:!process.env.PROCERION_COMPILER, timeout:30000}, () => {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'procerion-iec-'));
  try {
    for (const type of ['SR','RS','CTUD','CTU_DINT','CTD_ULINT','CTUD_LINT','R_TRIG','F_TRIG']) {
      const input=path.join(root,`${type}.st`);
      const output=path.join(root,type);
      const latch=type==='SR'||type==='RS';
      const call=type==='SR'?'Instance(S1:=TRUE,R:=FALSE);':type==='RS'?'Instance(S:=TRUE,R1:=FALSE);':'';
      fs.writeFileSync(input,`PROGRAM Main\nVAR Instance:${type}; Result:BOOL; END_VAR\n${call}\nResult:=Instance.Q;\nEND_PROGRAM`.replace('Instance.Q;',latch?'Instance.Q1;':type.startsWith('CTUD')?'Instance.QU;':'Instance.Q;'));
      const build=spawnSync(process.execPath,['scripts/compile-openplc.mjs',process.env.PROCERION_COMPILER,input,output],{encoding:'utf8',timeout:10000});
      assert.equal(build.status,0,`${type}: ${build.stderr}`);
      const map=JSON.parse(fs.readFileSync(path.join(output,'debug-map.json'),'utf8'));
      assert.ok(map.leaves.some(leaf=>leaf.path==='MAININSTANCE.RESULT'),type);
      assert.ok(fs.existsSync(path.join(output,'generated.hpp')));
    }
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
});
