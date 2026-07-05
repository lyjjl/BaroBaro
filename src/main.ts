import { createApp, watch } from "vue";
import App from "./App.vue";
import { i18n } from "./i18n";
import router from "./router";
import "./assets/styles.css";

import * as naive from "naive-ui";

const app = createApp(App);
app.use(router).use(i18n).use(naive).mount("#app");

// Reflect the active i18n locale on the <html lang> attribute for
// assistive tech. vue-i18n's locale is reactive; the watcher is cheap.
watch(
	() => i18n.global.locale.value,
	(locale) => {
		document.documentElement.lang = locale;
	},
	{ immediate: true },
);
