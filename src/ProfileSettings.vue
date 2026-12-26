<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { ui } from './i18n'
import { profileColors, profileIcons, type Source } from './model'
import type { ProfileEditor } from './useProfileEditor'
import Icon from './Icon.vue'

const props = defineProps<{ sources: Source[]; editor: ProfileEditor }>()
const emit = defineEmits<{ demo: []; connected: [] }>()
const draft = computed(() => props.editor.draft)
const health = computed<Record<Source['state'], string>>(() => ({
  ready: ui.value.connected, partial: ui.value.partial, missing: ui.value.missing,
  disabled: ui.value.disabled, unavailable: ui.value.unavailable,
}))
const input = ref<HTMLInputElement>()
const add = ref<HTMLButtonElement>()
const form = ref<HTMLFormElement>()

watch(() => draft.value?.kind, async kind => {
  await nextTick()
  if (kind) {
    input.value?.select()
    form.value?.scrollIntoView({ block: 'nearest' })
  } else add.value?.focus({ preventScroll: true })
}, { immediate: true })

async function save() {
  const first = draft.value?.kind === 'add' && !props.sources.length
  if (await props.editor.save() && first) emit('connected')
}

function cancel() {
  if (props.editor.confirming) props.editor.confirming = false
  else props.editor.cancel()
}
</script>

<template>
  <div class="box sources">
    <div class="topbar row between">
      <b>{{ ui.sources }}</b>
      <button ref="add" class="btn" :disabled="editor.busy || !!draft" @click="editor.choose()">
        <Icon name="plus" />{{ ui.addSource }}
      </button>
    </div>

    <div v-for="source in sources" :key="source.id" class="row item" :data-source="source.id">
      <span class="identity" :data-color="source.color"><Icon :name="source.icon" /></span>
      <div class="identity-info">
        <b>{{ source.name }}</b>
        <div class="mono muted">{{ source.directory }}</div>
      </div>
      <span class="row health" :class="source.state === 'ready' ? 'green' : 'muted'">
        <Icon v-if="source.state === 'ready'" name="check-circle" />
        <Icon v-else-if="source.state !== 'disabled'" name="alert" />
        {{ health[source.state] }}
      </span>
      <div class="row end">
        <button class="btn" :disabled="editor.busy || !!draft" @click="editor.edit(source)">
          <Icon name="pencil" />{{ ui.edit }}
        </button>
        <button class="btn" :disabled="editor.busy || !!draft"
          @click="editor.apply({ kind: 'enable', id: source.id, enabled: source.state === 'disabled' })">
          {{ source.state === 'disabled' ? ui.connect : ui.disconnect }}
        </button>
      </div>
    </div>
    <p v-if="!sources.length && !draft" class="item muted">
      {{ ui.noSources }} {{ ui.welcomeHint }} <code>~/.codex</code>.
    </p>

    <form v-if="draft" ref="form" class="profile-form" @submit.prevent="save" @keydown.esc.prevent="cancel">
      <h3>{{ draft.kind === 'add' ? ui.newSource : ui.editSource }}</h3>
      <b>{{ ui.sourceFolder }}</b>
      <div class="row">
        <div class="path row mono"><Icon name="file-directory" />{{ draft.directory }}</div>
        <button v-if="draft.kind === 'add'" class="btn" type="button" :disabled="editor.busy" @click="editor.choose()">
          {{ ui.chooseAnother }}
        </button>
      </div>
      <div class="fields">
        <label><b>{{ ui.sourceName }}</b>
          <input ref="input" v-model="draft.name" maxlength="48" autocomplete="off" spellcheck="false"
            :disabled="editor.pending || editor.confirming" required />
        </label>
        <div role="group" :aria-label="ui.sourceIcon">
          <b>{{ ui.sourceIcon }}</b>
          <div class="row choices">
            <button v-for="(label, icon) in profileIcons" :key="icon" class="btn" type="button"
              :disabled="editor.pending || editor.confirming" :aria-pressed="draft.icon === icon"
              :aria-label="ui[label]" :title="ui[label]" @click="draft.icon = icon">
              <Icon :name="icon" />
            </button>
          </div>
        </div>
        <div role="group" :aria-label="ui.sourceColor">
          <b>{{ ui.sourceColor }}</b>
          <div class="row swatches">
            <button v-for="(label, color) in profileColors" :key="color" type="button"
              :data-color="color" :disabled="editor.pending || editor.confirming"
              :aria-pressed="draft.color === color" :aria-label="ui[label]" :title="ui[label]"
              @click="draft.color = color"><Icon v-if="draft.color === color" name="check" /></button>
          </div>
        </div>
      </div>
      <div v-if="editor.confirming && draft.kind === 'edit'" class="row actions">
        <p>{{ ui.confirmRemoval }}</p>
        <button type="button" class="btn end" :disabled="editor.pending" @click="cancel">{{ ui.cancel }}</button>
        <button type="button" class="btn remove" :disabled="editor.busy"
          @click="editor.apply({ kind: 'remove', id: draft.id })">{{ ui.remove }}</button>
      </div>
      <div v-else class="row actions">
        <span class="identity" :data-color="draft.color"><Icon :name="draft.icon" /></span>
        <b class="preview">{{ draft.name }}</b>
        <button v-if="draft.kind === 'edit'" class="btn remove" type="button"
          :disabled="editor.pending" @click="editor.confirming = true"><Icon name="trash" />{{ ui.removeSource }}</button>
        <button class="btn end" type="button" :disabled="editor.pending" @click="cancel">{{ ui.cancel }}</button>
        <button class="btn primary" type="submit" :disabled="editor.busy || !draft.name.trim()">
          {{ draft.kind === 'add' ? ui.connect : ui.save }}
        </button>
      </div>
    </form>
    <p v-if="editor.message" role="alert" class="profile-error">{{ editor.message }}</p>
    <div class="row source-foot muted">
      <Icon name="lock" />{{ ui.readOnlyHint }}
      <button class="btn end" :disabled="editor.pending" @click="emit('demo')">{{ ui.openDemo }}</button>
    </div>
  </div>
