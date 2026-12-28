import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const scanner = fileURLToPath(new URL('../scripts/audit-public.mjs', import.meta.url))
const email = ['fixture-only', 'private.invalid'].join('@')
const token = 'ghp_' + 'T'.repeat(36)
const home = ['/Users', 'fixture-only', 'tool'].join('/')
const parent = '11111111-2222-3333-4444-555555555555'
const child = 'AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE'

function repo(t) {
  const cwd = mkdtempSync(join(tmpdir(), 'public-audit-'))
  t.after(() => rmSync(cwd, { force: true, recursive: true }))
  const env = {
    PATH: process.env.PATH, HOME: cwd, GIT_CONFIG_NOSYSTEM: '1',
    GIT_AUTHOR_NAME: 'Test', GIT_COMMITTER_NAME: 'Test',
    GIT_AUTHOR_EMAIL: '123+test@users.noreply.github.com', GIT_COMMITTER_EMAIL: 'noreply@github.com',
  }
  const git = (...args) => execFileSync('git', args, { cwd, env, stdio: 'pipe' })
  const write = (name, value) => writeFileSync(join(cwd, name), value)
  function audit(code, ...args) {
    const run = spawnSync(process.execPath, [scanner, ...args], { cwd, env, encoding: 'utf8' })
    const log = run.stdout + run.stderr
    for (const value of ['fixture-only', token, email, parent, child]) assert.equal(log.includes(value), false)
    assert.equal(run.status, code, log)
    return log
  }
  git('init', '-q', '--initial-branch=main')
  write('demo.md', 'test@example.com — 128x128@2x.png')
  git('add', 'demo.md')
  return { cwd, env, git, write, audit }
}

test('Чистый индекс до первого коммита, игнорируемые данные и отдельные изменения', t => {
  const { audit, git, write } = repo(t)
  write('.gitignore', '*.jsonl\n')
  write('private.jsonl', token)
  audit(0)
  git('commit', '-qm', 'Initial')
  audit(0)

  write('demo.md', token)
  git('add', 'demo.md')
  write('demo.md', 'safe')
  assert.match(audit(1), /index.*token/i)
  git('add', 'demo.md')
  write('draft.md', home)
  assert.match(audit(1), /worktree.*home/i)
})

test('Неполная история не считается успешной проверкой', t => {
  const { audit, git, write } = repo(t)
  git('commit', '-qm', 'Initial')
  write('.git/shallow', git('rev-parse', 'HEAD'))
  assert.match(audit(2), /full git history/i)
})

test('Остальные ветки, удалённое содержимое и переименованные файлы', t => {
  const { audit, git, write } = repo(t)
  git('commit', '-qm', 'Initial')
  git('switch', '-qc', 'other')
  write('demo.md', token)
  write('credentials.json', 'same content')
  git('add', '.')
  git('commit', '-qm', 'Temporary fixture')
  git('mv', 'credentials.json', 'ok.json')
  write('demo.md', 'safe')
  git('commit', '-qam', 'Cleanup')
  git('switch', '-q', 'main')
  const history = audit(1)
  assert.match(history, /history.*token/i)
  assert.match(history, /history.*private file/i)

  git('tag', 'keep', 'other')
  git('branch', '-D', 'other')
  assert.match(audit(1), /history.*token/i)
})

test('Проверяются имена ссылок, тексты тегов и коммитов, автор и коммитер', t => {
  const { audit, git, env } = repo(t)
  git('commit', '-qm', 'Initial')
  git('branch', token)
  assert.match(audit(1), /ref.*token/i)
  git('branch', '-d', token)

  git('tag', '-a', 'v1', '-m', email)
  assert.match(audit(1), /tag.*email/i)
  git('tag', '-d', 'v1')
  git('commit', '-qm', 'Message ' + token, '--allow-empty', '--author', 'Test <' + email + '>')
  const commit = audit(1)
  assert.match(commit, /commit.*token/i)
  assert.match(commit, /commit.*email/i)
  env.GIT_COMMITTER_EMAIL = email
  git('commit', '-qm', 'Private committer', '--allow-empty')
  assert.equal(audit(1).match(/commit .*email/ig)?.length, 2)
})

test('Почта во всех слоях Git проверяется только локально перед публикацией', t => {
  const { audit, git, env, write } = repo(t)
  env.GIT_AUTHOR_EMAIL = email
  env.GIT_COMMITTER_EMAIL = email
  write('demo.md', email)
  git('add', 'demo.md')
  git('commit', '-qm', 'Contributor ' + email)
  git('tag', '-a', 'v1', '-m', email)
  git('branch', 'review/' + email)
  write('demo.md', 'Staged ' + email)
  git('add', 'demo.md')
  write(email + '.txt', 'contact')

  const local = audit(1)
  for (const layer of ['commit', 'tag', 'ref', 'history', 'index', 'worktree']) {
    assert.match(local, new RegExp(layer + '.*email'))
  }
  assert.doesNotMatch(audit(0, '--ci'), /email/i)
  audit(2, '--ci', '--binary')
})

