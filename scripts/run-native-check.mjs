// Run a separate offline native harness against generated compiler output.
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
const [directory, harness, ...args]=process.argv.slice(2);
const cxx=process.env.PROCERION_CXX;
if (!directory || !harness || !cxx) throw Error('Expected generated directory, harness path and PROCERION_CXX');
const portable=filename=>process.platform==='win32' ? filename.replaceAll('\\','/') : filename;
const root=path.resolve(directory);
const sourceName='procerion-native-check.cpp';
const sources=fs.readdirSync(root).filter(file=>file.endsWith('.cpp') && file!==sourceName).map(file=>portable(path.join(root,file)));
fs.copyFileSync(path.resolve(harness),path.join(root,sourceName));
const executable=path.join(root,process.platform==='win32'?'procerion-native-check.exe':'procerion-native-check');
const env={...process.env,PATH:path.dirname(path.resolve(cxx))+path.delimiter+(process.env.PATH || '')};
const compiled=spawnSync(cxx,['-std=c++17','-O0',...sources,portable(path.join(root,sourceName)),'-I',portable(root),'-I',portable(path.join(root,'strucpp_runtime/include')),'-o',portable(executable)],{encoding:'utf8',env,timeout:45000});
if(compiled.status!==0) { process.stderr.write(`${compiled.error?.message || ''}\n${compiled.stderr || ''}`); process.exit(1); }
const executed=spawnSync(executable,args,{encoding:'utf8',env,timeout:10000});
if(executed.status!==0) { process.stderr.write(`${executed.error?.message || ''}\n${executed.stderr || ''}`); process.exit(1); }
process.stdout.write(executed.stdout);
