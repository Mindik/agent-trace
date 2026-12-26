import { spawnSync } from 'node:child_process'
import { accessSync, constants, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

// Keep this usable on a fresh checkout. Never read a Codex profile or print environment values.
const root = fileURLToPath(new URL('../', import.meta.url))
const read = file => JSON.parse(readFileSync(resolve(root, file), 'utf8'))
const command = (name, ...args) =>
  spawnSync(name, args, { stdio: 'ignore', timeout: 10000 }).status === 0

function report(label, ready, hint, required = true) {
  if (!ready && required) process.exitCode = 1
  const status = ready ? 'ok' : required ? 'missing' : 'setup'
  console.log(`[${status}] ${label}${ready ? '' : ' — ' + hint}`)
}

const [major, minor] = process.versions.node.split('.').map(Number)
report('Node.js', major > 22 || major === 22 && minor >= 12, 'Use Node.js 24 with npm.')
report('Git', command('git', '--version'), 'Install Git.')
report('Rust and Cargo', command('rustc', '--version') && command('cargo', '--version'),
  'Use stable Rust. For project-local tools, source ./scripts/env.sh first.')
report('rustfmt and Clippy', command('cargo', 'fmt', '--version') && command('cargo', 'clippy', '--version'),
  'Add the rustfmt and clippy components to your Rust toolchain.')

if (process.platform === 'darwin') {
  report('Xcode command line tools', command('xcrun', '--find', 'clang'), 'Set up the Xcode command line tools.')
} else if (process.platform === 'linux') {
  report('WebKitGTK and GTK', command('pkg-config', '--exists', 'webkit2gtk-4.1', 'gtk+-3.0'),
    'See the Linux platform requirements in README.md.')
} else {
  report('Platform', false, 'The desktop build currently targets macOS and Linux.')
}

const { packages } = read('package-lock.json')
const app = read('package.json')
const installed = Object.keys({ ...app.dependencies, ...app.devDependencies }).every(name => {
  const directory = 'node_modules/' + name
  try {
    return read(directory + '/package.json').version === packages[directory].version
  } catch {
    return false
  }
})
report('Locked top-level npm dependencies', installed, 'Follow CONTRIBUTING.md before building.', false)

if (process.env.CHROMIUM_PATH) {
  let executable = false
  try {
    accessSync(process.env.CHROMIUM_PATH, constants.X_OK)
    executable = true
  } catch {
    // Keep absolute paths out of shared diagnostics.
  }
  report('CHROMIUM_PATH', executable, 'Set an executable browser path or unset the variable.')
} else {
  console.log('[info] Browser tests use the Playwright Chromium headless shell. See CONTRIBUTING.md for setup.')
}
