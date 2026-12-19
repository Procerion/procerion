// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
import {bindGlobalLocations} from './gvl-locations.mjs';
import {rewriteSourceMapped} from './st-rewrite.mjs';
// Independent JSON-lines bridge to the separately installed GPL compiler.
import {standardSources} from './iec-standard-library.mjs';
import path from 'node:path';
import readline from 'node:readline';
import {pathToFileURL} from 'node:url';
import {locate as originalLocate} from './compiler-diagnostics.mjs';
const root = process.argv[2];
let api, startupError;
try {
  if (!root) throw Error('Compiler path missing');
  api = await import(pathToFileURL(path.join(root,'dist/index.js')));
  if (!['0.7.0', '0.8.1'].includes(api.getVersion())) throw Error('This service requires STruC++ 0.7.0 or 0.8.1');
} catch (error) { startupError = error.message; }
const input = readline.createInterface({input:process.stdin, crlfDelay:Infinity});
for await (const line of input) {
  let request;
  try {
    request = JSON.parse(line);
    if (startupError) throw Error(startupError);
    if (request.method !== 'analyze' || typeof request.source !== 'string') throw Error('Expected analyze request with source');
    if (Buffer.byteLength(request.source,'utf8') > 1000000) throw Error('Source exceeds 1 MB limit');
    // The forms the build rewrites for STruC++ 0.8.1 (st-rewrite.mjs); lines stay where they are.
    const rewritten = api.getVersion() === '0.7.0' ? {text:request.source, errors:[], position:(line,column)=>({line,column})} : rewriteSourceMapped(request.source);
    const written = rewritten.text;
    const prepared = bindGlobalLocations(written, api, {additionalSources:standardSources(root,written)});
    const unshift = error => {
      const line = Number(error?.line), column = Number(error?.column);
      return Number.isFinite(line) && Number.isFinite(column) && column > 0 ? {...error, ...rewritten.position(line, column)} : error;
    };
    const locate = (_source,error) => originalLocate(request.source,unshift(prepared.remap(error)));
    const additionalSources = standardSources(root, prepared.source);
    const result = api.analyze(prepared.source,{additionalSources});
    const diagnostics = [
      ...rewritten.errors.map(error=>({...originalLocate(request.source,error),severity:'error',suggestion:''})),
      ...result.errors.map(error=>{ const issue=locate(request.source,error); return {...issue,severity:'error',suggestion:issue.suggestion||error.suggestion||''}; }),
      ...result.warnings.map(error=>({...locate(request.source,error),severity:'warning',suggestion:error.suggestion||''}))
    ];
    const symbols=[];
    const arrayMetadata=definition=>{
      if(!definition) return {};
      let dimensions,element;
      if(definition.kind==='ArrayDefinition' && !definition.elementType.isReference) {
        dimensions=definition.dimensions;
        element=definition.elementType.name;
      } else if(definition.kind==='TypeReference' && !definition.isReference) {
        dimensions=definition.arrayDimensions;
        element=definition.elementTypeName;
      }
      if(dimensions?.length!==1 || !element) return {};
      const integer=value=>{
        if(typeof value==='number') return Number.isSafeInteger(value) ? value : null;
        if(value?.kind==='LiteralExpression' && typeof value.value==='number' && Number.isSafeInteger(value.value)) return value.value;
        if(value?.kind==='UnaryExpression' && ['+','-'].includes(value.operator) && value.operand?.kind==='LiteralExpression') {
          const number=value.operand.value;
          return typeof number==='number' && Number.isSafeInteger(number) ? (value.operator==='-' ? -number : number) : null;
        }
        return null;
      };
      const low=integer(dimensions[0].start),high=integer(dimensions[0].end);
      return low!==null && high!==null && low<=high ? {array_element:element,array_bounds:[low,high]} : {};
    };
    const append=(symbol,scope,original=false)=>{
      const symbolLocate=original ? originalLocate : locate;
      const span=symbol.declaration?.sourceSpan;
      if (!span) return;
      const external=span.file?.toLowerCase()!=='main.st';
      if(external && (symbol.kind!=='functionBlock' || !additionalSources.some(source=>source.fileName===span.file))) return;
      const type=symbol.type||symbol.returnType||symbol.resolvedType;
      let signature='';
      const parameters=[];
      if(symbol.kind==='function' || symbol.kind==='functionBlock') {
        const local=symbol.kind==='function' ? table.getFunctionScope(symbol.name) : table.getFBScope(symbol.name);
        for(const block of symbol.declaration.varBlocks||[]) {
          if(!['VAR_INPUT','VAR_IN_OUT','VAR_OUTPUT'].includes(block.blockType)) continue;
          for(const declaration of block.declarations) for(const [nameIndex,name] of declaration.names.entries()) {
            const resolved=local?.lookup(name)?.type;
            const nameSpan=declaration.nameSpans?.[nameIndex]||declaration.sourceSpan;
            parameters.push({name,datatype:resolved ? api.typeName(resolved) : '?',direction:block.blockType,
              ...(external ? {} : {location:locate(request.source,{line:nameSpan.startLine,column:nameSpan.startCol,message:'Member declaration'})})});
          }
        }
        signature=`${symbol.name}(${parameters.map(p=>`${p.name} : ${p.datatype} [${p.direction}]`).join(', ')})${symbol.kind==='function' && type ? ' : '+api.typeName(type) : ''}`;
      }
      if(symbol.kind==='type' && symbol.declaration?.definition?.kind==='StructDefinition') {
        signature='STRUCT';
        for(const field of symbol.declaration.definition.fields) for(const [index,name] of field.names.entries()) {
          const fieldSpan=field.nameSpans?.[index]||field.sourceSpan;
          parameters.push({name,datatype:api.resolveFieldType(symbol.name,name,result.ast)||'?',direction:'STRUCT',
            location:locate(request.source,{line:fieldSpan.startLine,column:fieldSpan.startCol,message:'Structure member declaration'})});
        }
      }
      const definition=symbol.declaration?.definition;
      const alias=symbol.kind==='type' && definition?.kind==='TypeReference'
        && !definition.isReference && !definition.arrayDimensions?.length
        && !definition.elementTypeName && definition.maxLength===undefined ? definition.name : null;
      symbols.push({name:symbol.name,kind:symbol.kind,scope,
        ...(alias ? {alias_of:alias} : {}),
        ...arrayMetadata(definition || symbol.declaration?.type),
        signature,
        parameters,
        external,
        datatype:type ? api.typeName(type) : symbol.kind,
        location:external ? {source:`IEC library / ${span.file}`,object:null,line:span.startLine,column:span.startCol,message:'External library declaration',code_line:''}
          : symbolLocate(request.source,{line:span.startLine,column:span.startCol,message:'Symbol declaration'})});
    };
    const table=result.symbolTables;
    for (const symbol of table?.globalScope.getAllSymbols()||[]) {
      append(symbol,'GLOBAL');
      let scope;
      if(symbol.kind==='program') scope=table.getProgramScope(symbol.name);
      if(symbol.kind==='function') scope=table.getFunctionScope(symbol.name);
      if(symbol.kind==='functionBlock') scope=table.getFBScope(symbol.name);
      for(const local of scope?.getAllSymbols()||[]) append(local,symbol.name);
    }
    for(const symbol of prepared.originalAnalysis?.symbolTables?.globalScope.getAllSymbols()||[]) {
      if(prepared.movedNames.has(symbol.name)) append(symbol,'GLOBAL',true);
    }
    // Enum symbols have no compiler declaration span. Recover the source member
    // from the typed AST, retaining compiler lookup for scope/shadowing decisions.
    const enumCandidates=[];
    const enumSourceLines=prepared.source.split('\n');
    const enumSignature=(member,enumType)=>{
      // Describe the declaration, not the compiler symbol's ordinal. In 0.7.0
      // symbol.value can differ from an explicit source initializer.
      const span=member.sourceSpan;
      let declaration=member.name;
      if(span && span.startLine>=1 && span.endLine>=span.startLine
          && span.endLine-span.startLine<=8) {
        const lines=enumSourceLines.slice(span.startLine-1,span.endLine);
        if(lines.length===span.endLine-span.startLine+1) {
          lines[lines.length-1]=lines.at(-1).slice(0,span.endCol);
          lines[0]=lines[0].slice(span.startCol-1);
          const text=lines.join(' ').replace(/\s+/g,' ').trim();
          if(text) declaration=text.length>160 ? text.slice(0,157)+'…' : text;
        }
      }
      return `${declaration} · ${member.value ? 'declared enum value' : 'enum value (implicit)'} · ${enumType}`;
    };
    if(result.ast && table) api.walkAST(result.ast,node=>{
      if(node.kind!=='TypeDeclaration' || node.definition?.kind!=='EnumDefinition'
          || node.sourceSpan?.file?.toLowerCase()!=='main.st') return;
      for(const member of node.definition.members) {
        const symbol=table.globalScope.lookup(member.name);
        if(symbol?.kind!=='enumValue' || symbol.enumType!==node.name || !member.sourceSpan) continue;
        const span=member.sourceSpan;
        enumCandidates.push({name:symbol.name,kind:'enumValue',scope:'GLOBAL',datatype:symbol.enumType,
          signature:enumSignature(member,symbol.enumType),parameters:[],external:false,
          location:locate(request.source,{line:span.startLine,column:span.startCol,message:'Enum value declaration'})});
      }
    });
    const enumCounts=new Map();
    for(const symbol of enumCandidates) enumCounts.set(symbol.name,(enumCounts.get(symbol.name)||0)+1);
    for(const symbol of enumCandidates) {
      if(enumCounts.get(symbol.name)===1) symbols.push(symbol);
    }
    const memberType=datatype=>{
      const seen=new Set();
      for(let depth=0;depth<16;depth++) {
        if(!datatype || seen.has(datatype)) return null;
        seen.add(datatype);
        const matches=symbols.filter(candidate=>(candidate.kind==='type' || candidate.kind==='functionBlock') && candidate.name===datatype);
        if(matches.length!==1) return null;
        const candidate=matches[0];
        if(candidate.kind==='type' && candidate.alias_of) { datatype=candidate.alias_of; continue; }
        return candidate.kind==='functionBlock' || candidate.signature==='STRUCT' ? candidate : null;
      }
      return null;
    };
    const definitions=[];
    const assignmentTargets=new WeakSet();
    if(result.ast) api.walkAST(result.ast,node=>{
      if(node.kind==='AssignmentStatement' && node.target?.kind==='VariableExpression') assignmentTargets.add(node.target);
    });
    if(result.ast && table && result.errors.length===0) api.walkAST(result.ast,node=>{
      if(definitions.length>=2000 || node.kind!=='VariableExpression') return;
      const span=node.sourceSpan;
      if(span?.file?.toLowerCase()!=='main.st' || node.fieldAccess.length>16 || node.isDereference) return;
      const integerIndex=expression=>{
        if(expression?.kind==='UnaryExpression' && ['+','-'].includes(expression.operator)) {
          if(expression.operand?.kind!=='LiteralExpression') return false;
          expression=expression.operand;
        }
        if(expression?.kind==='VariableExpression' && !expression.fieldAccess.length
            && !expression.subscripts.length && !expression.isDereference && expression.resolvedType) {
          let datatype=api.typeName(expression.resolvedType);
          const seen=new Set();
          for(let depth=0;depth<16;depth++) {
            if(/^(U?(S|D|L)?INT)$/.test(datatype)) return true;
            if(seen.has(datatype)) return false;
            seen.add(datatype);
            const aliases=symbols.filter(symbol=>symbol.kind==='type' && symbol.name===datatype && symbol.alias_of);
            if(aliases.length!==1) return false;
            datatype=aliases[0].alias_of;
          }
          return false;
        }
        return expression?.kind==='LiteralExpression' && /^(U?(S|D|L)?INT)$/.test(expression.literalType)
          && typeof expression.value==='number' && Number.isSafeInteger(expression.value);
      };
      const chain=node.accessChain || node.fieldAccess.map(name=>({kind:'field',name}));
      if(chain.length>32 || (node.subscripts.length && !node.accessChain)
          || chain.some(access=>access.kind!=='field' && !(access.kind==='subscript'
            && access.indices.length===1 && integerIndex(access.indices[0])))) return;
      const owner=api.findEnclosingPOU(result.ast,span.file,span.startLine,span.startCol);
      let scope;
      if(owner.kind==='program') scope=table.getProgramScope(owner.name);
      else if(owner.kind==='function') scope=table.getFunctionScope(owner.name);
      else if(owner.kind==='functionBlock') scope=table.getFBScope(owner.name);
      else if(owner.kind==='global') scope=table.globalScope;
      else return;
      const symbol=scope?.lookup(node.name);
      if(node.fieldAccess.length) {
        let datatype=symbol?.type && api.typeName(symbol.type);
        let block,port;
        // Apply subscript and field steps in source order. Subscripts belong to
        // the current receiver, which can be a named/aliased or an inline array.
        // Only a final named field has a source span handled by this mapper.
        if(chain.at(-1)?.kind!=='field') return;
        for(const access of chain) {
          if(access.kind==='subscript') {
            if(!datatype) return;
            datatype=api.resolveArrayElementType(datatype,result.ast);
            if(!datatype) return;
            continue;
          }
          block=memberType(datatype);
          if(!block) return;
          const fields=block.parameters.filter(parameter=>parameter.name===access.name);
          if(fields.length!==1) return;
          port=fields[0];
          datatype=port.datatype;
        }
        if(!port?.location || block.external) return;
        const use=locate(request.source,{line:span.endLine,column:span.endCol-node.fieldAccess.at(-1).length+1,message:'Member use'});
        definitions.push({name:port.name,kind:'member',access:assignmentTargets.has(node)?'write':'use',object:use.object,line:use.line,column:use.column,
          end_column:use.column+[...port.name].length,target:port.location});
        return;
      }
      if(node.subscripts.length) return;
      if(symbol?.kind==='enumValue') {
        const matches=symbols.filter(candidate=>candidate.kind==='enumValue'
          && candidate.name===symbol.name && candidate.datatype===symbol.enumType);
        if(matches.length!==1) return;
        const use=locate(request.source,{line:span.startLine,column:span.startCol,message:'Enum value use'});
        definitions.push({name:symbol.name,access:'use',object:use.object,line:use.line,column:use.column,
          end_column:use.column+[...node.name].length,target:matches[0].location});
        return;
      }
      const target=symbol?.declaration?.sourceSpan;
      if(!target || target.file?.toLowerCase()!=='main.st') return;
      const use=locate(request.source,{line:span.startLine,column:span.startCol,message:'Variable use'});
      const port=owner.kind==='functionBlock' && symbols.find(candidate=>candidate.kind==='functionBlock'
        && candidate.name===owner.name)?.parameters.find(parameter=>parameter.name===symbol.name);
      definitions.push({name:symbol.name,...(port?.location ? {kind:'member'} : {}),access:assignmentTargets.has(node)?'write':'use',object:use.object,line:use.line,column:use.column,
        end_column:use.column+[...node.name].length,
        target:port?.location || locate(request.source,{line:target.startLine,column:target.startCol,message:'Declaration'})});
    });
    const payload=JSON.stringify({id:request.id,engine:'STruC++ '+api.getVersion(),diagnostics:diagnostics.slice(0,200),total:diagnostics.length,symbols:symbols.slice(0,1000),symbol_total:symbols.length,definitions});
    if(Buffer.byteLength(payload,'utf8')>4000000) throw Error('Analysis response exceeds 4 MB limit');
    process.stdout.write(payload+'\n');
  } catch (error) {
    process.stdout.write(JSON.stringify({id:request?.id??null,error:error.message})+'\n');
  }
}
