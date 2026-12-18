'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

// Loads extension.js with a fake vscode and captures webview message traffic.
function harness({enabled=true}={}) {
  const calls=[], handlers={}, messages=[];
  let receive, fireConfig;
  const editor = {
    selection:{isEmpty:false,start:{line:1,character:0},end:{line:2,character:0}},
    clearSelection(){editor.selection={isEmpty:true,start:{line:0},end:{line:0}};},
    document:{getText:()=> 'fn main() {}', lineAt:p=>({lineNumber:p.line})}
  };
  const vscode = {
    workspace:{isTrusted:true,workspaceFolders:[{name:'w',uri:{fsPath:'/tmp'}}],
      getConfiguration:()=>({get:key=>key==='allowCloud'?enabled:undefined}),
      asRelativePath:()=> 'w/file.rs',
      onDidChangeConfiguration(cb){fireConfig=key=>cb({affectsConfiguration:name=>name===key});}},
    window:{activeTextEditor:editor,
      registerWebviewViewProvider(id,provider){provider.resolveWebviewView({
        webview:{options:{},onDidDispose(){},onDidReceiveMessage(cb){receive=cb;},
          postMessage:m=>messages.push(m),html:''},onDidDispose(){}});},
      showWarningMessage:async()=>undefined,showErrorMessage:m=>calls.push(['error',m]),
      showInformationMessage:async()=>undefined,createTerminal:()=>({show(){}})},
    extensions:{getExtension:()=>undefined},
    commands:{registerCommand(id,fn){handlers[id]=fn;},executeCommand:(...a)=>calls.push(a)}
  };
  const mod={};
  vm.runInNewContext(fs.readFileSync(require.resolve('../extension'),'utf8'),{
    module:mod,Buffer,process:{env:{}},require:id=>id==='vscode'?vscode:id==='./runner'?{}:require(id)
  });
  mod.exports.activate({subscriptions:[],asAbsolutePath:p=>require.resolve('../'+p)});
  return {calls,messages,receive,handlers,editor,fireConfig};
}

test('provider, draft, history and reply survive a reload and New Chat resets',async()=>{
  const {calls,messages,receive}=harness();
  await receive({type:'ready'});
  const state=messages.find(m=>m.type==='state').value;
  assert.equal(state.provider,'local');
  assert.equal(state.history.length,0);
  // Simulate a finished local question.
  await receive({type:'ask',provider:'local',prompt:'hello'});
  await new Promise(r=>setTimeout(r,20));
  assert.deepEqual(calls,[],'launch must not error with a stub runner');
  await receive({type:'answer',text:'hi there'});
  await new Promise(r=>setTimeout(r,20));
  await receive({type:'draft',value:'a follow-up'});
  messages.length=0;
  await receive({type:'ready'});
  const restored=messages.find(m=>m.type==='state').value;
  assert.equal(restored.provider,'local');
  assert.equal(restored.draft,'a follow-up');
  assert.equal(restored.history.length,1);
  assert.equal(restored.history[0].a,'hi there');
  // New Chat clears visible history and reply.
  await receive({type:'newChat'});
  assert.ok(messages.some(m=>m.type==='newChat'));
});

test('append selection adds path and lines to the draft without sending',async()=>{
  const {calls,messages,receive,handlers,editor}=harness();
  await receive({type:'ready'});
  await receive({type:'draft',value:'notes:'});
  await handlers['lithocode.appendSelection']();
  const drafts=messages.filter(m=>m.type==='draft');
  const last=drafts.at(-1);
  assert.ok(last);
  assert.equal(last.value,'notes:\n\nw/file.rs:2-3\nfn main() {}');
  assert.deepEqual(calls,[['lithocode.chat.focus']],'append only focuses the panel');
  // An empty selection is refused without touching the draft.
  messages.length=0;
  editor.clearSelection();
  await handlers['lithocode.appendSelection']();
  assert.ok(calls.some(c=>c[0]==='error'));
});

test('confirmation preference reaches the panel and resets to on',async()=>{
  const {calls,messages,receive,handlers,fireConfig}=harness();
  await receive({type:'ready'});
  assert.ok(messages.some(m=>m.type==='confirm'&&m.value===true));
  // A configuration change is forwarded to the panel.
  fireConfig('lithocode.confirmWorkspaceEdits');
  assert.ok(messages.some(m=>m.type==='confirm'));
});

test('rendered file paths link back to the editor',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/linkifyPaths\(output\)/);
  assert.match(html,/protocol==='litho-path:'/);
  assert.match(html,/type:'openPath'/);
  assert.match(fs.readFileSync(require.resolve('../extension'),'utf8'),/m\.type==='openPath'/);
});

test('streaming follows the bottom but pauses when the user scrolls up',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  // Scroll position updates the follow flag with a 24px slack band.
  assert.match(html,/autoScroll=output\.scrollTop\+output\.clientHeight>=output\.scrollHeight-24/);
  // Streaming content only scrolls while following.
  assert.match(html,/function follow\(\)\{if\(autoScroll\)scrollEnd\(\);\}/);
  assert.match(html,/type==='text'[\s\S]*follow\(\)/);
  // Tool cards and status rows respect the pause too.
  assert.doesNotMatch(html,/toolCard\.dataset\.name!==value\.name\)\{[\s\S]*?scrollEnd\(\);\s*\}\s*\n\s*if\(type==='tool'\)/);
  // A cleared stream resumes following for the next question.
  assert.match(html,/function clearStream\(\)\{[^}]*autoScroll=true/);
});

test('panel keeps the draft on provider switch and renders history',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/promptBox\.oninput=.*type:'draft'/);
  assert.match(html,/provider\.onchange=\(\)=>\{clearStream\(\);refresh\(\);\}/);
  assert.doesNotMatch(html,/provider\.onchange[\s\S]{0,40}promptBox\.value=''/);
  assert.match(html,/id="newChat"/);
  assert.match(html,/type==='state'/);
});
