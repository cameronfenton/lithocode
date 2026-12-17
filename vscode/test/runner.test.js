'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {executable,args,start,childEnv} = require('../runner');
const path = require('node:path');
const fs = require('node:fs');
const vm = require('node:vm');

test('local defaults to read tools, no persistent conversation',()=>{
  assert.deepEqual(args('local','ask',false),['--jsonl','--tools','read','--ephemeral']);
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
test('sends prompt literally on stdin and parses fragmented events',async()=>{
  const events=[];
  const script="let s='';process.stdin.setEncoding('utf8');process.stdin.on('data',d=>s+=d);process.stdin.on('end',()=>{process.stdout.write('{');process.stdout.write(JSON.stringify({type:'text',data:{text:s}}).slice(1)+'\\n');console.log(JSON.stringify({type:'result',data:{}}));})";
  const text='$(echo no) & " \' \n'.repeat(10000);
  const job=start(process.execPath,['-e',script,'--','--jsonl'],process.cwd(),text,(k,v)=>events.push([k,v]));
  assert.equal(await job.done,'Ready');
  assert.deepEqual(events,[['text',text]]);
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
