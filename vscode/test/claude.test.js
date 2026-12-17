const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');

async function open({trusted=true, enabled=true, installed=true, confirm=true, key=false,
  names=['claude-vscode.sidebar.open']}={}) {
  const calls = [], handlers = {};
  const vscode = {
    workspace: {
      isTrusted:trusted, getConfiguration:()=>({get:()=>enabled}),
      onDidChangeConfiguration() {}
    },
    window: {
      registerWebviewViewProvider() {},
      showWarningMessage: async (message,...args)=>{
        assert.match(message,/ANTHROPIC_API_KEY is present/);
        assert.match(message,/API billing/);
        assert.doesNotMatch(message,/synthetic-marker/);
        calls.push(['warn']);
        return confirm ? args.at(-1) : undefined;
      },
      showErrorMessage(message) { calls.push(['error',message]); },
      showInformationMessage: async (...args)=>confirm ? args.at(-1) : undefined
    },
    extensions: {getExtension(id) {
      assert.equal(id,'anthropic.claude-code');
      return installed && {packageJSON:{contributes:{commands:names.map(command=>({command}))}}};
    }},
    commands: {
      registerCommand(id,fn) {handlers[id]=fn;},
      executeCommand(...args) {calls.push(args);}
    }
  };
  const mod = {};
  vm.runInNewContext(fs.readFileSync(require.resolve('../extension'),'utf8'),{
    module:mod, process:{env:key?{ANTHROPIC_API_KEY:'synthetic-marker'}:{}},
    require:id=>id==='vscode'?vscode:id==='./runner'?{}:require(id)
  });
  mod.exports.activate({subscriptions:[],asAbsolutePath:p=>require.resolve('../'+p)});
  await handlers['lithocode.openClaude']();
  return calls;
}

test('official Claude UI opens with no CLI, prompt, credential or project parameters',async()=>{
  assert.deepEqual(await open(),[['claude-vscode.sidebar.open']]);
  assert.deepEqual(await open({names:['claude-vscode.editor.open']}),[['claude-vscode.editor.open']]);
  assert.deepEqual(await open({installed:false}),[['extension.open','anthropic.claude-code']]);
});
test('an inherited key warns before handoff regardless of Lithocode billing',async()=>{
  assert.deepEqual(await open({key:true}),[['warn'],['claude-vscode.sidebar.open']]);
  assert.deepEqual(await open({key:true,confirm:false}),[['warn']]);
});
test('Claude handoff respects trust, cloud opt-in, cancellation and known commands',async()=>{
  assert.equal((await open({trusted:false}))[0][0],'error');
  assert.deepEqual(await open({enabled:false}),[['workbench.action.openSettings','lithocode.allowCloud']]);
  assert.deepEqual(await open({confirm:false}),[]);
  assert.equal((await open({names:['unexpected']}))[0][0],'error');
});
