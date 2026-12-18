'use strict';
const {spawn} = require('node:child_process');
const path = require('node:path');
const os = require('node:os');
const fs = require('node:fs');
const readline = require('node:readline');

function executable(config, folders = []) {
  const binary = config || path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'bin', process.platform === 'win32' ? 'litho.exe' : 'litho');
  if (!path.isAbsolute(binary) || !fs.existsSync(binary) || !fs.statSync(binary).isFile()) {
    throw Error('Install Lithocode on the workspace host with cargo install --locked --path . or set lithocode.executable in user or Remote settings to an absolute path outside the workspace.');
  }
  const real = fs.realpathSync(binary);
  const key = p => process.platform === 'win32' ? p.toLowerCase() : p;
  for (const folder of folders || []) {
    let root;
    try { root = fs.realpathSync(folder); } catch { continue; }
    const relative = path.relative(key(root), key(real));
    if (relative && !relative.startsWith('..') && !path.isAbsolute(relative)) {
      throw Error('The Lithocode executable is inside the workspace. Install it on the workspace host outside the project and set lithocode.executable in user or Remote settings to that absolute path.');
    }
  }
  return binary;
}

function args(provider, action, allowCloud, useApiKey = false) {
  if (!['local', 'codex', 'claude'].includes(provider)) throw Error('Unknown provider.');
  if (provider !== 'local' && !allowCloud) throw Error('Cloud providers are disabled. Enable lithocode.allowCloud in user or Remote settings on the workspace host if your organization permits it.');
  if (provider === 'local') {
    if (action === 'terminal') return [];
    if (action === 'ask') return ['--jsonl', '--tools', 'read', '--ephemeral', '--single-step'];
    throw Error('Unknown action.');
  }
  if (!['ask','login','terminal'].includes(action)) throw Error('Unknown action.');
  const argv = ['cloud',provider];
  if (action !== 'terminal') argv.push('--'+action);
  if (provider === 'claude' && useApiKey) argv.push('--use-api-key');
  return argv;
}

// Also protect users running a CLI built before the default changed.
function childEnv(argv, env = process.env) {
  if (argv[0] !== 'cloud' || argv[1] !== 'claude' || argv.includes('--use-api-key')) return env;
  return Object.fromEntries(Object.entries(env).filter(([key]) => key.toUpperCase() !== 'ANTHROPIC_API_KEY'));
}

// The local CLI and Claude's cloud ask action both emit allowed JSONL events.
// Codex and other cloud output is plain text.
function structured(argv) {
  const cloud = argv.indexOf('cloud');
  return argv.includes('--jsonl') || (cloud >= 0 && argv[cloud + 1] === 'claude' && argv.includes('--ask'));
}

function toolEvent(data) {
  if (typeof data?.input !== 'string') return data;
  try {
    const input = JSON.parse(data.input);
    return {...data, input: input && typeof input === 'object' ? input : {}};
  } catch {
    return {...data, input: data.input ? {input: data.input} : {}};
  }
}

function start(binary, argv, cwd, prompt, emit) {
  const local = argv.includes('--jsonl');
  const jsonl = structured(argv);
  const child = spawn(binary, argv, {cwd, env:childEnv(argv), shell:false, windowsHide:true, detached:process.platform !== 'win32', stdio:['pipe','pipe','pipe']});
  let stopped = false, failure = '', errors = '', complete = false;
  child.stdin.on('error', e => { if (e.code !== 'EPIPE') failure = e.message; });
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', data => {errors = (errors + data).slice(-2048);});
  if (jsonl) {
    const lines = readline.createInterface({input:child.stdout, crlfDelay:Infinity});
    lines.on('line', line => {
      if (stopped) return;
      try {
        const {type, data, error} = JSON.parse(line);
        if (type === 'text') emit('text', data.text);
        if (type === 'status') emit('status', data.status);
        if (type === 'tool') emit('tool', toolEvent(data));
        if (type === 'toolDelta') emit('toolDelta', data);
        if (type === 'toolResult') emit('toolResult', data);
        if (type === 'error') failure = error;
        if (type === 'result') {
          complete = true;
          if (data.truncated) emit('text', '\n[Output limit reached]');
        }
      } catch { failure = 'Unexpected CLI output. Update Lithocode.'; }
    });
  } else {
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', data => {if (!stopped) emit('text',data);});
  }
  const done = new Promise((resolve,reject) => {
    child.once('error',reject);
    child.once('close', code => {
      if (stopped) resolve('Cancelled');
      else if (code || code === null || failure || (jsonl && !complete)) reject(Error(failure || errors.trim() || 'CLI stopped without a result.'));
      else resolve('Ready');
    });
  });
  child.stdin.end(prompt);
  return {done, cancel() {
    if (stopped || !child.pid || child.exitCode !== null) return;
    stopped = true;
    if (process.platform === 'win32') {
      const kill = spawn(path.join(process.env.SystemRoot,'System32','taskkill.exe'), ['/PID',String(child.pid),'/T','/F'],{windowsHide:true,stdio:'ignore'});
      kill.on('error',()=>child.kill());
    } else {
      try {process.kill(-child.pid,'SIGTERM');} catch {child.kill();}
    }
  }};
}
module.exports = {executable,args,start,childEnv};
