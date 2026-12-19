'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const review = require('../review');

function fixture(choice) {
  const calls = [];
  const uri = 'project/file';
  const state = {workingTreeChanges:[{uri}], indexChanges:[{uri,originalUri:'project/old'}]};
  const git = {getRepository:()=>({state}), toGitUri:(file,ref)=>ref+'@'+file};
  const api = {
    window:{activeTextEditor:{document:{uri}}, showQuickPick:async()=>choice},
    workspace:{isTrusted:true,getWorkspaceFolder:()=>({}),asRelativePath:x=>x},
    extensions:{getExtension:()=>({activate:async()=>({getAPI:()=>git})})},
    commands:{executeCommand:(...args)=>calls.push(args)}
  };
  return {api,calls,state};
}
test('review compares index with working file or HEAD with staged rename',async()=>{
  for (const [choice,from,to] of [['Unstaged','@project/file','project/file'],['Staged','HEAD@project/old','@project/file']]) {
    const {api,calls}=fixture(choice);
    await review(api);
    assert.deepEqual(calls[0].slice(0,3),['vscode.diff',from,to]);
  }
});
test('proposed edits open in vscode.diff with before and after content',async()=>{
  const calls = [];
  const opened = [];
  const api = {
    workspace:{openTextDocument:async options=>{opened.push(options.content);return {uri:'untitled:'+opened.length};}},
    commands:{executeCommand:(...args)=>calls.push(args)}
  };
  await review.openDiff(api, 'src/main.rs', 'old line', 'new line');
  assert.deepEqual(opened, ['old line', 'new line']);
  assert.deepEqual(calls[0], ['vscode.diff', 'untitled:1', 'untitled:2', 'Lithocode: src/main.rs']);
});
test('review respects trust, cancellation and clean files',async()=>{
  const {api,state,calls}=fixture();
  await review(api);
  state.workingTreeChanges=[]; state.indexChanges=[];
  await assert.rejects(review(api),/No changes/);
  api.workspace.isTrusted=false;
  await assert.rejects(review(api),/trusted/);
  assert.equal(calls.length,0);
});
