<script setup lang="ts">
import Icon from './Icon.vue'
import { statusText, type Status } from './model'
defineProps<{ state: Status }>()
const names = {
  done: 'check-circle-fill', stopped: 'stop', failed: 'x-circle-fill',
  future: 'clock', idle: 'dot', running: 'dot',
}
</script>

<template>
  <span class="state" :class="{ green: state === 'done', warn: state === 'failed' }"
    role="img" :aria-label="statusText[state]" :title="statusText[state]">
    <i v-if="state === 'running'" class="dot running"></i>
    <Icon v-else :name="names[state]" />
  </span>
</template>

<style scoped>
.state { display: inline-flex; align-items: center; justify-content: center; min-width: 16px; height: 16px }
</style>
