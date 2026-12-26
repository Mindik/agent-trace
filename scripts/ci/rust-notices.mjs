// After cargo fetch --locked --target <host> for both manifests, print the
// release notices to stdout. Upstream copyright lines can include public emails.
import { execFileSync } from 'node:child_process'
import { lstatSync, readFileSync, readdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

const registry = 'registry+https://github.com/rust-lang/crates.io-index'
const local = [resolve('src-tauri/Cargo.toml'), resolve('crates/trace/Cargo.toml')]
const noticeName = /^(?:licen[cs]e|unlicense|copyright|copying|notice)(?:$|[-._])/i

function run(program, args) {
  return execFileSync(program, args, { stdio: 'pipe', encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 })
}

function dependencies(manifest, target, features = []) {
  const args = ['--offline', '--locked', '--color', 'never', '--manifest-path', manifest, ...features]
  const metadata = JSON.parse(run('cargo', [
    'metadata', ...args, '--format-version', '1', '--filter-platform', target,
  ]))

  // Metadata alone unifies optional, build and dev features. Match the runtime
  // tree Cargo resolves for this target and the release build's feature flags.
  const tree = run('cargo', [
    'tree', ...args, '--target', target, '--edges', 'normal,no-proc-macro', '--prefix', 'none',
  ])
  const names = new Set(tree.trimEnd().split('\n').map(line => line.replace(/ \(\*\)$/, '')))
  const selected = []

  for (const pkg of metadata.packages) {
    const id = `${pkg.name} v${pkg.version}`
    if (pkg.source === null && local.includes(pkg.manifest_path)) {
      names.delete(`${id} (${dirname(pkg.manifest_path)})`)
    } else if (pkg.source === registry && names.delete(id)) {
      selected.push([id, pkg])
    }
  }
  if (names.size || !selected.length) throw Error()
  return selected
}

function readText(file) {
  if (!lstatSync(file).isFile()) throw Error()
  const text = new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(file)).trim()
  if (!text || text.includes('\0')) throw Error()
  return text
}

function mitBody() {
  const text = readText('LICENSE')
  const start = text.indexOf('Permission is hereby granted')
  if (start === -1) throw Error()
  return text.slice(start)
}

// These crates publish from subdirectories and omit the repository license.
// Check each upstream revision before extending the list for an update.
function sharedLicense(pkg, all) {
  const revision = JSON.parse(readText(join(dirname(pkg.manifest_path), '.cargo_vcs_info.json'))).git.sha1
  const source = `${pkg.repository}/blob/${revision}/LICENSE`

  if (pkg.name === 'alloc-stdlib' && pkg.repository === 'https://github.com/dropbox/rust-alloc-no-stdlib'
    && revision === '0a81fd6928ea3b33c8cd484aa4575d50ffb98012') {
    const sibling = all.get('alloc-no-stdlib v3.0.0')
    if (sibling?.repository !== pkg.repository || sibling.license !== pkg.license) throw Error()
    return source + '\n\n' + readText(join(dirname(sibling.manifest_path), 'LICENSE'))
  }

  if (pkg.name === 'dlopen2' && pkg.repository === 'https://github.com/OpenByteDev/dlopen2'
    && revision === 'cc80e4a0a90d499b677fdf7743699b4b3a43a989') {
    const [original, second, third] = pkg.authors
    if (!original.startsWith('Szymon Wieloch ') || !second.startsWith('Ahmed Masud ')
      || !third.startsWith('OpenByte ')) throw Error()
    return [source, '', 'MIT License', '', 'Copyright (c) 2017 Szymon Wieloch',
      'Copyright (C) 2019 ' + second, 'Copyright (C) 2022 ' + third, '', mitBody()].join('\n')
  }

  if (pkg.repository === 'https://github.com/madsmtm/objc2' && pkg.license.split(' OR ').includes('MIT') && [
    'b4167b582b2f75f9a1be75495c41b765344fd03c', '8852b424193ca41602281b3d7540d7c8ed51e49a',
    'd7d2fa23ceaa5e6096c923b081040e5d81b3b9df', '7b1abfd750a2cacaea71d6a56ecfb83cb7de560b',
    '8d214f5477365ffcbcbb7de058c86ed9a518efb7',
  ].includes(revision)) {
    return source + '.md\n\nMIT License\nThe objc2 contributors\n\n' + mitBody()
  }
  throw Error()
}

function notices(pkg, all) {
  const dir = dirname(pkg.manifest_path)
  const files = readdirSync(dir).filter(name => noticeName.test(name) || name === pkg.license_file).sort()
  if (pkg.license_file && !files.includes(pkg.license_file)) throw Error()
  if (!pkg.license && !pkg.license_file) throw Error()

  const contents = files.map(file => readText(join(dir, file)))
  if (!pkg.license_file && !files.some(file => /^(?:licen[cs]e|unlicense)(?!\.spdx$)/i.test(file))) {
    contents.push(sharedLicense(pkg, all))
  }
  return contents
}

function generate() {
  const target = run('rustc', ['-vV']).match(/^host: (\S+)$/m)[1]
  const desktop = dependencies('src-tauri/Cargo.toml', target, ['--features', 'tauri/custom-protocol'])
  const launcher = dependencies('crates/trace/Cargo.toml', target)
  const all = new Map([...desktop, ...launcher])
  const sections = new Map()
  const output = [
    'AgentTrace desktop and launcher — Rust runtime dependencies for ' + target,
    'Unmodified crate sources are available at the versioned download links below.', '',
  ]

  for (const id of [...all.keys()].sort()) {
    const pkg = all.get(id)
    try {
      const references = notices(pkg, all).map(text => {
        if (!sections.has(text)) sections.set(text, sections.size + 1)
        return '[' + sections.get(text) + ']'
      })
      output.push(`${id} — ${pkg.license ?? pkg.license_file}  ${references.join(' ')}`)
      output.push(`https://crates.io/api/v1/crates/${pkg.name}/${pkg.version}/download`)
    } catch {
      console.error('Missing or unreviewed notice for ' + id)
      throw Error()
    }
  }

  for (const [text, number] of sections) output.push('', '=== [' + number + '] ===', '', text)
  return output.join('\n') + '\n'
}

try {
  process.stdout.write(generate())
} catch {
  console.error('Rust notices failed. Check the locked Cargo cache and license files for this target.')
  process.exitCode = 1
}
