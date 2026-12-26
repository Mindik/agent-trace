import { createApp, watch } from 'vue'
import { Quasar } from 'quasar'
import en from 'quasar/lang/en-US'
import ru from 'quasar/lang/ru'
import 'quasar/dist/quasar.css'
import './styles.css'
import { language } from './i18n'
import App from './App.vue'

const packs = { en, ru }
createApp(App).use(Quasar, { lang: packs[language.value] }).mount('#app')
watch(language, value => Quasar.lang.set(packs[value]))
