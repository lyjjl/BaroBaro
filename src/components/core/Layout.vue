<template>
  <n-layout class="layout" has-sider>
    <Navigation/>
    <n-layout>
      <Transition name="fade">
        <n-alert
            v-if="showOfflineAlert && networkStatus && !networkStatus.steamApi"
            :bordered="false"
            :title="$t('dashboard.offline')"
            closable
            type="warning"
            @close="showOfflineAlert = false"
        >
          {{ $t('dashboard.offlineDescription') }}
        </n-alert>
      </Transition>
      <n-scrollbar class="layout-scroll">
        <n-layout-content class="layout-content">
          <slot/>
        </n-layout-content>
      </n-scrollbar>
    </n-layout>
  </n-layout>
</template>

<script lang="ts" setup>
import { onMounted, onUnmounted, ref } from "vue";
import type { NetworkStatus } from "../../invokes.ts";
import { check_network_status } from "../../invokes.ts";
import Navigation from "./Navigation.vue";

const networkStatus = ref<NetworkStatus | null>(null);
const showOfflineAlert = ref(false);
let dismissTimer: ReturnType<typeof setTimeout> | null = null;

onMounted(async () => {
	try {
		networkStatus.value = await check_network_status();
	} catch {
		networkStatus.value = {
			steamApi: false,
			steamcmdAvailable: false,
			steamcmdExecutable: null,
			clientConfigured: false,
			serverCount: 0,
		};
	}

	if (networkStatus.value && !networkStatus.value.steamApi) {
		showOfflineAlert.value = true;
		dismissTimer = setTimeout(() => {
			showOfflineAlert.value = false;
		}, 8000);
	}
});

onUnmounted(() => {
	if (dismissTimer) clearTimeout(dismissTimer);
});
</script>

<style scoped>
.layout {
	min-height: 100vh;
}

.layout-scroll {
	height: calc(100vh - 0px);
}

.layout-content {
	padding: var(--space-md) 3%;
}

.fade-enter-active {
	transition: opacity 0.5s ease;
}
.fade-leave-active {
	transition: opacity 1.5s ease;
}
.fade-enter-from,
.fade-leave-to {
	opacity: 0;
}
</style>
