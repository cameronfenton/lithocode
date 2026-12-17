'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const read = file => fs.readFileSync(path.join(__dirname, '..', file), 'utf8');

test('sidebar and activity bar follow Android launcher geometry', () => {
  const vector = read('../android/res/drawable/litho.xml');
  const paths = [...vector.matchAll(/android:fillColor="([^"]+)" android:pathData="([^"]+)"/g)];
  assert.equal(paths.length, 3);
  const sidebar = read('media/panel.html');
  const activity = read('media/logo.svg');
  for (const [i, [, color, shape]] of paths.entries()) {
    assert.ok(sidebar.includes(`fill="${color}" d="${shape}"`));
    if (i) assert.ok(activity.includes(`fill="currentColor" d="${shape}"`));
  }
  const icon = fs.readFileSync(path.join(__dirname, '..', require('../package.json').icon));
  assert.equal(icon.toString('ascii', 1, 4), 'PNG');
  assert.equal(icon.readUInt32BE(16), 256);
  assert.equal(icon.readUInt32BE(20), 256);
});
