import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';

test('task interval reaches generated scheduler, changes identity, and honors explicit configuration', {skip:!process.env.PROCERION_COMPILER, timeout:30000}, () => {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'procerion-task-'));
  try {
    const file=path.join(root,'Main.st');
    const program='PROGRAM Main VAR Count:INT; END_VAR Count:=Count+1; END_PROGRAM';
    fs.writeFileSync(file,program);
    const build=(interval, suffix, instance='MainInstance', task='MainTask')=> {
      const output=path.join(root,suffix);
      const result=spawnSync(process.execPath,['scripts/compile-openplc.mjs',process.env.PROCERION_COMPILER,file,output,String(interval),instance,task],{encoding:'utf8',timeout:10000});
      return {result,output};
    };
    const identities=[];
    for (const interval of [25,250]) {
      const {result,output}=build(interval,`period-${interval}`);
      assert.equal(result.status,0,result.stderr);
      const code=fs.readdirSync(output).filter(name=>name.endsWith('.cpp')).map(name=>fs.readFileSync(path.join(output,name),'utf8')).join('\n');
      assert.ok(code.includes(`TaskInstance("MAINTASK", ${interval*1000000}LL`),code);
      identities.push(JSON.parse(fs.readFileSync(path.join(output,'debug-map.json'),'utf8')).md5);
    }
    assert.notEqual(identities[0],identities[1]);
    for (const invalid of [0,60001,'2.5','oops']) {
      const {result,output}=build(invalid,`invalid-${invalid}`);
      assert.notEqual(result.status,0);
      assert.match(result.stderr,/Task interval must/);
      assert.equal(fs.existsSync(output),false);
    }
    const renamed=build(25,'renamed','MotorCycle');
    assert.equal(renamed.result.status,0,renamed.result.stderr);
    const renamedMap=JSON.parse(fs.readFileSync(path.join(renamed.output,'debug-map.json'),'utf8'));
    assert.ok(renamedMap.leaves.some(leaf=>leaf.path==='MOTORCYCLE.COUNT'));
    assert.ok(!renamedMap.leaves.some(leaf=>leaf.path.startsWith('MAININSTANCE.')));
    assert.notEqual(renamedMap.md5,identities[0]);
    for (const name of ['','1Bad','Bad name','Motor\n','Bad;END_CONFIGURATION','x'.repeat(65)]) {
      const invalid=build(25,`invalid-name-${name.length}`,name);
      assert.notEqual(invalid.result.status,0);
      assert.match(invalid.result.stderr,/Invalid program instance name/);
      assert.equal(fs.existsSync(invalid.output),false);
    }
    const named=build(25,'named-task','MotorCycle','FastTask');
    assert.equal(named.result.status,0,named.result.stderr);
    const namedMap=JSON.parse(fs.readFileSync(path.join(named.output,'debug-map.json'),'utf8'));
    assert.notEqual(namedMap.md5,renamedMap.md5);
    const namedCode=fs.readdirSync(named.output).filter(name=>name.endsWith('.cpp')).map(name=>fs.readFileSync(path.join(named.output,name),'utf8')).join('\n');
    assert.ok(namedCode.includes('TaskInstance("FASTTASK", 25000000LL'));
    assert.ok(namedMap.leaves.some(leaf=>leaf.path==='MOTORCYCLE.COUNT'));
    for (const task of ['','1Bad','Bad name','Fast\n','T'.repeat(65)]) {
      const invalid=build(25,`invalid-task-${task.length}`,'MotorCycle',task);
      assert.notEqual(invalid.result.status,0);
      assert.match(invalid.result.stderr,/Invalid task name/);
      assert.equal(fs.existsSync(invalid.output),false);
    }
    fs.writeFileSync(file,program+'\nCONFIGURATION Explicit\nRESOURCE R ON PLC\nTASK Existing(INTERVAL:=T#75ms,PRIORITY:=0);\nPROGRAM Instance WITH Existing:Main;\nEND_RESOURCE\nEND_CONFIGURATION');
    const {result,output}=build(250,'explicit');
    assert.equal(result.status,0,result.stderr);
    const code=fs.readdirSync(output).filter(name=>name.endsWith('.cpp')).map(name=>fs.readFileSync(path.join(output,name),'utf8')).join('\n');
    assert.ok(code.includes('TaskInstance("EXISTING", 75000000LL'));
    assert.ok(!code.includes('TaskInstance("MAINTASK"'));
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
});
