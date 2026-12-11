// Where the Node sidecar lives in development: the compiled backend, run by Electron's own
// binary in Node mode (same ABI as the native modules it loads, such as node-pty).
'use strict';
const path = require('node:path');

const root = path.resolve(__dirname, '..');

module.exports = {
  root,
  runtime: require('electron'), // the path to electron's executable when required from Node
  entry: path.join(root, 'dist', 'main', 'main', 'sidecar.js'),
};
