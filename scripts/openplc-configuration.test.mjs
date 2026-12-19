import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {identifiers} from './st-source-scan.mjs';
import {prepareSource} from './openplc-configuration.mjs';

test('configuration detection ignores quoted keywords and nested comments without changing original source', () => {
  for (const source of [
    "PROGRAM Main VAR Text:STRING:='PROGRAM Ghost CONFIGURATION Fake'; END_VAR END_PROGRAM",
    'PROGRAM (* header comment *) Main END_PROGRAM',
    '(* outer (* nested *) PROGRAM Ghost CONFIGURATION Fake *)\r\nprogram Main end_program',
    'PROGRAM Main VAR Text:STRING:=\'// PROGRAM Ghost (* CONFIGURATION *)\'; END_VAR END_PROGRAM'
  ]) {
    const built=prepareSource(source,250,'LabCycle');
    assert.ok(built.startsWith(source+'\nCONFIGURATION Config0'));
    assert.ok(built.includes('PROGRAM LabCycle WITH MainTask : Main;'));
  }
  const explicit='PROGRAM Main END_PROGRAM\nCONFIGURATION Actual END_CONFIGURATION';
  assert.equal(prepareSource(explicit,100,'LabCycle'),explicit);
  assert.deepEqual([...identifiers("'escaped $' PROGRAM Ghost' (* nested (* x *) CONFIGURATION *) PROGRAM Main")],['PROGRAM','Main']);
  assert.deepEqual([...identifiers("'doubled '' CONFIGURATION Ghost' PROGRAM Main")],['PROGRAM','Main']);
  assert.throws(()=>prepareSource('PROGRAM A END_PROGRAM PROGRAM B END_PROGRAM',100,'LabCycle'),/exactly one PROGRAM/);
});

test('real compiler builds strings with configuration keywords and commented program headers', {skip:!process.env.PROCERION_COMPILER,timeout:15000}, () => {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'procerion-config-scan-'));
  try {
    const sources=[
      "PROGRAM Main VAR Message:STRING:='PROGRAM Ghost CONFIGURATION Fake'; Count:INT; END_VAR Count:=Count+1; END_PROGRAM",
      '(* outer (* nested *) PROGRAM Ghost CONFIGURATION Fake *) PROGRAM (* comment *) Main VAR Count:INT; END_VAR Count:=Count+1; END_PROGRAM'
    ];
    for (const [index,source] of sources.entries()) {
      const file=path.join(root,`${index}.st`),output=path.join(root,`out-${index}`);
      fs.writeFileSync(file,source);
      const build=spawnSync(process.execPath,['scripts/compile-openplc.mjs',process.env.PROCERION_COMPILER,file,output,'90','LabCycle'],{encoding:'utf8',timeout:10000});
      assert.equal(build.status,0,build.stderr);
      const map=JSON.parse(fs.readFileSync(path.join(output,'debug-map.json'),'utf8'));
      assert.ok(map.leaves.some(leaf=>leaf.path==='LABCYCLE.COUNT'));
    }
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
});
