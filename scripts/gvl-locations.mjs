// SPDX-License-Identifier: MIT
// Runs in the same Node process as the STruC++ compiler (GPL-3.0), so it is under the MIT License
// (LICENSE-MIT), a GPL-compatible licence; see LICENSING.md.
// OpenPLC binds global AT declarations only inside CONFIGURATION. Keep the
// editable GVL unchanged and map compiler positions back to the original text.
import {identifierTokens} from './st-source-scan.mjs';

export function bindGlobalLocations(original, api, options = {}) {
  const originalLines=[0];for(let i=0;i<original.length;i++) if(original[i]==='\n') originalLines.push(i+1);
  const position=(span,end=false)=>(originalLines[(end?span.endLine:span.startLine)-1]||0)+(end?span.endCol:span.startCol)-1;
  const tokens=[...identifierTokens(original)];
  const blocks=[], configurations=[];
  let depth=0;
  const opens=new Set(['PROGRAM','FUNCTION','FUNCTION_BLOCK','TYPE','CONFIGURATION']);
  const closes=new Set(['END_PROGRAM','END_FUNCTION','END_FUNCTION_BLOCK','END_TYPE','END_CONFIGURATION']);
  for(let i=0;i<tokens.length;i++) {
    const word=tokens[i].text.toUpperCase();
    if(word==='CONFIGURATION' && depth===0 && tokens[i+1]) configurations.push(tokens[i+1].end);
    if(word==='VAR_GLOBAL' && depth===0) {
      let end=i+1;
      while(end<tokens.length && tokens[end].text.toUpperCase()!=='END_VAR') end++;
      if(end===tokens.length) continue; // Let the compiler diagnose incomplete source.
      if(tokens.slice(i+1,end).some(token=>token.text.toUpperCase()==='AT'))
        blocks.push({start:tokens[i].start,end:tokens[end].end});
      i=end;
    } else if(opens.has(word)) depth++;
    else if(closes.has(word)) depth=Math.max(0,depth-1);
  }
  if(!blocks.length) return {source:original, remap:error=>error};
  if(configurations.length>1) throw Error('Located GVL variables require a single CONFIGURATION');
  const analysis=api.analyze(original,options);
  if(!analysis.ast || analysis.errors.length) return {source:original,remap:error=>error};
  const moved=analysis.ast.globalVarBlocks.filter(block=>blocks.some(range=>range.start===position(block.sourceSpan)));
  if(moved.length!==blocks.length) return {source:original,remap:error=>error};
  const declarations=moved.flatMap(block=>block.declarations.map(declaration=>({declaration,constant:block.isConstant})));
  const insertions=[];
  for(const pou of [...analysis.ast.programs,...analysis.ast.functions,...analysis.ast.functionBlocks]) {
    if(pou.sourceSpan.file.toLowerCase()!=='main.st') continue;
    const locals=new Set(pou.varBlocks.flatMap(block=>block.declarations.flatMap(declaration=>declaration.names)));
    locals.add(pou.name);
    const used=new Set();
    api.walkAST(pou,node=>{if(node.kind==='VariableExpression' && !locals.has(node.name)) used.add(node.name);});
    const required=declarations.filter(({declaration})=>declaration.names.some(name=>used.has(name)));
    if(!required.length) continue;
    // STruC++ 0.7.0 emits invalid C++ for FUNCTION VAR_EXTERNAL. Do not let
    // this compiler limitation silently produce a second, disconnected value.
    if(pou.kind==='FunctionDeclaration') throw Error(`Located GVL access in FUNCTION ${pou.name} is not supported by this compiler; pass the value as VAR_INPUT or VAR_IN_OUT`);
    const first=pou.varBlocks[0]?.sourceSpan ?? pou.body[0]?.sourceSpan;
    if(!first) continue;
    const parts=[{text:'\nVAR_EXTERNAL\n',start:null}];
    for(const {declaration,constant} of required) {
      if(constant) throw Error('Located CONSTANT globals are not supported');
      const typeStart=position(declaration.type.sourceSpan),typeEnd=position(declaration.type.sourceSpan,true)+1;
      for(const name of declaration.names.filter(name=>used.has(name))) {
        const nameSpan=declaration.nameSpans?.[declaration.names.indexOf(name)]??declaration.sourceSpan;
        parts.push({text:name,start:position(nameSpan)});
        parts.push({text:': '+original.slice(typeStart,typeEnd)+';\n',start:null});
      }
    }
    parts.push({text:'END_VAR\n',start:null});
    insertions.push({offset:position(first),parts});
  }
  const insertion=configurations[0]??original.length;
  const pieces=[];
  const add=(text,start=null)=>pieces.push({text,start});
  const copy=(start,end)=>{
    let cursor=start;
    for(const block of blocks) {
      if(block.start<start || block.end>end) continue;
      add(original.slice(cursor,block.start),cursor);
      add(original.slice(block.start,block.end).replace(/[^\r\n]/g,' '),block.start);
      cursor=block.end;
    }
    add(original.slice(cursor,end),cursor);
  };
  // Copy source in chunks so generated VAR_EXTERNAL aliases never shift editor locations.
  const copyWithAliases=(start,end)=>{
    let cursor=start;
    for(const edit of insertions.filter(edit=>edit.offset>=start && edit.offset<end).sort((a,b)=>a.offset-b.offset)) {
      copy(cursor,edit.offset);for(const part of edit.parts) add(part.text,part.start);cursor=edit.offset;
    }
    copy(cursor,end);
  };
  copyWithAliases(0,insertion);
  add(configurations.length?'\n':'\nCONFIGURATION ProcerionGlobals\n');
  for(const block of blocks) {add(original.slice(block.start,block.end),block.start);add('\n');}
  if(!configurations.length) add('END_CONFIGURATION\n');
  copyWithAliases(insertion,original.length);
  let offset=0;
  for(const piece of pieces) {piece.offset=offset;offset+=piece.text.length;}
  const source=pieces.map(piece=>piece.text).join('');
  const starts=text=>{const result=[0];for(let i=0;i<text.length;i++) if(text[i]==='\n') result.push(i+1);return result;};
  const generatedLines=starts(source);
  return {source,originalAnalysis:analysis,movedNames:new Set(declarations.flatMap(({declaration})=>declaration.names)),remap:error=>{
    const position=(generatedLines[Math.max(0,(error.line||1)-1)]??source.length)+Math.max(0,(error.column||1)-1);
    const piece=pieces.find(piece=>position>=piece.offset && position<piece.offset+piece.text.length);
    if(!piece || piece.start===null) return {...error,line:1,column:1};
    const target=piece.start+position-piece.offset;
    let line=0;while(line+1<originalLines.length && originalLines[line+1]<=target) line++;
    return {...error,line:line+1,column:target-originalLines[line]+1};
  }};
}
