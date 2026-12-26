<script setup lang="ts">
declare const __OCTICONS__: Record<string, string[]>
const icons = __OCTICONS__
defineProps<{ name: string }>()
</script>

<template>
  <svg class="v" viewBox="0 0 16 16" aria-hidden="true">
    <path v-for="path in icons[name]" :key="path" :d="path" />
  </svg>
</template>
