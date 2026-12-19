'use strict';
const vscode = require('vscode');
const fs = require('node:fs');
const crypto = require('node:crypto');
const runner = require('./runner');

function activate(context) {
  const {window,workspace,commands,env} = vscode;
  const config = () => workspace.getConfiguration('lithocode');
  const enabled = () => config().get('allowCloud',false) === true;
  const useApiKey = () => config().get('claudeUseApiKey',false) === true;
  const billing = () => useApiKey() ? 'API key' : 'Claude sign-in';
  const confirmEdits = () => config().get('confirmWorkspaceEdits',true) !== false;
  const open = () => commands.executeCommand('lithocode.chat.focus');
  let view, job, pending = '', locked = false;
  const saved = context.workspaceState?.get('lithocode.state') || {};
  const state = {
    provider: ['local','codex','claude'].includes(saved.provider) ? saved.provider : 'local',
    history: Array.isArray(saved.history) ? saved.history : [],
    draft: typeof saved.draft === 'string' ? saved.draft : '',
    reply: typeof saved.reply === 'string' ? saved.reply : '',
    mode: ['read','ask','auto'].includes(saved.mode) ? saved.mode : 'ask'
  };
  const save = () => { Promise.resolve(context.workspaceState?.update('lithocode.state', state)).catch(()=>{}); };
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
    const binary = runner.executable(config().get('executable'), folders.map(folder => folder.uri.fsPath));
    const claude = provider === 'claude';
    const optIn = claude && useApiKey();
    const args = runner.args(provider,action,enabled(),optIn);
    if (provider !== 'local') {
      if (optIn && !process.env.ANTHROPIC_API_KEY) throw Error('API key billing requires ANTHROPIC_API_KEY on the workspace host. Turn off lithocode.claudeUseApiKey for Claude sign-in.');
      const message = action === 'login' ? 'Start the official '+provider+' sign-in command?' :
        'Use '+provider+' in '+folder.name+'? The official CLI may send your prompt and project context to its provider and use billable credentials. Only continue for approved work.';
      const notice = claude ? 'Billing mode: '+billing()+'. ' : '';
      if (await window.showWarningMessage(notice+message,{modal:true},'Continue') !== 'Continue') return;
      if (!enabled()) throw Error('Cloud disabled. Enable lithocode.allowCloud in user or Remote settings on the workspace host if permitted.');
      if (claude && optIn !== useApiKey()) throw Error('Billing mode changed. Review it and try again.');
    }
    if (action !== 'ask') {
      const env = claude && !optIn ? {ANTHROPIC_API_KEY:null} : undefined;
      const terminal = window.createTerminal({name:'Lithocode · '+provider, cwd:folder.uri, shellPath:binary, shellArgs:args,env});
      terminal.show();
      return;
    }
    if (!prompt?.trim() || Buffer.byteLength(prompt)>8000000) throw Error('Enter a prompt up to 8 MB.');
    if (job) throw Error('Wait for the current request.');
    post('started',provider);
    state.history.push({provider,prompt,q:prompt.trim()});
    job = runner.start(binary,args,folder.uri.fsPath,prompt,post);
    try {post('status',await job.done);} finally {job=null;}
  }
  async function choose(action) {
    const options = action==='login' ? [] : ['local'];
    if (enabled()) options.push('codex','claude');
    if (!options.length) throw Error('Enable lithocode.allowCloud in user or Remote settings on the workspace host to sign in.');
    const provider = options.length===1 ? options[0] : await window.showQuickPick(options,{placeHolder:'Choose a CLI'});
    if (provider) await launch(provider,action);
  }
  register('open',open);
  register('openClaude',async()=>{
    if (!workspace.isTrusted) throw Error('Lithocode requires a trusted workspace.');
    if (!enabled()) {
      const choice = await window.showInformationMessage(
        'Enable Lithocode: Allow Cloud in user or Remote settings on the workspace host to open Claude Code, then try again.',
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
    const hasKey = Boolean(process.env.ANTHROPIC_API_KEY);
    const warn = hasKey ? window.showWarningMessage : window.showInformationMessage;
    const choice = await warn(
      (hasKey ? 'ANTHROPIC_API_KEY is present. Anthropic’s separate extension may use API billing even when Lithocode uses Claude sign-in. ' : '') +
      'Open Claude Code? Check the active account and billing there. Your Lithocode draft stays here.',
      {modal:true}, 'Open Claude Code');
    if (choice !== 'Open Claude Code' || !enabled() || !workspace.isTrusted) return;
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
    const doc = editor.document;
    const startLine = doc.lineAt(editor.selection.start).lineNumber + 1;
    const endLine = doc.lineAt(editor.selection.end).lineNumber + 1;
    const where = workspace.asRelativePath(doc.uri) + (startLine === endLine ? ':'+startLine : ':'+startLine+'-'+endLine);
    pending = 'Explain this selection in '+where+':\n\n'+text;
    await open();
    if (view && await post('draft',pending)) pending='';
  });
  register('appendSelection',async()=>{
    const editor = window.activeTextEditor;
    if (!editor || editor.selection.isEmpty) throw Error('Select some code first.');
    const text = editor.document.getText(editor.selection);
    if (Buffer.byteLength(text)>7500000) throw Error('Select a smaller region.');
    const doc = editor.document;
    const startLine = doc.lineAt(editor.selection.start).lineNumber + 1;
    const endLine = doc.lineAt(editor.selection.end).lineNumber + 1;
    const where = workspace.asRelativePath(doc.uri) + (startLine === endLine ? ':'+startLine : ':'+startLine+'-'+endLine);
    const block = where+'\n'+text;
    const draft = state.draft ? state.draft.replace(/\s+$/,'')+'\n\n'+block : block;
    state.draft = draft.slice(0,8000000);
    await open();
    if (view) post('draft',state.draft);
  });
  register('reviewFile', () => require('./review')(vscode));
  const panda = fs.readFileSync(context.asAbsolutePath('media/panda.png')).toString('base64');
  const html = fs.readFileSync(context.asAbsolutePath('media/panel.html'),'utf8')
    .replace('__PANDA__',panda);
  context.subscriptions.push(
    workspace.onDidChangeConfiguration(e=>{
      if(e.affectsConfiguration('lithocode.allowCloud'))post('cloud',enabled());
      if(e.affectsConfiguration('lithocode.claudeUseApiKey'))post('billing',billing());
      if(e.affectsConfiguration('lithocode.confirmWorkspaceEdits'))post('confirm',confirmEdits());
    }),
    {dispose(){job?.cancel();}},
    window.registerWebviewViewProvider('lithocode.chat',{
      resolveWebviewView(panel) {
        view = panel;
        panel.webview.options = {enableScripts:true, localResourceRoots:[]};
        panel.onDidDispose(()=>{if(view===panel){view=null; job?.cancel();}});
        panel.webview.onDidReceiveMessage(async m=>{
          if (m.type==='ready') {
            post('billing',billing());
            post('cloud',enabled());
            post('confirm',confirmEdits());
            post('state',{provider:state.provider,history:state.history,draft:state.draft,reply:state.reply,mode:state.mode});
            if(pending){post('draft',pending);pending='';}
            return;
          }
          if (m.type==='draft') {state.draft=String(m.value||'').slice(0,8000000);save();return;}
          if (m.type==='provider') {if(['local','codex','claude'].includes(m.value)){state.provider=m.value;save();}return;}
          if (m.type==='mode') {if(['read','ask','auto'].includes(m.value)){state.mode=m.value;save();}return;}
          if (m.type==='copy') {
            const text=String(m.text||'').slice(0,200000);
            if(text) env.clipboard.writeText(text);
          }
          if (m.type==='answer') {
            const text=String(m.text||'').slice(0,200000);
            if(text){
              const last=state.history.at(-1);
              if(last&&last.a===undefined&&last.provider===state.provider)last.a=text;
              else state.history.push({provider:state.provider,a:text});
              save();
            }
            return;
          }
          if (m.type==='newChat') {state.history=[];state.reply='';save();post('newChat');return;}
          if (m.type==='cancel') {job?.cancel();return;}
          if (m.type==='openClaude') {await commands.executeCommand('lithocode.openClaude');return;}
          if (m.type==='openDiff') {
            await require('./review').openDiff(vscode, m.path, m.before, m.after);
            return;
          }
          if (m.type==='files') {
            const uris = typeof workspace.findFiles === 'function'
              ? await workspace.findFiles('**/*','**/{node_modules,target,.git,.lithocode}/**',200)
              : [];
            post('files', uris.map(uri => workspace.asRelativePath(uri)).filter(Boolean));
            return;
          }
          if (m.type==='openPath') {
            const match = String(m.path||'').match(/^([\w./-]+)(?::(\d+)(?:-(\d+))?)?$/);
            const folders = workspace.workspaceFolders;
            if (match && folders?.length) {
              const target = await workspace.openTextDocument(vscode.Uri.joinPath(folders[0].uri,match[1]));
              const editor = await window.showTextDocument(target);
              const line = Math.max(0,Math.min(Number(match[2]||1)-1,target.lineCount-1));
              editor.revealRange(new vscode.Range(line,0,line,0));
              editor.selection = new vscode.Selection(line,0,line,0);
            }
            return;
          }
          if (m.type==='settings') {commands.executeCommand('workbench.action.openSettings','lithocode.allowCloud');return;}
          if (locked || !['ask','login','terminal'].includes(m.type)) return;
          locked=true;
          try {state.provider=m.provider;save();await launch(m.provider,m.type,m.prompt);}
          catch(error){post('error',error.message);}
          finally {locked=false;post('idle',true);}
        });
        panel.webview.html = html.replaceAll('__NONCE__',crypto.randomBytes(20).toString('hex'));
      }
    },{webviewOptions:{retainContextWhenHidden:true}})
  );
}
module.exports={activate};
