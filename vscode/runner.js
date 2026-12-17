'use strict';
const {spawn} = require('node:child_process');
const path = require('node:path');
const os = require('node:os');
const fs = require('node:fs');
const readline = require('node:readline');

function executable(config) {
  const binary = config || path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'bin', process.platform === 'win32' ? 'litho.exe' : 'litho');
  if (!path.isAbsolute(binary) || !fs.existsSync(binary) || !fs.statSync(binary).isFile()) {
    throw Error('Install Lithocode with cargo install --locked --path . or set lithocode.executable to its absolute path.');
  }
  return binary;
}

function args(provider, action, allowCloud) {
  if (!['local', 'codex', 'claude'].includes(provider)) throw Error('Unknown provider.');
  if (provider !== 'local' && !allowCloud) throw Error('Cloud providers are disabled. Enable lithocode.allowCloud in user settings if your organization permits it.');
  if (action === 'login' && provider !== 'local') return ['cloud', provider, '--login'];
  if (action === 'terminal') return provider === 'local' ? [] : ['cloud', provider];
  if (action !== 'ask') throw Error('Unknown action.');
  return provider === 'local' ? ['--jsonl', '--tools', 'read', '--ephemeral'] : ['cloud', provider, '--ask'];
}

function start(binary, argv, cwd, prompt, emit) {
  const local = argv.includes('--jsonl');
  const child = spawn(binary, argv, {cwd, shell:false, windowsHide:true, detached:process.platform !== 'win32', stdio:['pipe','pipe','pipe']});
  let stopped = false, failure = '', errors = '', complete = false;
  child.stdin.on('error', e => { if (e.code !== 'EPIPE') failure = e.message; });
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', data => {errors = (errors + data).slice(-2048);});
  if (local) {
    const lines = readline.createInterface({input:child.stdout, crlfDelay:Infinity});
    lines.on('line', line => {
      if (stopped) return;
      try {
        const {type, data, error} = JSON.parse(line);
        if (type === 'text') emit('text', data.text);
        if (type === 'status') emit('status', data.status);
        if (type === 'tool') emit('status', 'Using ' + data.name);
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
      else if (code || code === null || failure || (local && !complete)) reject(Error(failure || errors.trim() || 'CLI stopped without a result.'));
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
module.exports = {executable,args,start};
