'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {executable,args,start,childEnv} = require('../runner');
const path = require('node:path');
const fs = require('node:fs');
const vm = require('node:vm');

test('local defaults to read tools, no persistent conversation',()=>{
  assert.deepEqual(args('local','ask',false),['--jsonl','--tools','read','--ephemeral','--single-step']);
  assert.deepEqual(args('local','terminal',false),[]);
  assert.throws(()=>args('local','login',false));
});
test('all cloud paths require explicit user configuration',()=>{
  for(const name of ['codex','claude']) {
    for(const action of ['terminal','ask','login']) assert.throws(()=>args(name,action,false));
    assert.deepEqual(args(name,'ask',true),['cloud',name,'--ask']);
    assert.deepEqual(args(name,'login',true),['cloud',name,'--login']);
  }
  assert.throws(()=>args('other','ask',true));
  assert.throws(()=>executable('relative.exe'));
});
test('only an explicit machine opt-in passes the Claude key',()=>{
  const setting=require('../package.json').contributes.configuration.properties['lithocode.claudeUseApiKey'];
  assert.equal(setting.scope,'machine');
  assert.equal(setting.default,false);
  const env={ANTHROPIC_API_KEY:'synthetic-marker',PATH:'fixture'};
  for(const action of ['terminal','ask','login']){
    const normal=args('claude',action,true);
    assert.deepEqual(childEnv(normal,env),{PATH:'fixture'});
    const optIn=args('claude',action,true,true);
    assert.deepEqual(optIn,[...normal,'--use-api-key']);
    assert.equal(childEnv(optIn,env),env);
    assert.throws(()=>args('claude',action,false,true));
    const codex=args('codex',action,true,true);
    assert.equal(childEnv(codex,env),env);
    assert(!codex.includes('--use-api-key'));
  }
  assert.equal(childEnv(args('local','ask',false,true),env),env);
  assert.equal(env.ANTHROPIC_API_KEY,'synthetic-marker');
});
test('defaults to CARGO_HOME when locating the executable',()=>{
  const dir=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'litho-cargo-'));
  const bin=path.join(dir,'bin'); fs.mkdirSync(bin);
  const exe=path.join(bin,process.platform==='win32'?'litho.exe':'litho'); fs.writeFileSync(exe,'');
  const old=process.env.CARGO_HOME; process.env.CARGO_HOME=dir;
  try { assert.equal(executable(),exe); }
  finally { if(old===undefined)delete process.env.CARGO_HOME;else process.env.CARGO_HOME=old; fs.rmSync(dir,{recursive:true,force:true}); }
});
test('refuses an in-workspace executable and explains Remote settings',()=>{
  const os=require('node:os');
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'litho-ws-'));
  const workspace=path.join(dir,'project'); fs.mkdirSync(workspace);
  const inside=path.join(workspace,process.platform==='win32'?'litho.exe':'litho'); fs.writeFileSync(inside,'');
  const outside=path.join(dir,process.platform==='win32'?'litho-outside.exe':'litho-outside'); fs.writeFileSync(outside,'');
  try {
    assert.equal(executable(outside,[workspace]),outside);
    assert.throws(()=>executable(inside,[workspace]),/inside the workspace.*outside the project.*Remote settings/);
    assert.throws(()=>executable('relative.exe',[workspace]),/Remote settings/);
  } finally { fs.rmSync(dir,{recursive:true,force:true}); }
});
test('sends prompt literally on stdin and parses fragmented events',async()=>{
  const events=[];
  const script="let s='';process.stdin.setEncoding('utf8');process.stdin.on('data',d=>s+=d);process.stdin.on('end',()=>{process.stdout.write('{');process.stdout.write(JSON.stringify({type:'text',data:{text:s}}).slice(1)+'\\n');console.log(JSON.stringify({type:'result',data:{}}));})";
  const text='$(echo no) & " \' \n'.repeat(10000);
  const job=start(process.execPath,['-e',script,'--','--jsonl'],process.cwd(),text,(k,v)=>events.push([k,v]));
  assert.equal(await job.done,'Ready');
  assert.deepEqual(events,[['text',text]]);
});
test('parses Claude cloud JSONL events and tool input, while Codex stays plain text',async()=>{
  const lines=[
    {type:'tool',data:{name:'Read',input:''}},
    {type:'tool',data:{name:'Read',input:'{"file_path":"src/main.rs"}'}},
    {type:'toolResult',data:{name:'',ok:true}},
    {type:'text',data:{text:'Claude streamed reply'}},
    {type:'result',data:{truncated:false}}
  ];
  const script=lines.map(line=>'console.log('+JSON.stringify(JSON.stringify(line))+')').join(';');
  const claude=[];
  const cjob=start(process.execPath,['-e',script,'--','cloud','claude','--ask'],process.cwd(),'hello',(k,v)=>claude.push([k,v]));
  assert.equal(await cjob.done,'Ready');
  assert.deepEqual(claude,[
    ['tool',{name:'Read',input:{}}],
    ['tool',{name:'Read',input:{file_path:'src/main.rs'}}],
    ['toolResult',{name:'',ok:true}],
    ['text','Claude streamed reply']
  ]);
  const codex=[];
  const xscript='process.stdin.resume();process.stdin.on("end",()=>process.stdout.write("plain codex reply"))';
  const xjob=start(process.execPath,['-e',xscript,'--','cloud','codex','--ask'],process.cwd(),'hello',(k,v)=>codex.push([k,v]));
  assert.equal(await xjob.done,'Ready');
  assert.equal(codex.map(e=>e[0]).every(k=>k==='text'),true);
  assert.equal(codex.map(e=>e[1]).join(''),'plain codex reply');
});
test('propagates structured errors instead of silently returning an empty answer',async()=>{
  const job=start(process.execPath,['-e','console.log(JSON.stringify({type:"error",error:"offline"}));process.exitCode=1','--','--jsonl'],process.cwd(),'hello',()=>{});
  await assert.rejects(job.done,/offline/);
});
test('panel has a restrictive CSP and treats model output as text',()=>{
  const html=fs.readFileSync(path.join(__dirname,'../media/panel.html'),'utf8');
  assert.match(html,/default-src 'none'/);
  assert.doesNotMatch(html,/innerHTML|eval\(/);
  new vm.Script(html.match(/<script [^>]+>([\s\S]+)<\/script>/)[1]);
});
test('tool events render as animated cards and settle when status changes',()=>{
  const html=fs.readFileSync(path.join(__dirname,'../media/panel.html'),'utf8');
  const elements={};
  function createElement(tag){
    const el={tag,children:[],dataset:{},className:'',
      append(...nodes){for(const n of nodes){this.children.push(n);if(typeof n==='object')n.parent=this;}},
      replaceChildren(){this.children=[];},
      querySelector(sel){const cls=sel.replace('.','');const walk=n=>{for(const c of n.children||[]){if(c.tag&&c.classList&&c.classList.has(cls))return c;const hit=walk(c);if(hit)return hit;}return null;};return walk(this);},
      remove(){if(this.parent)this.parent.children=this.parent.children.filter(n=>n!==this);},
      set textContent(value){this.children=[value];},
      get textContent(){return this.children.map(n=>typeof n==='string'?n:n.textContent).join('');}};
    el.classList={set:new Set(),add(c){this.set.add(c);},remove(c){this.set.delete(c);},has(c){return this.set.has(c);},contains(c){return this.set.has(c);},
      sync(){el.className=[...this.set].join(' ');}};
    Object.defineProperty(el,'className',{get(){return [...el.classList.set].join(' ');},set(v){el.classList.set=new Set(v.split(/\s+/).filter(Boolean));}});
    return el;
  }
  let receive;
  vm.runInNewContext(html.match(/<script [^>]+>([\s\S]+)<\/script>/)[1],{
    document:{createElement,createTextNode:s=>s,getElementById:id=>elements[id]??=createElement(id)},
    window:{addEventListener:(_,cb)=>{receive=cb;}},
    acquireVsCodeApi:()=>({postMessage(){}})
  });
  const emit=(type,value)=>receive({data:{type,value}});
  emit('started','local');
  emit('tool',{name:'read',input:{path:'src/main.rs'}});
  const card=elements.output.children.at(-1);
  assert.ok(card.classList.has('running'));
  assert.equal(card.textContent,'📖readpath: src/main.rspath: src/main.rs');
  emit('status','Generating');
  assert.ok(card.classList.has('running'));
  emit('toolResult',{name:'read'});
  assert.ok(card.classList.has('done'));
  emit('idle');
  assert.ok(card.classList.has('done'));
});
