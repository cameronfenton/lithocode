'use strict';
const vscode = require('vscode');
const fs = require('node:fs');
const crypto = require('node:crypto');
const runner = require('./runner');

function activate(context) {
  const {window,workspace,commands} = vscode;
  const config = () => workspace.getConfiguration('lithocode');
  const enabled = () => config().get('allowCloud',false) === true;
  const open = () => commands.executeCommand('lithocode.chat.focus');
  let view, job, pending = '', locked = false;
  function post(type,value) { return view?.webview.postMessage({type,value}); }
  function register(key,fn) {
    context.subscriptions.push(commands.registerCommand('lithocode.'+key, async () => {
      try {await fn();} catch (error) {window.showErrorMessage(error.message);}
    }));
  }
  async function launch(provider,action,prompt) {
    if (!workspace.isTrusted) throw Error('Lithocode requires a trusted workspace.');
    const folders = workspace.workspaceFolders;
    if (!folders?.length) throw Error('Open a project folder first.');
    const folder = folders.length === 1 ? folders[0] : await window.showWorkspaceFolderPick();
    if (!folder) return;
    const binary = runner.executable(config().get('executable'));
    const args = runner.args(provider,action,enabled());
    if (provider !== 'local') {
      const message = action === 'login' ? 'Start the official '+provider+' sign-in command?' :
        'Use '+provider+' in '+folder.name+'? The official CLI may send your prompt and project context to its provider and use billable credentials. Only continue for approved work.';
      if (await window.showWarningMessage(message,{modal:true},'Continue') !== 'Continue') return;
      if (!enabled()) throw Error('Cloud disabled.');
    }
    if (action !== 'ask') {
      const terminal = window.createTerminal({name:'Lithocode · '+provider, cwd:folder.uri, shellPath:binary, shellArgs:args});
      terminal.show();
      return;
    }
    if (!prompt?.trim() || Buffer.byteLength(prompt)>8000000) throw Error('Enter a prompt up to 8 MB.');
    if (job) throw Error('Wait for the current request.');
    post('started',provider);
    job = runner.start(binary,args,folder.uri.fsPath,prompt,post);
    try {post('status',await job.done);} finally {job=null;}
  }
  async function choose(action) {
    const options = action==='login' ? [] : ['local'];
    if (enabled()) options.push('codex','claude');
    if (!options.length) throw Error('Enable lithocode.allowCloud in user settings to sign in.');
    const provider = options.length===1 ? options[0] : await window.showQuickPick(options,{placeHolder:'Choose a CLI'});
    if (provider) await launch(provider,action);
  }
  register('open',open);
  register('openClaude',async()=>{
    if (!workspace.isTrusted) throw Error('Lithocode requires a trusted workspace.');
    if (!enabled()) {
      const choice = await window.showInformationMessage(
        'Enable Lithocode: Allow Cloud in user settings to open Claude Code, then try again.',
        'Open Settings');
      if (choice) await commands.executeCommand('workbench.action.openSettings','lithocode.allowCloud');
      return;
    }
    const id = 'anthropic.claude-code';
    const extension = vscode.extensions.getExtension(id);
    if (!extension) {
      await commands.executeCommand('extension.open',id);
      window.showInformationMessage('Install or enable Claude Code by Anthropic, then choose Open Claude Code again.');
      return;
    }
    const choice = await window.showInformationMessage(
      'Open Anthropic’s Claude Code for sign-in and chat? Check the active account and billing there. Your Lithocode draft stays here.',
      {modal:true}, 'Open Claude Code');
    if (!choice) return;
    const available = extension.packageJSON.contributes?.commands ?? [];
    const command = ['claude-vscode.sidebar.open','claude-vscode.editor.open']
      .find(name => available.some(item => item.command === name));
    if (!command) throw Error('Update Claude Code or open it from its icon in VS Code.');
    await commands.executeCommand(command);
  });
  register('terminal',()=>choose('terminal'));
  register('login',()=>choose('login'));
  register('selection',async()=>{
    const editor = window.activeTextEditor;
    if (!editor || editor.selection.isEmpty) throw Error('Select some code first.');
    const text = editor.document.getText(editor.selection);
    if (Buffer.byteLength(text)>7500000) throw Error('Select a smaller region.');
    pending = 'Explain this selection:\n\n'+text;
    await open();
    if (view && await post('draft',pending)) pending='';
  });
  register('reviewFile', () => require('./review')(vscode));
  const panda = fs.readFileSync(context.asAbsolutePath('media/panda.png')).toString('base64');
  const html = fs.readFileSync(context.asAbsolutePath('media/panel.html'),'utf8')
    .replace('__PANDA__',panda);
  context.subscriptions.push(
    workspace.onDidChangeConfiguration(e=>{if(e.affectsConfiguration('lithocode.allowCloud'))post('cloud',enabled());}),
    {dispose(){job?.cancel();}},
    window.registerWebviewViewProvider('lithocode.chat',{
      resolveWebviewView(panel) {
        view = panel;
        panel.webview.options = {enableScripts:true, localResourceRoots:[]};
        panel.onDidDispose(()=>{if(view===panel){view=null; job?.cancel();}});
        panel.webview.onDidReceiveMessage(async m=>{
          if (m.type==='ready') {
            post('cloud',enabled());
            if(pending){post('draft',pending);pending='';}
            return;
          }
          if (m.type==='cancel') {job?.cancel();return;}
          if (m.type==='openClaude') {await commands.executeCommand('lithocode.openClaude');return;}
          if (m.type==='settings') {commands.executeCommand('workbench.action.openSettings','lithocode.allowCloud');return;}
          if (locked || !['ask','login','terminal'].includes(m.type)) return;
          locked=true;
          try {await launch(m.provider,m.type,m.prompt);}
          catch(error){post('error',error.message);}
          finally {locked=false;post('idle',true);}
        });
        panel.webview.html = html.replaceAll('__NONCE__',crypto.randomBytes(20).toString('hex'));
      }
    },{webviewOptions:{retainContextWhenHidden:true}})
  );
}
module.exports={activate};
