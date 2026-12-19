import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
import {bindGlobalLocations} from './gvl-locations.mjs';
import {prepareSource} from './openplc-configuration.mjs';
const compiler=process.env.PROCERION_COMPILER;
const api=compiler ? await import(pathToFileURL(path.join(compiler,'dist/index.js'))) : null;
const marker=(source,object)=>`(* @procerion-source ${JSON.stringify({source,object})} *)\n`;
const gvl=marker('GVL',2)+'VAR_GLOBAL\n Enable:BOOL;\n Pulse AT %QX0.2:BOOL:=FALSE;\n Feedback AT %IX0.1:BOOL;\nEND_VAR\n';
const program=marker('Main',null)+'PROGRAM Main\nPulse:=NOT Pulse;\nEnable:=Feedback;\nEND_PROGRAM';

test('unlocated globals and POU-local locations are unchanged',()=>{
  const source="(* VAR_GLOBAL Fake AT %QX0.0 END_VAR *) VAR_GLOBAL Flag:BOOL; END_VAR PROGRAM Main VAR Text:STRING:='VAR_GLOBAL AT'; Local AT %QX0.0:BOOL; END_VAR END_PROGRAM";
  assert.equal(bindGlobalLocations(source).source,source);
});

test('located globals bind canonical runtime storage, retain implicit access, and map positions', {skip:!api},()=>{
  for(const ending of ['\n','\r\n']) {
    const original=(gvl+program).replaceAll('\n',ending);
    const prepared=bindGlobalLocations(prepareSource(original,100,'MainInstance'),api);
    const result=api.compile(prepared.source,{debug:true});
    assert.equal(result.success,true,JSON.stringify(result.errors));
    assert.deepEqual(result.warnings,[]);
    assert.match(result.headerCode,/locatedVarsCount = 2;/);
    const code=result.cppFiles.map(file=>file.content).join('\n');
    assert.match(code,/LocatedArea::Output, LocatedSize::Bit, 0, 2/);
    assert.match(code,/LocatedArea::Input, LocatedSize::Bit, 0, 1/);
    assert.match(code,/locatedVars\[0\].pointer = PULSE.value.raw_ptr\(\)/);
    assert.match(code,/PULSE->write\(!PULSE->read\(\)\)/);
    assert.equal((result.headerCode.match(/GlobalVar<IEC_BOOL> PULSE\{/g)||[]).length,1);
    const analyzed=api.analyze(prepared.source);
    const declaration=analyzed.ast.configurations[0].varBlocks[0].declarations.find(d=>d.names.includes('PULSE'));
    const mapped=prepared.remap({line:declaration.sourceSpan.startLine,column:declaration.sourceSpan.startCol});
    assert.deepEqual(mapped,{line:4,column:2});
  }
});

test('explicit task configuration, local shadowing and explicit externals are preserved', {skip:!api},()=>{
  const original=gvl+'PROGRAM Main VAR_EXTERNAL Pulse:BOOL; END_VAR VAR Feedback:BOOL; END_VAR Pulse:=Feedback; END_PROGRAM\nCONFIGURATION Existing RESOURCE R ON PLC TASK T(INTERVAL:=T#25ms,PRIORITY:=1); PROGRAM Cycle WITH T:Main; END_RESOURCE END_CONFIGURATION';
  const prepared=bindGlobalLocations(original,api);
  assert.equal((prepared.source.match(/VAR_EXTERNAL/g)||[]).length,1);
  const result=api.compile(prepared.source,{debug:true});
  assert.equal(result.success,true,JSON.stringify(result.errors));
  assert.deepEqual(result.warnings,[]);
  assert.ok(result.cppFiles.some(file=>file.content.includes('25000000LL')));
});

test('language service retains GVL symbols, definitions and error locations', {skip:!api},()=>{
  const requests=[gvl+program,gvl.replace('BOOL:=FALSE','UnknownType:=FALSE')+program];
  const child=spawnSync(process.execPath,['scripts/st-language-service.mjs',compiler],{
    input:requests.map((source,id)=>JSON.stringify({id,method:'analyze',source})).join('\n')+'\n',encoding:'utf8',timeout:15000});
  assert.equal(child.status,0,child.stderr);
  const [good,bad]=child.stdout.trim().split('\n').map(line=>JSON.parse(line));
  assert.equal(good.error,undefined);
  assert.deepEqual(good.diagnostics,[]);
  assert.ok(good.symbols.some(s=>s.name==='PULSE' && s.scope==='GLOBAL' && s.location.object===2 && s.location.line===3),JSON.stringify(good));
  assert.ok(good.definitions.some(d=>d.name==='PULSE' && d.object===null && d.line===2 && d.target.object===2 && d.target.line===3),JSON.stringify(good));
  assert.ok(bad.diagnostics.some(d=>d.severity==='error' && d.object===2 && d.line===3),JSON.stringify(bad));
});

test('ambiguous configurations and unsupported FUNCTION access fail explicitly', {skip:!api},()=>{
  assert.throws(()=>bindGlobalLocations(gvl+'CONFIGURATION A END_CONFIGURATION CONFIGURATION B END_CONFIGURATION',api),/single CONFIGURATION/);
  assert.throws(()=>bindGlobalLocations(gvl+'FUNCTION ReadPulse:BOOL ReadPulse:=Pulse; END_FUNCTION',api),/pass the value as VAR_INPUT or VAR_IN_OUT/);
});

test('native execution changes the value reached through the I/O descriptor', {skip:!api || !process.env.PROCERION_CXX,timeout:60000},()=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'procerion-gvl-'));
  try {
    const input=path.join(root,'Main.st'),output=path.join(root,'generated');
    for(const body of [program,'FUNCTION_BLOCK Writer Pulse:=NOT Pulse; END_FUNCTION_BLOCK\nPROGRAM Main VAR Drive:Writer; END_VAR Drive(); Enable:=Feedback; END_PROGRAM']) {
      fs.writeFileSync(input,gvl+body);
      const built=spawnSync(process.execPath,['scripts/compile-openplc.mjs',compiler,input,output],{encoding:'utf8',timeout:15000});
      assert.equal(built.status,0,built.stderr);
      const ran=spawnSync(process.execPath,['scripts/run-native-check.mjs',output,'scripts/gvl-locations-native-harness.cpp'],{encoding:'utf8',timeout:45000});
      assert.equal(ran.status,0,ran.stderr);
      assert.match(ran.stdout,/GVL runtime binding passed/);
      fs.rmSync(output,{recursive:true,force:true});
    }
  } finally {fs.rmSync(root,{recursive:true,force:true});}
});
