
const api=acquireVsCodeApi(), get=id=>document.getElementById(id);
const provider=get('provider'), promptBox=get('prompt'), output=get('output'), statusBox=get('status');
let reply='', billing='Claude sign-in', confirmEdits=true;
let toolDetail=null, toolCard=null, genRow=null;
const GLYPH={read:'📖',list:'🗂',search:'🔎',grep:'🔎',glob:'🗂',edit:'✏️',write:'✏️',apply:'✏️',bash:'⌨️',shell:'⌨️',run:'⌨️',fetch:'🌐',web:'🌐'};
const LABELS={'Counting context':'Counting context…','Summarizing older context':'Summarizing older context…','Summarized older context':'Summarized older context','Generating':'Generating…'};
function scrollEnd(){output.scrollTop=output.scrollHeight;}
let autoScroll=true;
if(typeof output.addEventListener==='function')output.addEventListener('scroll',()=>{autoScroll=output.scrollTop+output.clientHeight>=output.scrollHeight-24;});
function follow(){if(autoScroll)scrollEnd();}
function clearStream(){output.replaceChildren();reply='';toolCard=null;toolDetail=null;genRow=null;get('copy').hidden=true;}
function settleTool(failed){
 if(!toolCard)return;
 toolCard.classList.remove('running');
 toolCard.classList.add(failed?'failed':'done');
 const state=toolCard.querySelector('.state');
 if(state)state.textContent=failed?'✕':'✓';
 const spinner=toolCard.querySelector('.spinner');
 if(spinner)spinner.remove();
 toolCard=null;toolDetail=null;
}
function settleGen(){if(genRow){genRow.remove();genRow=null;}}
function ensureGen(label){
 if(genRow){if(label)genRow.querySelector('.label').textContent=label;return genRow;}
 settleGen();
 const row=document.createElement('div');row.className='gen';
 const dots=document.createElement('span');dots.className='dots';
 for(let i=0;i<3;i++)dots.append(document.createElement('i'));
 const text=document.createElement('span');text.className='label';text.textContent=LABELS[label]||label||'Generating…';
 row.append(dots,text);output.append(row);genRow=row;scrollEnd();
 return row;
}
function toolArgs(input){
 const parts=[];
 for(const [k,v] of Object.entries(input||{})){
  if(typeof v==='string')parts.push(k+': '+v);
  else parts.push(k+': '+JSON.stringify(v));
 }
 return parts.join('\n');
}
function isDivider(line, header) {
  const cells = (s) =>
    s
      .trim()
      .replace(/^\||\|$/g, '')
      .split('|');
  const parts = cells(line);
  return (
    parts.length > 1 &&
    parts.length === cells(header).length &&
    parts.every((s) => /^:?-{3,}:?$/.test(s.trim()))
  );
}
function highlight(parent, text, lang) {
  if (!/^(rust|rs|js|javascript|ts|typescript|py|python)$/i.test(lang)) {
    parent.textContent = text;
    return;
  }
  const token =
    /"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|\b(?:fn|pub|let|mut|use|struct|impl|const|function|class|async|await|def|return|if|else|for|in|while|match|import|from|true|false|None|True|False)\b/g;
  let at = 0;
  for (const m of text.matchAll(token)) {
    parent.append(document.createTextNode(text.slice(at, m.index)));
    const span = document.createElement('span');
    span.className = /^['"]/.test(m[0]) ? 'str' : 'kw';
    span.textContent = m[0];
    parent.append(span);
    at = m.index + m[0].length;
  }
  parent.append(document.createTextNode(text.slice(at)));
}
function renderMarkdown(src) {
  if (src.length > 64000) return;
  output.replaceChildren();
  const lines = src.split(/\r?\n/);
  let i = 0;
  const inline = (parent, s) => {
    let at = 0;
    const re = /(`[^`]*`|\*\*[^*]+\*\*|\*[^*]+\*)/g;
    let m;
    while ((m = re.exec(s))) {
      parent.append(document.createTextNode(s.slice(at, m.index)));
      const tag =
        m[0][0] === '`' ? 'code' : m[0].startsWith('**') ? 'strong' : 'em';
      const n = document.createElement(tag);
      n.textContent = m[0].slice(
        tag === 'code' ? 1 : tag === 'strong' ? 2 : 1,
        tag === 'code' ? -1 : tag === 'strong' ? -2 : -1,
      );
      parent.append(n);
      at = re.lastIndex;
    }
    parent.append(document.createTextNode(s.slice(at)));
  };
  while (i < lines.length) {
    let line = lines[i];
    if (/^\s*```/.test(line)) {
      const lang = line.trim().slice(3).trim();
      let code = [];
      i++;
      while (i < lines.length && !/^\s*```/.test(lines[i]))
        code.push(lines[i++]);
      i++;
      const pre = document.createElement('pre'),
        el = document.createElement('code');
      highlight(el, code.join('\n'), lang);
      if (lang) el.className = 'language-' + lang.replace(/[^\w+-]/g, '');
      pre.append(el);
      output.append(pre);
      continue;
    }
    const list = line.match(/^\s*(?:([-*+])\s+|(\d+)[.)]\s+)(.*)$/);
    if (list) {
      const ordered = Boolean(list[2]);
      const group = document.createElement(ordered ? 'ol' : 'ul');
      while (i < lines.length) {
        const item = lines[i].match(/^\s*(?:([-*+])\s+|(\d+)[.)]\s+)(.*)$/);
        if (!item || Boolean(item[2]) !== ordered) break;
        const li = document.createElement('li');
        inline(li, item[3]);
        group.append(li);
        i++;
      }
      output.append(group);
      continue;
    }
    if (
      line.includes('|') &&
      i + 1 < lines.length &&
      isDivider(lines[i + 1], line)
    ) {
      const rows = [line];
      i += 2;
      while (i < lines.length && lines[i].includes('|')) rows.push(lines[i++]);
      const table = document.createElement('table');
      rows.forEach((r, ri) => {
        const tr = document.createElement('tr');
        r.replace(/^\s*\|/, '')
          .replace(/\|\s*$/, '')
          .split('|')
          .forEach((c) => {
            const cell = document.createElement(ri ? 'td' : 'th');
            inline(cell, c.trim());
            tr.append(cell);
          });
        table.append(tr);
      });
      output.append(table);
      continue;
    }
    if (!line.trim()) {
      output.append(document.createElement('br'));
      i++;
      continue;
    }
    const h = line.match(/^(#{1,6})\s+(.*)$/),
      el = document.createElement(h ? 'h' + h[1].length : 'p');
    inline(el, h ? h[2] : line);
    output.append(el);
    i++;
  }
  linkify(output);
  linkifyPaths(output);
}
// Turn plain http(s) URLs in rendered text into safe links.
function linkify(root) {
  const walk = node => {
    const children = node.childNodes ? [...node.childNodes] : [];
    for (const child of children) {
      if (child.nodeType === 3 && /https?:\/\//.test(child.textContent)) {
        const frag = document.createDocumentFragment();
        let at = 0;
        for (const m of child.textContent.matchAll(/https?:\/\/[^\s<>"')\]]+/g)) {
          frag.append(document.createTextNode(child.textContent.slice(at, m.index)));
          const a = document.createElement('a');
          a.href = m[0];
          a.textContent = m[0];
          frag.append(a);
          at = m.index + m[0].length;
        }
        frag.append(document.createTextNode(child.textContent.slice(at)));
        node.replaceChild(frag, child);
      } else if (child.nodeType === 1) walk(child);
    }
  };
  walk(root);
}
// Workspace-relative paths with an optional line range become links too.
function linkifyPaths(root) {
 const walk = node => {
  const children = node.childNodes ? [...node.childNodes] : [];
  for (const child of children) {
   if (child.nodeType === 3 && /[\w.-]+\/[\w.-]+/.test(child.textContent)) {
    const frag = document.createDocumentFragment();
    let at = 0;
    for (const m of child.textContent.matchAll(/(?:^|[\s(])((?:[\w.-]+\/)+[\w.-]+\.[\w]+)(?::(\d+)(?:-(\d+))?)?/g)) {
     const start = m.index + m[0].indexOf(m[1]);
     frag.append(document.createTextNode(child.textContent.slice(at, start)));
     const a = document.createElement('a');
     a.href = 'litho-path:' + m[1] + (m[2] ? ':' + m[2] + (m[3] ? '-' + m[3] : '') : '');
     a.textContent = m[1] + (m[2] ? ':' + m[2] + (m[3] ? '-' + m[3] : '') : '');
     frag.append(a);
     at = start + m[0].slice(m[0].indexOf(m[1])).length;
    }
    frag.append(document.createTextNode(child.textContent.slice(at)));
    node.replaceChild(frag, child);
   } else if (child.nodeType === 1) walk(child);
  }
 };
 walk(root);
}
// Links open in the browser; the webview itself never navigates.
if(typeof output.addEventListener==='function')output.addEventListener('click',e=>{
 const link=e.target&&e.target.closest?e.target.closest('a'):null;
 if(!link)return;
 if(link.protocol==='litho-path:')api.postMessage({type:'openPath',path:link.href.slice('litho-path:'.length)});
 else if(typeof api.openExternal==='function')api.openExternal(link.href);
});
function refresh(){
 const local=provider.value==='local';
 get('login').hidden=local;
 get('hint').textContent=local?'Read-only · One question at a time'+(confirmEdits?'':' · Confirmation off'):
   (provider.value==='claude'?billing+' · ':'')+'Official CLI · may send project context to the provider';
}
function busy(on){for(const id of ['ask','terminal','login','provider','openClaude','newChat'])get(id).disabled=on;get('stop').disabled=!on;}
get('openClaude').onclick=()=>api.postMessage({type:'openClaude'});
function send(type){api.postMessage({type,provider:provider.value,prompt:type==='ask'?promptBox.value:undefined});}
for(const id of ['settings','terminal','login','ask','newChat'])get(id).onclick=()=>{if(id==='ask')busy(true);if(id==='newChat')clearStream();send(id);};
get('stop').onclick=()=>send('cancel');
get('copy').onclick=()=>{if(reply)api.postMessage({type:'copy',text:reply});};
promptBox.oninput=()=>api.postMessage({type:'draft',value:promptBox.value});
provider.onchange=()=>{clearStream();refresh();};
promptBox.onkeydown=e=>{if((e.ctrlKey||e.metaKey)&&e.key==='Enter'){e.preventDefault();get('ask').click();}};
window.addEventListener('message',({data:{type,value}})=>{
 if(type==='billing'){billing=value;refresh();}
 if(type==='confirm'){confirmEdits=value;refresh();}
 if(type==='cloud'){for(const option of provider.options)if(option.value!=='local')option.disabled=!value;if(!value)provider.value='local';refresh();}
 if(type==='state'){
  if(['local','codex','claude'].includes(value.provider))provider.value=value.provider;
  promptBox.value=value.draft||'';
  clearStream();
  if(value.reply)output.append(document.createTextNode(value.reply));
  for(const item of value.history||[]){
   const q=document.createElement('p');q.className='qa';q.textContent='You ('+(item.provider||'local')+'): '+item.q;
   const a=document.createElement('p');a.textContent='Lithocode: '+item.a;
   output.append(q,a);
  }
  refresh();return;
 }
 if(type==='newChat'){clearStream();get('copy').hidden=true;statusBox.textContent='Ready';statusBox.className='';return;}
 if(type==='draft'){promptBox.value=value;promptBox.focus();}
 if(type==='started'){clearStream();statusBox.textContent='Starting '+value+'…';statusBox.className='';}
 if(type==='text'){settleTool();settleGen();reply+=value;output.append(document.createTextNode(value));follow();}
 if(type==='tool'||type==='toolDelta'){
  settleGen();
  if(!toolCard||type==='tool'||toolCard.dataset.name!==value.name){
   settleTool();
   const el=document.createElement('div');el.className='tool running';el.dataset.name=value.name;
   const head=document.createElement('div');head.className='head';
   const glyph=document.createElement('span');glyph.className='glyph';glyph.textContent=GLYPH[value.name]||'⚙';
   const name=document.createElement('span');name.className='name';name.textContent=value.name;
   toolDetail=document.createElement('span');toolDetail.className='detail';
   const state=document.createElement('span');state.className='state';
   const spinner=document.createElement('span');spinner.className='spinner';
   state.append(spinner);
   head.append(glyph,name,toolDetail,state);
   el.append(head);output.append(el);toolCard=el;
  }
  if(type==='tool'){
   const args=toolArgs(value.input);
   if(args){
    const pre=document.createElement('div');pre.className='args';pre.textContent=args.slice(0,600);
    toolCard.append(pre);
   }
   toolDetail.textContent=args.split('\n')[0].slice(0,120);
  }
  scrollEnd();
 }
 if(type==='toolResult'){
  settleTool(Boolean(value.error));
  follow();
 }
 if(type==='status'){
  statusBox.textContent=value;
  if(/generat/i.test(value||''))ensureGen('Generating');
  else if(LABELS[value])ensureGen(value);
  else{settleTool();settleGen();}
 }
 if(type==='error'){settleTool();settleGen();statusBox.className='bad';statusBox.textContent=value;}
 if(type==='idle'){busy(false);settleTool();settleGen();if(reply){renderMarkdown(reply);get('copy').hidden=false;}api.postMessage({type:'answer',text:reply});}
});
send('ready');