test('CI блокирует секреты рядом с почтой и данные профиля без раскрытия значений', t => {
  const { audit, git, write } = repo(t)
  git('commit', '-qm', email + ' ' + token)
  write('profile.jsonl', email)
  write('info.txt', [email, home, '-----BEGIN ' + 'PRIVATE KEY-----'].join('\n'))
  const result = audit(1, '--ci')
  for (const finding of ['commit .*token', 'private file', 'home path', 'private key']) {
    assert.match(result, new RegExp(finding))
  }
  assert.doesNotMatch(result, /email/i)
})

test('Подпись Dependabot разрешена только в коммите и не скрывает чужой адрес', t => {
  const { audit, git, write } = repo(t)
  const trailer = 'Signed-off-by: dependabot[bot] <' + ['support', 'github.com'].join('@') + '>'
  git('commit', '-qm', 'Dependency update\n\n' + trailer)
  audit(0)

  write('demo.md', trailer)
  assert.match(audit(1), /worktree.*email/i)
  write('demo.md', 'test@example.com')
  git('commit', '-qm', 'Another update\n\n' + trailer + '\n' + email, '--allow-empty')
  assert.match(audit(1), /commit.*email/i)
})

test('Секреты и приватные имена скрыты в отчёте, симлинки не разыменовываются', t => {
  const { cwd, git, write, audit } = repo(t)
  write('test.txt', [
    'https://' + 'fixture-only:password' + '@registry.example.com',
    '-----BEGIN ' + 'PRIVATE KEY-----',
    'api_key = ' + '"fixture-only-value"',
    email,
  ].join('\n'))
  const report = audit(1)
  for (const issue of ['credentials', 'key', 'assignment', 'email']) assert.ok(report.includes(issue), report)
  write('test.txt', 'ok')
  write(token + '.txt', 'safe')
  assert.match(audit(1), /token/)
  git('add', token + '.txt')
  git('rm', '-qf', token + '.txt')
  write('.gitignore', 'private.jsonl\n')
  write('private.jsonl', token)
  symlinkSync('private.jsonl', join(cwd, 'link'))
  assert.doesNotMatch(audit(1), /token/)
})

test('В индекс нельзя добавить скрытый профиль или произвольное бинарное вложение', t => {
  const { cwd, git, write, audit } = repo(t)
  mkdirSync(join(cwd, 'docs/design'), { recursive: true })
  const png = Buffer.from('89504e470d0a1a0a0000000d', 'hex')
  write('docs/design/demo.png', png)
  git('add', 'docs')
  audit(0)

  write('.gitignore', '.codex/\n')
  mkdirSync(join(cwd, '.codex'))
  write('.codex/local.txt', token)
  git('add', '-f', '.codex/local.txt')
  write('docs/design/other.png', '\0not an image')
  write('outside.png', png)
  const report = audit(1)
  assert.match(report, /index.*private file/i)
  assert.doesNotMatch(report, /token/)
  assert.equal(report.match(/unreviewed binary/g)?.length, 2)
})

test('Локальные настройки, квитанции запускателя и временные файлы игнорируются во вложенном каталоге', t => {
  const { cwd, git, write, audit } = repo(t)
  write('.gitignore', readFileSync(new URL('../.gitignore', import.meta.url)))
  mkdirSync(join(cwd, 'links'))
  const receipt = parent + '-' + child + '.json'
  const files = ['links/' + receipt, 'links/.' + receipt + '.123.tmp', 'links/profiles.json', 'links/profiles.lock']
  for (const file of files) write(file, token)
  assert.equal(git('check-ignore', ...files).toString().trim().split('\n').length, files.length)
  audit(0)

  git('add', '-f', ...files)
  const report = audit(1)
  assert.match(report, /index.*private file/i)
  assert.doesNotMatch(report, /token/)
})

test('Переименованная квитанция блокируется в рабочем дереве и истории, тестовый код проходит', t => {
  const { git, write, audit } = repo(t)
  write('demo.rs', 'json!({"parent_id": parent, "child_id": child, "started_ms": 1000})')
  audit(0)
  write('copy.txt', JSON.stringify({ started_ms: 1000, child_id: child, parent_id: parent }, null, 2))
  assert.match(audit(1), /worktree.*receipt/i)
  git('add', 'copy.txt')
  git('commit', '-qm', 'Temporary fixture')
  write('copy.txt', 'ok')
  git('commit', '-qam', 'Cleanup')
  assert.match(audit(1), /history.*receipt/i)
})

test('Распакованные приложения проверяются отдельно от Git и не раскрывают имена', t => {
  const { write, audit } = repo(t)
  const app = 'fixture-only-app'
  write(app, '\0Copyright ' + email)
  audit(0, '--binary', app)
  write('cli', '\0' + ['/home', 'runner', 'tool'].join('/') + '\0' + token)
  const report = audit(1, '--binary', app, 'cli')
  assert.match(report, /binary.*home/i)
  assert.match(report, /binary.*token/i)
  audit(2, '--binary')
  audit(2, '--binary', 'absent-fixture-only')
})
