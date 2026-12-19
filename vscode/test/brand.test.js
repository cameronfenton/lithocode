'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const read = file => fs.readFileSync(path.join(__dirname, '..', file), 'utf8');

test('sidebar and activity bar use Red Panda branding', () => {
  const sidebar = read('media/panel.html');
  for (const token of ['--rp-rust:#D96B2B', '--rp-copper:#E89A5B', '--rp-cream:#F4E7D3', '--rp-charcoal:#14100E']) {
    assert.ok(sidebar.includes(token), `missing theme token ${token}`);
  }
  // The webview emblem uses the Red Panda palette and the header carries a rust accent.
  for (const fill of ['#14100E', '#D96B2B', '#F4E7D3']) {
    assert.ok(sidebar.includes(`fill="${fill}"`), `missing emblem fill ${fill}`);
  }
  assert.match(sidebar, /header\{[^}]*border-left:3px solid var\(--rp-rust\)/);
  const activity = read('media/logo.svg');
  assert.ok(activity.includes('Lithocode red panda'));
  assert.ok(activity.includes('fill="currentColor"'));
  const icon = fs.readFileSync(path.join(__dirname, '..', require('../package.json').icon));
  assert.equal(icon.toString('ascii', 1, 4), 'PNG');
  assert.equal(icon.readUInt32BE(16), 256);
  assert.equal(icon.readUInt32BE(20), 256);
});
