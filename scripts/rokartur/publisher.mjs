// port/notes.md uses a separate product.overrides.json for Open VSX.
// Only the publisher fixture needs a standalone Electron and a private resource tree.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { gunzipSync } from 'node:zlib';
import { VSCODE_APP_RESOURCES } from '../ref-dump/common.mjs';
import { digest } from './cases.mjs';

const asset = (file) => fs.readFileSync(new URL('./steps/publisher/' + file, import.meta.url));
const query = asset('query.json');
const gallery = gunzipSync(asset('gallery.json.gz'));
const manifest = asset('manifest.json');
const manifestUrl = 'https://open-vsx.org/vscode/asset/MS-CEINTL/vscode-language-pack-de/1.148.0/Microsoft.VisualStudio.Code.Manifest?targetPlatform=universal';
export const publisherInputs = [
  'f4cce52690bf3cab1f63485f3878d1650ceba494c6f67df1ba223cd3c528ba0f',
  '217e35d1bd5d59bc8692cb2355fc9ed89ae13cb3ff9512f94546404652360149',
  '99fe456c805eb0f9cb68dab1cd036d87a1c0dc35950d6c2233b892dfafe678c3',
];
assert.deepEqual([query, gallery, manifest].map(digest), publisherInputs);

export function galleryServer() {
  return http.createServer(async (req, res) => {
    if (req.method !== 'POST' || req.url !== '/extensionquery') return res.writeHead(404).end();
    let body = '';
    try {
      for await (const chunk of req) {
        body += chunk;
        if (body.length > query.length) return res.writeHead(413).end();
      }
      if (body !== query.toString()) return res.writeHead(400).end();
      res.writeHead(200, { 'Content-Type': 'application/json' }).end(gallery);
    } catch {
      res.destroy();
    }
  });
}

export function enableProductOverrides(source) {
  // VSCODE_DEV would disable the packaged renderer's NLS messages. Enable just
  // bootstrap-meta.ts's product override branch in the temporary test copy.
  const condition = /if\(process.env.VSCODE_DEV\)(?=try\{\w+=\w+\("\.\.\/product\.overrides\.json"\))/g;
  assert.equal(source.match(condition)?.length, 1, 'unexpected product bootstrap');
  return source.replace(condition, 'if(true)');
}

export async function publisherReference(root) {
  const archive = process.env.RSCODE_ELECTRON_ARCHIVE || path.join(root, 'electron.zip');
  if (!process.env.RSCODE_ELECTRON_ARCHIVE)
    execFileSync('curl', ['--proto', '=https', '--proto-redir', '=https', '-fsSL', '--retry', '3',
      '--max-time', '300', '-o', archive,
      'https://github.com/electron/electron/releases/download/v43.8.13/electron-v43.8.13-darwin-arm64.zip']);
  assert.equal(digest(fs.readFileSync(archive)), '82ed76b2e3e1c8c670e135e081aa6e3b72015e72b3829cc88427c272e5489d5e');
  execFileSync('ditto', ['-x', '-k', archive, path.join(root, 'runtime')]);
  const resources = path.join(root, 'application');
  fs.cpSync(VSCODE_APP_RESOURCES, resources, { recursive: true, mode: fs.constants.COPYFILE_FICLONE });
  for (const name of ['mainImpl.js', 'bootstrap-fork.js', 'cli.js']) {
    const file = path.join(resources, 'out', name);
    assert(fs.lstatSync(file).isFile());
    fs.writeFileSync(file, enableProductOverrides(fs.readFileSync(file, 'utf8')));
  }
  const server = galleryServer();
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    fs.writeFileSync(path.join(resources, 'product.overrides.json'), JSON.stringify({
      extensionsGallery: { serviceUrl: 'http://127.0.0.1:' + server.address().port },
      trustedExtensionPublishers: [], extensionPublisherOrgs: [],
    }), { flag: 'wx' });
    return {
      executablePath: path.join(root, 'runtime/Electron.app/Contents/MacOS/Electron'),
      resources,
      intercept: (win) => win.route('https://open-vsx.org/**', (route) =>
        route.request().method() === 'GET' && route.request().url() === manifestUrl
          ? route.fulfill({ body: manifest, contentType: 'application/json', headers: { 'access-control-allow-origin': '*' } })
          : route.abort()),
      close: () => server.close(),
    };
  } catch (err) {
    server.close();
    throw err;
  }
}
