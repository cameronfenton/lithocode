'use strict';

module.exports = async function reviewFile({workspace, window, extensions, commands}) {
  if (!workspace.isTrusted) throw Error('Lithocode requires a trusted workspace.');
  const uri = window.activeTextEditor?.document.uri;
  if (!uri || !workspace.getWorkspaceFolder(uri)) throw Error('Open a workspace file first.');
  const extension = extensions.getExtension('vscode.git');
  if (!extension) throw Error('The built-in Git extension is unavailable.');
  const git = (await extension.activate()).getAPI(1);
  const repo = git.getRepository(uri);
  if (!repo) throw Error('The active file is outside Git.');
  const match = change => change.uri.toString() === uri.toString();
  const working = repo.state.workingTreeChanges.find(match);
  const staged = repo.state.indexChanges.find(match);
  if (!working && !staged) throw Error('No changes to review.');
  const view = working && staged
    ? await window.showQuickPick(['Unstaged', 'Staged'], {placeHolder:'Review changes'})
    : working ? 'Unstaged' : 'Staged';
  if (!view) return;
  const index = git.toGitUri(uri, '');
  const base = view === 'Staged' ? git.toGitUri(staged.originalUri || uri, 'HEAD') : index;
  const target = view === 'Staged' ? index : uri;
  await commands.executeCommand('vscode.diff', base, target, view + ' changes: ' + workspace.asRelativePath(uri));
};

/** Open a proposed before/after edit side by side with vscode.diff. */
module.exports.openDiff = async function openDiff({workspace, commands}, path, before, after) {
  if (typeof workspace.openTextDocument !== 'function') throw Error('VS Code cannot open a proposed diff.');
  const left = await workspace.openTextDocument({content:String(before||'').slice(0,8000000), language:'plaintext'});
  const right = await workspace.openTextDocument({content:String(after||'').slice(0,8000000), language:'plaintext'});
  await commands.executeCommand('vscode.diff', left.uri, right.uri, 'Lithocode: '+String(path||'proposed edit'));
};
