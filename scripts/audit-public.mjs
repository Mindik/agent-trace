// Runs before npm ci. Report only fixed categories, object IDs and positions.
// Never print untrusted names, matches or subprocess diagnostics in public CI.
import { execFileSync } from 'node:child_process'
import { lstatSync, readFileSync, realpathSync } from 'node:fs'
import { extname, resolve } from 'node:path'

// Choose the policy at the call site. A local publication review also checks addresses.
const args = process.argv.slice(2)
const ci = args.length === 1 && args[0] === '--ci'
const privateName = /(^|\/)(?:\.env[^/]*|\.codex(?:-[^/]*)?|\.local|\.ssh|\.aws|\.npmrc|\.netrc|\.git-credentials|auth\.json|credentials\.json|profiles\.(?:json|lock)|id_(?:rsa|ed25519|ecdsa)|artifacts|test-results|playwright-report)(?:\/|$)/i
const privateType = /\.(?:env|jsonl|ndjson|sqlite[^/]*|db(?:-\w+)?|log|har|dump|dmp|trace|pem|key|p12|pfx|p8|keystore|mobileprovision|zip|tgz|gz|tar|deb|dmg|appimage)$/i
const imagePath = /^(?:docs\/design\/[\w.-]+\.png|src-tauri\/icons\/[\w.@-]+\.(?:png|icns))$/
// receipts.rs writes these pairs to a user-selected directory, sometimes inside the checkout.
const uuid = '[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}'
const receiptPath = new RegExp(String.raw`(?:^|/)\.?${uuid}-${uuid}\.json(?:\.\d+\.tmp)?$`, 'i')
const receiptFields = ['parent_id', 'child_id'].map(field => new RegExp(String.raw`"${field}"\s*:\s*"${uuid}"`, 'i'))
const rules = [
  ['home path', /(?:\/(?:home|Users)\/|[a-z]:[\\/]+Users[\\/]+)[\p{L}\d_.-]+/iu],
  ['token', /(?:gh[pousr]_|github_pat_|npm_|glpat-|\bsk-|\bsk_live_|xox[baprs]-)[\w-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16}\b|AIza[\w-]{35}/],
  ['auth token', /\b(?:Basic|Bearer)\s+[\w./+-]{12,}|\beyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}/i],
  ['private key', /-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/],
  ['URL credentials', /[a-z][a-z0-9+.-]{1,15}:\/\/[^\s/@:]{0,128}:[^\s/@]{1,1024}@/i],
  ['secret assignment', /\b(?:[\w-]{1,64}[_-])?(?:password|passwd|api[_-]?key|token|secret|authToken|_authToken)["']?\s*[:=]\s*["']?[\w+/.-]{12,}/i],
]
const email = /[\w.%+-]{1,64}@(?:[\w-]+\.)+[a-z]{2,}\b/ig
const publicAddress = /(?:@users\.noreply\.github\.com|^noreply@github\.com|@example\.(?:com|org|net|invalid|test)|@2x\.png)$/i
const findings = new Set()

function inspect(data, source, { binary = false, commit = false } = {}) {
  const text = data.toString(binary ? 'latin1' : 'utf8')
  for (const [kind, pattern] of rules) {
    if (pattern.test(text)) findings.add(source + ' — ' + kind)
  }
  if (/"started_ms"\s*:\s*[1-9]\d*/.test(text) && receiptFields.every(field => field.test(text))) {
    findings.add(source + ' — launch receipt')
  }
  if (binary || ci) return

  // Dependabot signs its commits with GitHub Support. Keep checking every other address.
  const mailText = commit ? text.replace(/^Signed-off-by: dependabot\[bot\] <support@github\.com>$/gm, '') : text
  if (mailText.match(email)?.some(address => !publicAddress.test(address))) {
    findings.add(source + ' — email')
  }
}

function inspectPath(name, source) {
  inspect(name, source)
  if (privateName.test(name) || privateType.test(name) || receiptPath.test(name)) {
    findings.add(source + ' — private file')
    return false
  }
  return true
}

// An allowed path and signature do not establish that the pixels are safe to publish.
function imageType(name) {
  return imagePath.test(name) ? extname(name) : null
}

function inspectFile(data, source, image) {
  if (data.includes(0)) {
    const png = data.subarray(0, 8).toString('hex') === '89504e470d0a1a0a'
    const icns = data.subarray(0, 4).toString('latin1') === 'icns'
    if (!(image === '.png' && png || image === '.icns' && icns)) {
      findings.add(source + ' — unreviewed binary')
    }
  }
  inspect(data, source)
}

function git(args, input) {
  return execFileSync('git', ['--no-replace-objects', ...args], {
    input, maxBuffer: 96 * 1024 * 1024, stdio: 'pipe',
    env: { ...process.env, GIT_NO_LAZY_FETCH: '1', GIT_OPTIONAL_LOCKS: '0' },
  })
}

function list(args, separator = '\n') {
  return git(args).toString().split(separator).filter(Boolean)
}

// Git's batch protocol prefixes each object with its exact byte length.
function readObjects(ids, visit) {
  for (let i = 0; i < ids.length; i += 64) {
    const group = ids.slice(i, i + 64)
    const buffer = git(['cat-file', '--batch'], group.join('\n') + '\n')
    let offset = 0
    for (const id of group) {
      const start = buffer.indexOf(10, offset) + 1
      const [oid, type, size] = buffer.toString('ascii', offset, start - 1).split(' ')
      offset = start + Number(size)
      if (id !== oid || buffer[offset] !== 10) throw Error()
      visit(id, type, buffer.subarray(start, offset))
      offset++
    }
  }
}

function repository() {
  if (list(['rev-parse', '--is-shallow-repository'])[0] !== 'false') {
    throw Error('shallow')
  }
  const blobs = new Map()
  const trees = new Set()
  const ids = new Set(list(['rev-list', '--all']))
  for (const [i, line] of list(['for-each-ref', '--format=%(objectname) %(refname)']).entries()) {
    const [oid, name] = line.split(' ')
    inspect(name, 'ref ' + (i + 1))
    ids.add(oid)
  }

  // Include annotated tags, including tags pointing at other tags or trees.
  const seen = new Set()
  while (ids.size) {
    const batch = [...ids]
    ids.clear()
    readObjects(batch, (id, type, data) => {
      seen.add(id)
      if (type === 'tree') return trees.add(id)
      if (type === 'blob') return blobs.set(id, { source: 'history ' + id.slice(0, 12) })
      inspect(data, type + ' ' + id.slice(0, 12), { commit: type === 'commit' })
      const target = data.toString('ascii', 0, data.indexOf(10)).split(' ')[1]
      if (!/^[0-9a-f]{40,64}$/.test(target)) throw Error()
      if (type === 'commit') trees.add(target)
      else if (!seen.has(target)) ids.add(target)
    })
  }

  // A rename can expose data in a path without changing the blob ID.
  function entry(record, layer) {
    const tab = record.indexOf('\t')
    const name = record.slice(tab + 1)
    const [mode, id] = record.slice(0, tab).split(' ')
    const source = layer + ' ' + id.slice(0, 12)
    if (!inspectPath(name, source)) return
    if (!mode.startsWith('100')) findings.add(source + ' — link')
    else {
      const image = imageType(name)
      if (!blobs.has(id) || !image) blobs.set(id, { source, image })
    }
  }
  for (const tree of trees) {
    for (const row of list(['ls-tree', '-rz', '--format=%(objectmode) %(objectname)%x09%(path)', tree], '\0')) {
      entry(row, 'history')
    }
  }
  for (const row of list(['ls-files', '--stage', '-z'], '\0')) entry(row, 'index')
  readObjects([...blobs.keys()], (id, type, data) => {
    if (type !== 'blob') throw Error()
    const { source, image } = blobs.get(id)
    inspectFile(data, source, image)
  })

  const files = list(['ls-files', '-coz', '--exclude-standard'], '\0')
  for (const [i, name] of files.entries()) {
    const source = 'worktree ' + (i + 1)
    if (!inspectPath(name, source)) continue
    const stat = lstatSync(name, { throwIfNoEntry: false })
    if (!stat) continue // A deleted file is still covered by the index.
    if (!stat.isFile() || realpathSync(name) !== resolve(name)) {
      findings.add(source + ' — link')
      continue
    }
    inspectFile(readFileSync(name), source, imageType(name))
  }
  console.log('Checked %d revisions, %d blobs and %d working paths.', seen.size, blobs.size, files.length)
}

try {
  if (!args.length || ci) {
    process.chdir(git(['rev-parse', '--show-toplevel']).toString().trimEnd())
    repository()
  } else if (args[0] === '--binary' && args.length > 1) {
    args.slice(1).forEach((path, i) => inspect(readFileSync(path), 'binary ' + (i + 1), { binary: true }))
    console.log('Checked %d packaged files.', args.length - 1)
  } else throw Error()

  for (const issue of findings) console.error(issue)
  if (findings.size) process.exitCode = 1
} catch (error) {
  console.error(error.message === 'shallow' ? 'Full Git history required.' : 'Public audit incomplete. Check Git and inputs.')
  process.exitCode = 2
}
