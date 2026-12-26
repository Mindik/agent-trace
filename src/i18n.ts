import { computed, ref, watch } from 'vue'
import { en } from './locales/en'
import { ru } from './locales/ru'

const messages = { en, ru }
type Language = keyof typeof messages

function initialLanguage(): Language {
  const saved = localStorage.getItem('language')
  if (saved === 'en' || saved === 'ru') return saved
  return navigator.language.toLowerCase().split('-')[0] === 'ru' ? 'ru' : 'en'
}

export const language = ref<Language>(initialLanguage())
export const ui = computed(() => messages[language.value])
export const locale = computed(() => language.value === 'ru' ? 'ru-RU' : 'en-US')

watch(language, value => localStorage.setItem('language', value))

// Reuse formatters across rows and polling ticks. Only a language change recreates them.
export const formats = computed(() => {
  const date = (options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale.value, options)
  const number = (options: Intl.NumberFormatOptions = {}) => new Intl.NumberFormat(locale.value, options)
  return {
    names: new Intl.Collator(locale.value, { numeric: true, sensitivity: 'base' }),
    day: date({ day: 'numeric', month: 'short' }),
    date: date({ dateStyle: 'medium' }),
    clock: date({ hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }),
    time: date({ timeStyle: 'medium', hourCycle: 'h23' }),
    timestamp: date({ dateStyle: 'short', timeStyle: 'short', hourCycle: 'h23' }),
    withDate: date({ dateStyle: 'short', timeStyle: 'medium', hourCycle: 'h23' }),
    num: number(),
    compact: number({ notation: 'compact', maximumSignificantDigits: 3 }),
    percent: number({ style: 'percent', maximumFractionDigits: 1 }),
  }
})
