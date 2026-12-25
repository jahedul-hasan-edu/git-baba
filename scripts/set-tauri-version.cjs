// node scripts/set-tauri-version.cjs X.Y.Z — writes the version to the three files the Tauri app
// takes it from. package.json is `npm version`'s job.
'use strict';
const fs = require('node:fs');
const path = require('node:path');

const version = process.argv[2] || '';
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error('usage: set-tauri-version.cjs X.Y.Z');
  process.exit(1);
}
const FILES = [
  ['tauri.conf.json', /^(  "version": ")[^"]+(")/m],
  ['Cargo.toml', /^(\[package\]\r?\nname = "git-baba"\r?\nversion = ")[^"]+(")/m],
  ['Cargo.lock', /^(name = "git-baba"\r?\nversion = ")[^"]+(")/m],
];
for (const [name, pattern] of FILES) {
  const file = path.resolve(__dirname, '..', 'src-tauri', name);
  const text = fs.readFileSync(file, 'utf8');
  if (!pattern.test(text)) {
    console.error(`no version found in src-tauri/${name}`);
    process.exit(1);
  }
  fs.writeFileSync(file, text.replace(pattern, `$1${version}$2`));
}
console.log(`Tauri version: ${version}`);
