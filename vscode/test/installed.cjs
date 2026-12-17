const vscode = require('vscode');
const fs=require('node:fs');
exports.run=async function(){
 const report=process.env.LITHO_TEST_REPORT;
 try{
 const ext=vscode.extensions.getExtension('cameronfenton.lithocode');
 if(!ext)throw new Error('Extension missing');
 if(!ext.extensionPath.toLowerCase().startsWith(process.env.LITHO_TEST_EXTENSIONS.toLowerCase()))throw Error('Unexpected extension location');
 await ext.activate();
 const commands=await vscode.commands.getCommands();
 for(const id of ['open','selection','terminal','login','openClaude','reviewFile'])if(!commands.includes('lithocode.'+id))throw new Error('Missing '+id);
 if(vscode.workspace.getConfiguration('lithocode').get('allowCloud')!==false)throw new Error('Cloud unexpectedly enabled');
 await vscode.commands.executeCommand('lithocode.open');
 const doc=await vscode.workspace.openTextDocument({content:'function fixture() {}',language:'javascript'});
 const editor=await vscode.window.showTextDocument(doc);
 editor.selection=new vscode.Selection(0,0,0,19);
 await vscode.commands.executeCommand('lithocode.selection');
 fs.writeFileSync(report,JSON.stringify({activated:ext.isActive,commands:true,selection:true,cloudDefault:false}));
 }catch(e){fs.writeFileSync(report,JSON.stringify({error:e.message}));throw e}
};
