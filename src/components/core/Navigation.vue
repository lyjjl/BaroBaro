<template>
  <n-layout-sider
      v-model:collapsed="isCollapsed"
      :native-scrollbar="false"
      bordered
      class="nav-sidebar"
      collapse-mode="width"
      show-trigger="bar"
      width="200"
  >
    <div class="nav-menu-wrap">
      <div v-if="!isCollapsed" class="target-panel">
        <div class="target-row">
          <n-icon :size="18">
            <ServerIcon v-if="is_server_target"/>
            <LaptopIcon v-else/>
          </n-icon>
          <n-select
              :aria-label="$t('target.switch')"
              :options="targetOptions"
              :value="targetSelectValue"
              class="target-select"
              size="small"
              @update:value="switchTarget"
          />
          <n-button
              :aria-label="$t('target.manage')"
              circle
              quaternary
              size="tiny"
              @click="manageServers"
          >
            <template #icon>
              <n-icon><SettingsIcon/></n-icon>
            </template>
          </n-button>
        </div>
        <p class="target-hint">{{ targetHint }}</p>
      </div>
      <n-menu
          v-model:value="activeKey"
          :collapsed="isCollapsed"
          :options="mainMenuOptions"
          :aria-label="$t('navigation.dashboard')"
          @update:value="goTo"
      />
      <n-menu
          v-model:value="activeKey"
          :collapsed="isCollapsed"
          :options="bottomMenuOptions"
          @update:value="goTo"
      />
    </div>
  </n-layout-sider>
</template>

<script lang="ts" setup>
import {
	ExtensionPuzzleOutline,
	HomeOutline,
	LaptopOutline,
	ServerOutline,
	SettingsOutline,
} from "@vicons/ionicons5";
import { NIcon } from "naive-ui";
import { computed, h, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";
import {
	config,
	current_target,
	server_views,
	set_current_target,
} from "../../invokes.ts";

const LaptopIcon = LaptopOutline;
const ServerIcon = ServerOutline;
const SettingsIcon = SettingsOutline;
const CLIENT_VALUE = "__client__";

const { t } = useI18n();

const route = useRoute();
const router = useRouter();

// Single source of truth for nav items.
type NavGroup = "main" | "bottom";
interface NavItem {
	key: string;
	labelKey: string;
	path: string;
	icon: typeof HomeOutline;
	group: NavGroup;
}

const NAV_ITEMS: readonly NavItem[] = [
	{
		key: "dashboard",
		labelKey: "navigation.dashboard",
		path: "/",
		icon: HomeOutline,
		group: "main",
	},
	{
		key: "mods",
		labelKey: "navigation.mods",
		path: "/mods",
		icon: ExtensionPuzzleOutline,
		group: "main",
	},
	{
		key: "settings",
		labelKey: "navigation.settings",
		path: "/settings",
		icon: SettingsOutline,
		group: "bottom",
	},
] as const;

function buildOptions(items: readonly NavItem[]) {
	return items.map((item) => ({
		label: t(item.labelKey),
		key: item.key,
		path: item.path,
		icon: () => h(NIcon, null, { default: () => h(item.icon) }),
	}));
}

const mainMenuOptions = computed(() =>
	buildOptions(NAV_ITEMS.filter((i) => i.group === "main")),
);
const bottomMenuOptions = computed(() =>
	buildOptions(NAV_ITEMS.filter((i) => i.group === "bottom")),
);

// Collapsed state — persisted to localStorage.
const isCollapsed = ref(localStorage.getItem("sidebarCollapsed") === "true");
watch(isCollapsed, (newVal) => {
	localStorage.setItem("sidebarCollapsed", String(newVal));
});

// Active item, derived from current route.
const activeKey = computed<string>({
	get: () => {
		const match = NAV_ITEMS.find((i) => i.path === route.path);
		return match?.key ?? "";
	},
	set: (key) => {
		const item = NAV_ITEMS.find((i) => i.key === key);
		if (item) router.push(item.path);
	},
});

function goTo(key: string) {
	const item = NAV_ITEMS.find((i) => i.key === key);
	if (item) router.push(item.path);
}

const targetSelectValue = computed(() => current_target.value ?? CLIENT_VALUE);
const targetOptions = computed(() => [
	{ label: t("target.client"), value: CLIENT_VALUE },
	...server_views.value.map((view) => ({
		label: view.instance.name,
		value: view.instance.id,
	})),
]);
const is_server_target = computed(() => current_target.value !== null);
const targetHint = computed(() => {
	if (!current_target.value) {
		return config.value.gameHome
			? t("target.clientHint")
			: t("target.clientNotConfigured");
	}
	const view = server_views.value.find(
		(entry) => entry.instance.id === current_target.value,
	);
	return (
		view?.layout?.localModsDir ?? view?.error ?? t("target.serverUnavailable")
	);
});

async function switchTarget(value: string) {
	await set_current_target(value === CLIENT_VALUE ? null : value);
}

function manageServers() {
	router.push({ path: "/settings", query: { tab: "servers" } });
}
</script>

<style scoped>
.target-panel {
	padding: var(--space-sm) var(--space-md);
	border-bottom: 1px solid var(--n-border-color);
}

.target-row {
	display: flex;
	align-items: center;
	gap: var(--space-xs);
}

.target-select {
	flex: 1;
	min-width: 0;
}

.target-hint {
	margin: var(--space-xs) 0 0;
	color: var(--n-text-color-3);
	font-size: var(--text-xs);
	line-height: 1.3;
	overflow-wrap: anywhere;
}

.nav-sidebar :deep(.n-layout-sider-scroll-container) {
	display: flex;
	flex-direction: column;
	height: 100%;
}

.nav-menu-wrap {
	display: flex;
	flex-direction: column;
	flex: 1;
	min-height: 0;
}

.nav-menu-wrap > .n-menu:first-child {
	flex: 1;
}

.nav-menu-wrap > .n-menu:last-child {
	margin-top: auto;
	border-top: 1px solid var(--n-border-color);
}
</style>
