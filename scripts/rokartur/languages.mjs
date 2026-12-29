// port/results/settings/display-language.md runs the same trace with two packs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';
import { digest } from './cases.mjs';
import { write } from './fixture.mjs';

const hashes = {
  nb: 'a7b73d8e177a4c69d6aabc949677ae44531b965ac5f90b1b21b6372f053d4164',
  pl: '01ba29802bc0ffb435ac7b491c5d687c42c3ff5c3c05037ba7cf23c6fda7d89a',
};

export function languagePack(locale) {
  assert(Object.hasOwn(hashes, locale));
  const packHash = hashes[locale];
  return {
    locale, packHash,
    prepare({ root, side }) {
      const file = new URL('./steps/languages/' + locale + '.json.gz', import.meta.url);
      const bytes = gunzipSync(fs.readFileSync(file), { maxOutputLength: 5_000_000 });
      assert.equal(digest(bytes), packHash, 'unexpected translation assets');
      const { manifest, files } = JSON.parse(bytes);
      const [pack] = manifest.contributes.localizations;
      assert.equal(pack.languageId, locale);
      const id = manifest.publisher + '.' + manifest.name;
      // The CPU registry retains the VSIX extension/ subdirectory.
      const dir = path.join(root, 'extensions', id + '-' + manifest.version, side === 'rs' ? 'extension' : '');
      write(dir, 'package.json', JSON.stringify(manifest));
      const translations = {};
      for (const item of pack.translations) {
        write(dir, item.path, files[item.id]);
        translations[item.id] = path.resolve(dir, item.path);
      }
      // NativeLanguagePackService normally creates this cache during installation.
      if (side === 'vs') write(root, 'profile/languagepacks.json', JSON.stringify({
        [locale]: { hash: packHash, label: pack.localizedLanguageName, translations,
          extensions: [{ extensionIdentifier: { id }, version: manifest.version }] },
      }));
    },
  };
}
