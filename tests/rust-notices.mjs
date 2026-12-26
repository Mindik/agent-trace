import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('../scripts/ci/rust-notices.mjs', import.meta.url))

function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), 'rust-notices-'))
  t.after(() => rmSync(cwd, { force: true, recursive: true }))
  const write = (name, data) => writeFileSync(join(cwd, name), data, { mode: 0o700 })
  for (const name of ['desktop', 'shared', 'launcher']) mkdirSync(join(cwd, name))
  write('desktop/LICENSE', 'Desktop copyright')
  write('desktop/NOTICE.txt', 'Supplementary notice')
  write('shared/LICENCE', 'Shared copyright')
  write('launcher/LICENSE-MIT', 'Launcher copyright')

  // Both fake commands run locally. No Cargo cache or Rust installation is needed.
  write('rustc', '#!/bin/sh\necho "host: sample-platform"\n')
  write('cargo', `#!/usr/bin/env node
    const args = process.argv.slice(2)
    if (!['--offline', '--locked', 'sample-platform'].every(flag => args.includes(flag))) process.exit(1)
    const desktop = args.includes('src-tauri/Cargo.toml')
    if (desktop !== args.includes('tauri/custom-protocol')) process.exit(1)
    const main = desktop ? 'desktop' : 'launcher'
    if (args[0] === 'tree') {
      if (!args.includes('normal,no-proc-macro')) process.exit(1)
      console.log(main + ' v1.0.0')
      console.log('shared v1.0.0')
      console.log('shared v1.0.0 (*)')
    } else if (args[0] === 'metadata') {
      const packages = [main, 'shared', 'dev-only'].map(name => ({
        name, version: '1.0.0', license: 'MIT',
        source: 'registry+https://github.com/rust-lang/crates.io-index',
        manifest_path: process.cwd() + '/' + name + '/Cargo.toml'
      }))
      console.log(JSON.stringify({ packages }))
    } else process.exit(1)
  `)
  const run = () => spawnSync(process.execPath, [script], {
    cwd, env: { PATH: cwd + ':' + process.env.PATH }, encoding: 'utf8',
  })
  return { cwd, run, write }
}

test('Both release trees contribute notices once, excluding dev-only dependencies and local paths', t => {
  const { cwd, run } = fixture(t)
  const result = run()
  assert.equal(result.status, 0, result.stderr)
  for (const expected of ['Desktop copyright', 'Supplementary notice', 'Shared copyright', 'Launcher copyright']) {
    assert.equal(result.stdout.split(expected).length, 2)
  }
  assert.equal(result.stdout.includes('dev-only'), false)
  assert.equal(result.stdout.includes(cwd), false)
  assert.equal(result.stdout, run().stdout)
})

test('A missing or unsafe license fails without printing partial notices or sensitive file contents', t => {
  const { cwd, run, write } = fixture(t)
  rmSync(join(cwd, 'launcher/LICENSE-MIT'))
  write('launcher/NOTICE', 'This is not a license')
  write('launcher/LICENSE.spdx', 'SPDX metadata only')
  write('private.txt', 'sensitive fixture')

  function fails() {
    const result = run()
    assert.equal(result.status, 1)
    assert.equal(result.stdout, '')
    assert.match(result.stderr, /notice for launcher v1\.0\.0/)
    assert.equal(result.stderr.includes('sensitive fixture'), false)
    assert.equal(result.stderr.includes(cwd), false)
  }
  fails()
  symlinkSync('../private.txt', join(cwd, 'launcher/LICENSE'))
  fails()
})
