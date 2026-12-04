<template>
  <n-tabs
      v-model:value="activeTab"
      animated
      justify-content="space-evenly"
      type="line"
  >

    <n-tab-pane
        v-for="tab in tabs"
        :key="tab.id"
        :name="tab.id"
        :tab="tab.name">

      <component :is="tab.component"/>
    </n-tab-pane>
  </n-tabs>
</template>

<script lang="ts" setup>
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import ClientModsTab from "./ClientModsTab.vue";
import DownloadModTab from "./DownloadModTab.vue";
import ProfilesTab from "./ProfilesTab.vue";
import RemoveModTab from "./RemoveModTab.vue";
import UpdateModTab from "./UpdateModTab.vue";
import WorkshopBrowse from "./WorkshopBrowse.vue";
import { is_server_target } from "../../invokes.ts";

const { t } = useI18n();
const tabs = computed(() => {
	const base = [
		{ id: "browse", name: t("tabs.browse"), component: WorkshopBrowse },
		{ id: "download", name: t("tabs.downloadMod"), component: DownloadModTab },
		{ id: "update", name: t("tabs.updateMod"), component: UpdateModTab },
		{ id: "remove", name: t("tabs.removeMod"), component: RemoveModTab },
		{ id: "profiles", name: t("tabs.profiles"), component: ProfilesTab },
	];
	if (is_server_target.value) {
		base.splice(1, 0, {
			id: "client",
			name: t("tabs.clientMods"),
			component: ClientModsTab,
		});
	}
	return base;
});
const activeTab = ref("browse");
watch(tabs, (value) => {
	if (!value.some((tab) => tab.id === activeTab.value)) {
		activeTab.value = value[0]?.id ?? "browse";
	}
});
</script>

