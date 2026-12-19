// Optional offline C++ execution test using separately installed toolchains.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';

const compiler=process.env.PROCERION_COMPILER;
const cxx=process.env.PROCERION_CXX;
test('generated task executes ordered calls with independent program state offline', {skip:!compiler || !cxx, timeout:120000}, () => {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'procerion-native-task-'));
  try {
    const original=fs.readFileSync('examples/st/task-order.st','utf8');
    const identities=[];
    for (const reverse of [false,true]) {
      const output=path.join(root,reverse?'reverse':'forward');
      const input=path.join(root,reverse?'reverse.st':'forward.st');
      const source=reverse ? original.replace('PROGRAM First WITH MainTask : AppendOne;', 'PROGRAM SwapMarker WITH MainTask : AppendOne;').replace('PROGRAM Last WITH MainTask : AppendOne;', 'PROGRAM First WITH MainTask : AppendOne;').replace('PROGRAM SwapMarker WITH MainTask : AppendOne;', 'PROGRAM Last WITH MainTask : AppendOne;') : original;
      fs.writeFileSync(input,source);
      const generated=spawnSync(process.execPath,['scripts/compile-openplc.mjs',compiler,input,output],{encoding:'utf8',timeout:15000});
      assert.equal(generated.status,0,generated.stderr);
      const executed=spawnSync(process.execPath,['scripts/run-native-check.mjs',output,'scripts/task-native-harness.cpp',...(reverse?['reverse']:[])],{encoding:'utf8',timeout:60000});
      assert.equal(executed.status,0,`${executed.error?.message || ''}\n${executed.stderr}`);
      assert.deepEqual(JSON.parse(executed.stdout),{scans:6,first_runs:7,last_runs:6,reverse});
      identities.push(JSON.parse(fs.readFileSync(path.join(output,'debug-map.json'),'utf8')).md5);
    }
    assert.notEqual(identities[0],identities[1]);
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
});
