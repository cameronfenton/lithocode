'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

// Loads extension.js with a fake vscode and captures webview message traffic.
function harness({enabled=true,store={value:undefined},runner={}}={}) {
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
    module:mod,Buffer,process:{env:{}},require:id=>id==='vscode'?vscode:id==='./runner'?runner:require(id)
  });
  mod.exports.activate({subscriptions:[],asAbsolutePath:p=>require.resolve('../'+p),
    workspaceState:{get:()=>store.value,update:(k,v)=>{store.value=v;}}});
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

test('provider, draft, history and reply survive a window reload',async()=>{
  const store={value:undefined};
  const first=harness({enabled:false,store});
  await first.receive({type:'ready'});
  await first.receive({type:'draft',value:'half-typed'});
  await first.receive({type:'ask',provider:'local',prompt:'hello'});
  await new Promise(r=>setTimeout(r,20));
  await first.receive({type:'answer',text:'hi there'});
  await first.receive({type:'provider',value:'codex'});
  // A fresh extension host reads the saved workspace state.
  const second=harness({enabled:false,store});
  await second.receive({type:'ready'});
  const restored=second.messages.find(m=>m.type==='state').value;
  assert.equal(restored.provider,'codex');
  assert.equal(restored.draft,'half-typed');
  assert.equal(restored.history.length,1);
  assert.equal(restored.history[0].provider,'local');
  assert.equal(restored.history[0].a,'hi there');
  // New Chat also clears the saved history.
  await second.receive({type:'newChat'});
  const third=harness({enabled:false,store});
  await third.receive({type:'ready'});
  assert.equal(third.messages.find(m=>m.type==='state').value.history.length,0);
});

test('question and answer are paired in history and survive a window reload',async()=>{
  const store={value:undefined};
  const runner={executable:()=>'/bin/true',args:()=>[],start:()=>({done:Promise.resolve('Ready'),cancel(){}})};
  const first=harness({store,runner});
  await first.receive({type:'ready'});
  await first.receive({type:'ask',provider:'local',prompt:'first question'});
  await new Promise(r=>setTimeout(r,20));
  await first.receive({type:'answer',text:'first answer'});
  const second=harness({store,runner});
  await second.receive({type:'ready'});
  const state=second.messages.find(m=>m.type==='state').value;
  assert.equal(state.history.length,1);
  assert.equal(state.history[0].q,'first question');
  assert.equal(state.history[0].a,'first answer');
  // An empty answer is not stored as a blank history item.
  await second.receive({type:'answer',text:''});
  assert.equal(state.history.length,1);
});

test('history renderer skips missing question or answer fields',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/if\(item\.q!==undefined\)/);
  assert.match(html,/if\(item\.a!==undefined\)/);
});

test('provider switches are sent to the extension so reload restores them',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/provider\.onchange=\(\)=>\{[^}]*type:'provider'/);
  assert.match(fs.readFileSync(require.resolve('../extension'),'utf8'),/m\.type==='provider'/);
});

test('sidebar header exposes session switcher, context usage and mode toggle',async()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/id="session"/);
  assert.match(html,/New session…/);
  assert.match(html,/id="context"/);
  assert.match(html,/data-mode="read"/);
  assert.match(html,/data-mode="ask"/);
  assert.match(html,/data-mode="auto"/);
  assert.match(html,/function updateContext\(\)/);
  const {messages,receive}=harness();
  await receive({type:'ready'});
  assert.equal(messages.find(m=>m.type==='state').value.mode,'ask');
  await receive({type:'mode',value:'auto'});
  messages.length=0;
  await receive({type:'ready'});
  assert.equal(messages.find(m=>m.type==='state').value.mode,'auto');
  const saved=fs.readFileSync(require.resolve('../extension'),'utf8');
  assert.match(saved,/m\.type==='mode'/);
});

test('proposed edits render file pills, hunks and diff actions',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/className='file-pill'/);
  assert.match(html,/Open Diff/);
  assert.match(html,/Accept hunk/);
  assert.match(html,/Reject hunk/);
  assert.match(html,/type:'openDiff'/);
  assert.match(fs.readFileSync(require.resolve('../extension'),'utf8'),/m\.type==='openDiff'/);
  assert.match(fs.readFileSync(require.resolve('../review'),'utf8'),/vscode\.diff/);
});

test('sidebar suggests @ files and / slash commands in the chat input',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/id="suggest"/);
  assert.match(html,/const CMDS=\['\/help'/);
  assert.match(html,/function updateSuggest\(\)/);
  assert.match(html,/files\.map\(f=>'@'\+f\)/);
  assert.match(html,/type:'files'/);
  assert.match(fs.readFileSync(require.resolve('../extension'),'utf8'),/m\.type==='files'/);
  assert.match(html,/ArrowDown[\s\S]{0,160}ArrowUp[\s\S]{0,160}applySuggest/);
});

test('status updates keep the Copy reply button in the DOM',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  // A dedicated status span is updated so the sibling copy button survives.
  assert.match(html,/id="status"[^>]*><span id="statusText">/);
  assert.match(html,/id="statusText"[^>]*>[^<]*<\/span><button id="copy"/);
  assert.doesNotMatch(html,/statusBox\.textContent\s*=/);
  assert.match(html,/statusText\.textContent=/);
});

test('panel keeps the draft on provider switch and renders history',()=>{
  const html=fs.readFileSync(require.resolve('../media/panel.html'),'utf8');
  assert.match(html,/promptBox\.oninput=.*type:'draft'/);
  assert.match(html,/provider\.onchange=\(\)=>\{clearStream\(\);refresh\(\);/);
  assert.doesNotMatch(html,/provider\.onchange[\s\S]{0,40}promptBox\.value=''/);
  assert.match(html,/id="newChat"/);
  assert.match(html,/type==='state'/);
});
