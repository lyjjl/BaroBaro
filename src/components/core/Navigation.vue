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
	SettingsOutline,
} from "@vicons/ionicons5";
import { NIcon } from "naive-ui";
import { computed, h, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";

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
</script>

<style scoped>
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
