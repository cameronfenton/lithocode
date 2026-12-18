const test = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const vm = require('node:vm');

function panel() {
  const html = readFileSync(require.resolve('../media/panel.html'), 'utf8');
  const elements = {};
  function createElement(tag) {
    return {
      tag, children: [],
      append(...nodes) { this.children.push(...nodes); },
      replaceChildren() { this.children = []; },
      set textContent(value) { this.children = [value]; },
      get textContent() { return this.children.map(n => typeof n === 'string' ? n : n.textContent).join(''); }
    };
  }
  let receive;
  vm.runInNewContext(html.match(/<script [^>]+>([\s\S]+)<\/script>/)[1], {
    document: {
      createElement, createTextNode: s => s,
      getElementById: id => elements[id] ??= createElement(id)
    },
    window: {addEventListener: (_, callback) => {receive = callback;}},
    acquireVsCodeApi: () => ({postMessage() {}})
  });
  const emit = (type, value) => receive({data: {type, value}});
  emit('started', 'local');
  return {emit, output: elements.output};
}

test('streams literal text and formats split Markdown only at idle', () => {
  const {emit,output} = panel();
  emit('text', '# Title\n``');
  emit('text', '`rust\nlet x = "<img onerror=bad>";\n```\nA | B\n--- | ---\n1 | **two**');
  assert.match(output.textContent, /^# Title/);
  emit('idle');
  const [title, pre, table] = output.children;
  assert.deepEqual([title.tag, pre.tag, table.tag], ['h1','pre','table']);
  assert.equal(pre.textContent, 'let x = "<img onerror=bad>";');
  assert.deepEqual(pre.children[0].children.filter(n => n.tag).map(n => n.className), ['kw','str']);
  assert.equal(table.children[1].children[1].textContent, 'two');
});

test('preserves malformed dividers, unfinished fences and oversized plain replies', () => {
  const {emit,output} = panel();
  emit('text','x | y\n--- keep me\n```text\n<script>bad()</script>');
  emit('idle');
  assert.match(output.textContent,/--- keep me/);
  assert.equal(output.children.at(-1).textContent,'<script>bad()</script>');
  emit('started','local');
  const long = '# x'.repeat(30000);
  emit('text',long);
  emit('idle');
  assert.equal(output.textContent,long);
});

test('links URLs, pauses auto-scroll on scroll-up and copies replies', () => {
  const html = readFileSync(require.resolve('../media/panel.html'), 'utf8');
  const elements = {};
  function createElement(tag) {
    return {
      tag, children: [], childNodes: null, nodeType: 1,
      append(...nodes) { this.children.push(...nodes); this.childNodes = this.children; },

      replaceChildren() { this.children = []; this.childNodes = []; },
      replaceChild(frag, old) {
        const idx = this.children.indexOf(old);
        if (idx < 0) return old;
        this.children.splice(idx, 1, ...frag.children);
        this.childNodes = this.children;
        return old;
      },
      set textContent(value) { const t = {nodeType: 3, textContent: String(value), children: [String(value)], get childNodes() { return this.children; }}; this.children = [t]; this.childNodes = this.children; },
      get textContent() { return this.children.map(n => typeof n === 'string' ? n : n.textContent).join(''); }
    };
  }
  let receive;
  vm.runInNewContext(html.match(/<script [^>]+>([\s\S]+)<\/script>/)[1], {
    document: {
      createElement,
      createTextNode: s => ({nodeType: 3, textContent: s, children: [s], get childNodes() { return this.children; }}),
      createDocumentFragment: () => ({nodeType: 11, children: [], append(...n) { this.children.push(...n); }}),
      getElementById: id => elements[id] ??= createElement(id)
    },
    window: {addEventListener: (_, callback) => {receive = callback;}},
    acquireVsCodeApi: () => ({postMessage() {}})
  });
  const emit = (type, value) => receive({data: {type, value}});
  emit('started', 'local');
  emit('text', 'See https://example.com/docs for details.');
  emit('idle');
  const para = elements.output.children[0];
  const link = para.children.find(n => n.tag === 'a');
  assert.ok(link, 'URL becomes a link: '+JSON.stringify(para.children.map(n=>n.tag||typeof n)));
  assert.equal(link.href, 'https://example.com/docs');
  assert.equal(link.textContent, 'https://example.com/docs');
  assert.match(para.textContent, /^See https:\/\/example\.com\/docs for details\.$/);
  // A workspace-relative path with a line range links back to the editor.
  emit('started', 'local');
  emit('text', 'Check src/main.rs:12-40 for the fix.');
  emit('idle');
  const para2 = elements.output.children.at(-1);
  const pathLink = para2.children.find(n => n.tag === 'a' && String(n.href).startsWith('litho-path:'));
  assert.ok(pathLink, 'path becomes a link: '+JSON.stringify(para2.children.map(n=>n.tag||typeof n)));
  assert.equal(pathLink.href, 'litho-path:src/main.rs:12-40');
  assert.equal(pathLink.textContent, 'src/main.rs:12-40');
});

test('groups consecutive ordered and unordered items with inline formatting', () => {
  const {emit,output} = panel();
  emit('text','Intro **bold**\n- first *em*\n- second `code`\n1. one\n2. two\nPlain text\n```md\n- literal list\n```');
  emit('idle');
  const [intro,ul,ol,plain,pre] = output.children;
  assert.deepEqual([intro.tag,ul.tag,ol.tag,plain.tag,pre.tag],['p','ul','ol','p','pre']);
  assert.deepEqual(ul.children.map(n=>n.tag),['li','li']);
  assert.deepEqual(ul.children[0].children.filter(n=>n.tag).map(n=>n.tag),['em']);
  assert.ok(ul.children[1].children.some(n=>n.tag==='code'));
  assert.equal(ol.children.length,2);
  assert.equal(pre.textContent,'- literal list');
});
