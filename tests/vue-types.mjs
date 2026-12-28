import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'

test('TypeScript checks Vue templates, generic props, events and scoped slots', t => {
  const root = join(import.meta.dirname, '..')
  const output = join(root, 'test-results')
  mkdirSync(output, { recursive: true })
  const dir = mkdtempSync(join(output, 'vue-types-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const write = (file, text) => writeFileSync(join(dir, file), text)

  function check(exitCode) {
    const tsc = join(root, 'node_modules/typescript/bin/tsc')
    const result = spawnSync(process.execPath, [
      tsc, '--noEmit', '--runExternalCode', '--pretty', 'false', '--project', dir,
    ], { cwd: root, encoding: 'utf8', timeout: 30_000 })
    if (result.error) throw result.error
    assert.equal(result.stderr, '')
    assert.equal(result.status, exitCode, result.stdout)
    return result.stdout.trim()
  }

  write('tsconfig.json', JSON.stringify({ extends: '../../tsconfig.json', include: ['*.vue'] }))
  write('Row.vue', `<script setup lang="ts" generic="T extends { id: number }">
defineProps<{ item: T; title: string }>()
defineEmits<{ pick: [value: T] }>()
defineSlots<{ default(props: { row: T }): unknown }>()
</script>
<template>
  <button @click="$emit('pick', item)"><slot :row="item" /></button>
</template>`)

  const component = template => `<script setup lang="ts">
import Row from './Row.vue'
const item = { id: 1, title: 'Source' }
const pick = (row: typeof item) => row.title
</script>
<template>${template}</template>`
  const parent = component(`<Row :item="item" :title="item.title" @pick="pick" v-slot="{ row }">
    {{ row.title.toUpperCase() }}
  </Row>`)
  write('Valid.vue', parent)
  assert.equal(check(0), '')

  write('Prop.vue', parent.replace(':title="item.title"', ':title="item.id"'))
  write('Generic.vue', component('<Row :item="{ id: false }" title="Source" />'))
  write('Event.vue', parent.replace('@pick="pick"', '@pick="(n: number) => n"'))
  write('Slot.vue', parent.replace('row.title.toUpperCase()', 'row.missing'))

  const log = check(2)
  // TypeScript indents continuation lines. Every diagnostic must be accounted for.
  const errors = log.split(/\r?\n/).filter(line => /^\S/.test(line)).map(line => {
    const match = /(\w+\.vue)\(\d+,\d+\): error (TS\d+):/.exec(line)
    assert.ok(match, line)
    return [match[1], match[2]]
  })
  assert.deepEqual(errors.sort(), [
    ['Event.vue', 'TS2322'], ['Generic.vue', 'TS2322'], ['Prop.vue', 'TS2322'], ['Slot.vue', 'TS2339'],
  ], log)
})
