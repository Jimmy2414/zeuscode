// ZeusCode inline console: loaded with `node --require` (via NODE_OPTIONS) only when ZeusCode runs the
// program. It never touches the project. Each console.* call also appends one JSON line
// {file, line, level, text} to ZEUS_CONSOLE_FILE, so ZeusCode can show it next to the line.
'use strict';
const out = process.env.ZEUS_CONSOLE_FILE;
if (out && !globalThis.__zeusConsole) {
  globalThis.__zeusConsole = true;
  const fs = require('fs');
  const path = require('path');
  const util = require('util');
  const Module = require('module');
  const { fileURLToPath } = require('url');
  const MAX = 200;
  // Past this many bytes this process stops writing (a long `next dev` must not fill the disk).
  const CAP = 20 * 1024 * 1024;
  let written = 0;
  let fd = null;
  const SELF = __filename;
  // compiled file -> { sm, stamp, checked }: a rebuild (Turbopack HMR) rewrites the chunk, so the
  // file's size and mtime are looked at again at most once a second.
  const maps = new Map();
  function stampOf(file) {
    try {
      const st = fs.statSync(file);
      return st.mtimeMs + ':' + st.size;
    } catch (_) {
      return '';
    }
  }

  // The source map of a compiled file (Turbopack/webpack chunks, tsx): node's own, or its .map file.
  function mapFor(file) {
    const now = Date.now();
    const hit = maps.get(file);
    if (hit && now - hit.checked < 1000) return hit.sm;
    const stamp = stampOf(file);
    if (hit && hit.stamp === stamp) {
      hit.checked = now;
      return hit.sm;
    }
    let sm = null;
    try {
      sm = (Module.findSourceMap && Module.findSourceMap(file)) || null;
      if (!sm && Module.SourceMap) {
        const code = fs.readFileSync(file, 'utf8');
        const m = code.match(/\/\/[#@] sourceMappingURL=(\S+)\s*$/);
        if (m) {
          let json;
          if (m[1].startsWith('data:')) {
            json = Buffer.from(m[1].slice(m[1].indexOf(',') + 1), 'base64').toString('utf8');
          } else {
            json = fs.readFileSync(path.resolve(path.dirname(file), decodeURIComponent(m[1])), 'utf8');
          }
          sm = new Module.SourceMap(JSON.parse(json));
        }
      }
    } catch (_) {
      sm = null;
    }
    maps.set(file, { sm, stamp, checked: now });
    return sm;
  }

  function skip(file) {
    return !file || file === SELF || file.startsWith('node:') || file.startsWith('internal/') || /[\\/]node_modules[\\/]/.test(file);
  }

  // The first stack frame that is the user's code, mapped back to the original file and line.
  function where() {
    const prep = Error.prepareStackTrace;
    const limit = Error.stackTraceLimit;
    let sites = [];
    try {
      Error.stackTraceLimit = 60;
      Error.prepareStackTrace = (_, s) => s;
      const holder = {};
      Error.captureStackTrace(holder, where);
      sites = holder.stack || [];
    } finally {
      Error.prepareStackTrace = prep;
      Error.stackTraceLimit = limit;
    }
    for (const site of sites) {
      let file = site.getFileName && site.getFileName();
      if (!file && site.getScriptNameOrSourceURL) {
        // Code run by eval (Turbopack HMR re-runs an edited module this way) has no file, only a
        // sourceURL like `chunk.js?id=[project]/app/page.tsx`, and node keeps its source map under
        // that exact URL. Without a map the URL points at nothing real: skip the frame.
        const url = site.getScriptNameOrSourceURL();
        if (!url || /[\\/]node_modules[\\/]/.test(url)) continue;
        let sm = null;
        try { sm = (Module.findSourceMap && Module.findSourceMap(url)) || null; } catch (_) { sm = null; }
        const e = sm && sm.findEntry(site.getLineNumber() - 1, site.getColumnNumber() - 1);
        if (e && e.originalSource && !skip(e.originalSource)) {
          return { file: e.originalSource, line: e.originalLine + 1 };
        }
        continue;
      }
      if (file && file.startsWith('file://')) {
        try { file = fileURLToPath(file); } catch (_) {}
      }
      if (skip(file)) continue;
      const line = site.getLineNumber();
      const col = site.getColumnNumber();
      const sm = mapFor(file);
      if (sm) {
        const e = sm.findEntry(line - 1, col - 1);
        if (e && e.originalSource) {
          if (skip(e.originalSource)) continue;
          return { file: e.originalSource, line: e.originalLine + 1 };
        }
      }
      return { file, line };
    }
    return null;
  }

  function text(args) {
    let s = util.formatWithOptions({ colors: false, depth: 2, breakLength: Infinity }, ...args);
    // Cut first (a huge string must not be copied into an array), then count code points.
    const long = s.length > MAX * 2;
    s = s.slice(0, MAX * 2).replace(/\r?\n\s*/g, ' ⏎ ');
    const chars = [...s];
    if (long || chars.length > MAX) s = chars.slice(0, MAX).join('') + '…';
    return s;
  }

  for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
    const original = console[level];
    if (typeof original !== 'function') continue;
    console[level] = function (...args) {
      try {
        if (written < CAP) {
          const at = where();
          if (at) {
            const line = JSON.stringify({ file: at.file, line: at.line, level, text: text(args) }) + '\n';
            if (fd === null) fd = fs.openSync(out, 'a');
            fs.writeSync(fd, line);
            written += Buffer.byteLength(line);
          }
        }
      } catch (_) {
        // Never break the user's program.
      }
      return original.apply(this, args);
    };
  }
}
