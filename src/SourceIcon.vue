<script setup lang="ts">
import { computed, inject } from 'vue'
import { sourceMap, type Run } from './model'
import Icon from './Icon.vue'

const props = defineProps<{ run: Run }>()
const sources = inject(sourceMap)!
const source = computed(() => sources.value.get(props.run.profile_id))
</script>

<template>
  <Icon :name="run.source === 'agent' ? 'git-branch' : source?.icon ?? 'terminal'"
    class="source-icon" :data-color="source?.color" :title="run.profile" />
</template>
