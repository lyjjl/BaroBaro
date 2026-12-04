<template>
  <TitledPage>
    <template #title>
      <n-h1 v-text="$t('settings.title')"></n-h1>
    </template>

    <n-card>
      <n-tabs v-model:value="activeTab" animated type="line">
        <n-tab-pane
            v-for="tab in tabs"
            :key="tab.id"
            :name="tab.id"
            :tab="dirtyTabs.has(tab.id) ? `${tab.label} •` : tab.label"
        >
          <component :is="tab.component"/>
        </n-tab-pane>
      </n-tabs>
    </n-card>

    <n-float-button-group :bottom="24" position="fixed" :right="24">
      <n-float-button
          :title="$t('settings.save')"
          :disabled="!isDirty"
          @click="applyAndSave"
      >
        <n-icon>
          <SaveIcon/>
        </n-icon>
      </n-float-button>
      <n-float-button
          :title="$t('settings.reset')"
          :disabled="!isDirty"
          @click="resetDraft"
      >
        <n-icon>
          <RefreshIcon/>
        </n-icon>
      </n-float-button>
    </n-float-button-group>
  </TitledPage>
</template>

<script lang="ts" setup>
import { Refresh as RefreshIcon, Save as SaveIcon } from "@vicons/ionicons5";
import { useMessage } from "naive-ui";
import { computed, provide, ref, toRaw, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute } from "vue-router";
import TitledPage from "../../components/core/TitledPage.vue";
import GeneralSettings from "../../components/settings/GeneralSettings.vue";
import ServerSettings from "../../components/settings/ServerSettings.vue";
import UIPreferences from "../../components/settings/UIPreferences.vue";
import VersionInfo from "../../components/settings/VersionInfo.vue";
import {
	setBackgroundImage,
	setTransparent,
} from "../../composables/useTheme.ts";
import { i18n } from "../../i18n.ts";
import { config, save_config } from "../../invokes.ts";
import { Language, languageToJSON } from "../../proto/config.ts";

const route = useRoute();
const activeTab = ref(route.query.tab === "servers" ? "servers" : "general");
watch(
	() => route.query.tab,
	(tab) => {
		if (tab === "servers") activeTab.value = "servers";
	},
);
const { t } = useI18n();
const message = useMessage();

// `config.value` is a Vue reactive proxy; structuredClone cannot clone a
// proxy, so unwrap it first.
function cloneConfig(value: typeof config.value) {
	return structuredClone(toRaw(value));
}

// Local working copy that all settings children mutate. The Save button
// is the only writer that pushes it back to the live config and persists.
const draftConfig = ref(cloneConfig(config.value));
const baselineConfig = ref(cloneConfig(config.value));
const isDirty = computed(
	() =>
		JSON.stringify(draftConfig.value) !== JSON.stringify(baselineConfig.value),
);

// Per-tab dirty markers — the tab label shows a dot when its slice is dirty.
function sliceOf(c: typeof config.value): string {
	return JSON.stringify({
		gameHome: c.gameHome,
		steamcmdHome: c.steamcmdHome,
		steamcmdConfig: c.steamcmdConfig,
		loglevel: c.loglevel,
		installStrategy: c.installStrategy,
		metadataBatchSize: (c as any).metadataBatchSize,
	});
}
function uiSliceOf(c: typeof config.value): string {
	return JSON.stringify(c.uiConfig);
}
const dirtyTabs = computed(() => {
	const s = new Set<string>();
	if (sliceOf(draftConfig.value) !== sliceOf(baselineConfig.value))
		s.add("general");
	if (uiSliceOf(draftConfig.value) !== uiSliceOf(baselineConfig.value))
		s.add("ui");
	return s;
});

provide("settingsDraft", draftConfig);
provide("settingsDirty", isDirty);

function resetDraft() {
	draftConfig.value = cloneConfig(baselineConfig.value);
}

async function applyAndSave() {
	config.value = cloneConfig(draftConfig.value);
	await save_config();
	baselineConfig.value = cloneConfig(config.value);
	message.success(t("settings.saved"));
	i18n.global.locale.value = languageToJSON(
		config.value.uiConfig?.language ?? Language.EN,
	);
	setTransparent();
	await setBackgroundImage();
}

watch(
	() => config.value,
	(newVal) => {
		// External config changes (e.g. refresh_config) reseed both draft and baseline.
		draftConfig.value = cloneConfig(newVal);
		baselineConfig.value = cloneConfig(newVal);
	},
	{ deep: false },
);

const tabs = computed(() => [
	{ id: "general", label: t("settings.general"), component: GeneralSettings },
	{ id: "servers", label: t("settings.servers"), component: ServerSettings },
	{ id: "ui", label: t("settings.ui"), component: UIPreferences },
	{ id: "version", label: t("settings.versionInfo"), component: VersionInfo },
]);
</script>
