<template>

  <n-config-provider
      :style="{ backgroundImage: `url(${currentBackgroundImage})`, backgroundSize: 'cover', minHeight: '100vh' }"
      :theme="currentTheme"
      :theme-overrides="currentThemeOverrides"
      autofocus>
    <n-message-provider>
      <Layout>
        <router-view/>
      </Layout>
    </n-message-provider>
  </n-config-provider>

</template>

<script lang="ts" setup>
import { onBeforeMount } from "vue";
import Layout from "./components/core/Layout.vue";
import {
	currentBackgroundImage,
	currentTheme,
	currentThemeOverrides,
	setBackgroundImage,
	setTheme,
	setTransparent,
} from "./composables/useTheme.ts";
import { i18n } from "./i18n.ts";
import {
	config,
	current_target,
	list_enabled_mods,
	list_installed_mods,
	list_mod_lists,
	load_servers,
	refresh_config,
	server_views,
	retrieve_mod_metadata,
} from "./invokes.ts";
import { Language, languageToJSON } from "./proto/config.ts";

onBeforeMount(async () => {
	await refresh_config();
	await load_servers();
	setTransparent();
	setTheme();

	i18n.global.locale.value = languageToJSON(
		config.value.uiConfig?.language ?? Language.EN,
	);
	if (
		current_target.value === null &&
		config.value.activeServer &&
		server_views.value.some(
			(view) => view.instance.id === config.value.activeServer,
		)
	) {
		current_target.value = config.value.activeServer;
		localStorage.setItem("barobaro.target", config.value.activeServer);
	}
	const loaded = await Promise.allSettled([
		setBackgroundImage(),
		list_installed_mods(),
		list_enabled_mods(),
		list_mod_lists(),
	]);
	for (const result of loaded) {
		if (result.status === "rejected") {
			console.warn("Initial data could not be loaded:", result.reason);
		}
	}
	try {
		await retrieve_mod_metadata();
	} catch (error) {
		console.warn("Mod metadata could not be retrieved:", error);
	}
});
</script>