</template>

<style scoped>
.sources { container-type:inline-size }
.topbar, .source-foot { padding:10px 16px }
.item { padding:13px 16px; gap:12px; border-bottom:1px solid var(--line) }
.identity { flex:none; display:grid; place-items:center; width:34px; height:34px; border-radius:7px;
  color:var(--profile-color); background:color-mix(in srgb, currentColor 11%, transparent) }
.identity .v { color:inherit; width:18px; height:18px }
.identity-info { min-width:0; overflow-wrap:anywhere }
.health { flex:none; font-size:13px; gap:6px }
.source-foot { font-size:13px }
.source-foot button { color:var(--ink) }
.profile-form { padding:16px; border-bottom:1px solid var(--border); scroll-margin-top:54px }
h3 { margin-bottom:13px }
.fields b, .profile-form > b { display:block; font-size:13px; margin-bottom:6px }
.path, input { padding:5px 10px; border:1px solid var(--border); border-radius:6px; min-height:34px }
.path { background:var(--bg); min-width:0; flex:1; overflow-wrap:anywhere }
.fields { display:grid; grid-template-columns:minmax(155px, 250px) minmax(212px, 1fr) minmax(246px, 1fr);
  gap:24px; margin-top:15px }
input { width:100%; outline-color:var(--blue) }
.choices { gap:4px }
.choices button { width:32px; padding:0; background:var(--paper) }
.choices button:hover { background:var(--bg) }
.choices [aria-pressed=true] { border-color:var(--blue); background:var(--soft) }
.choices [aria-pressed=true] .v { color:var(--blue) }
.swatches { height:32px; gap:9px }
.swatches button { border-radius:50%; padding:0; width:22px; height:22px; background:var(--profile-color); outline-offset:3px }
.swatches button:hover { box-shadow:0 0 0 3px var(--line) }
.swatches .v { color:var(--paper) }
.actions { margin-top:20px }
.preview { overflow-wrap:anywhere; min-width:0 }
.remove, .remove .v { color:var(--source-red) }
@container (max-width: 720px) {
  .fields { grid-template-columns:repeat(2, 1fr); gap:12px }
  .fields label { grid-column:1 / -1 }
  .actions, .item { flex-wrap:wrap }
}
</style>
