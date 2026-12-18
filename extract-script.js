const fs = require('fs');
const html = fs.readFileSync('vscode/media/panel.html', 'utf8');
const m = html.match(/<script[^>]*>([\s\S]*?)<\/script>/);
if (!m) {
  console.log('no script found');
  process.exit(1);
}
fs.writeFileSync('panel-script.js', m[1]);
console.log('wrote panel-script.js,', m[1].length, 'chars');
