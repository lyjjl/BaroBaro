<template>
  <n-card>
    <n-alert type="info">
      <p>{{ $t('clientMods.hint') }}</p>
      <p class="dialog-helper-text">{{ targetHint }}</p>
    </n-alert>

    <div v-if="loading" class="client-mods-loading">
      <n-spin size="small"/>
    </div>

    <n-empty
        v-else-if="mods.length === 0"
        :description="$t('clientMods.empty')"
        class="client-mods-empty"
    />

    <n-list v-else>
      <n-list-item v-for="mod in mods" :key="mod.path">
        <div class="client-mod-row">
          <div class="client-mod-info">
            <strong>{{ mod.folder }}</strong>
            <p class="dialog-helper-text">{{ mod.origin }}</p>
            <p class="dialog-helper-text">{{ mod.path }}</p>
          </div>
          <n-button
              :loading="installingFolder === mod.folder"
              size="small"
              type="primary"
              @click="installOne(mod)"
          >
            {{ $t('clientMods.install') }}
          </n-button>
        </div>
      </n-list-item>
    </n-list>

    <template #action>
      <n-space>
        <n-button
            :disabled="mods.length === 0"
            :loading="installingAll"
            ghost
            type="primary"
            @click="installAll"
        >
          {{ $t('clientMods.installAll') }}
        </n-button>
        <n-button @click="reload">{{ $t('modManagement.refreshMods') }}</n-button>
      </n-space>
    </template>
  </n-card>
</template>

<script lang="ts" setup>
import { useMessage } from "naive-ui";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { InstallStrategy, installStrategyToJSON } from "../../proto/config.ts";
import type { InstallReport, SourceMod } from "../../invokes.ts";
import {
	current_target,
	install_client_mods,
	list_client_mod_sources,
	list_installed_mods,
	server_views,
} from "../../invokes.ts";

const message = useMessage();
const { t } = useI18n();

const mods = ref<SourceMod[]>([]);
const loading = ref(false);
const installingFolder = ref<string | null>(null);
const installingAll = ref(false);

const targetView = computed(() =>
	server_views.value.find(
		(entry) => entry.instance.id === current_target.value,
	),
);

const targetLabel = computed(
	() => targetView.value?.instance.name ?? "Dedicated Server",
);

const targetHint = computed(() => {
	const view = targetView.value;
	const strategy = installStrategyToJSON(
		view?.instance.installStrategy ?? InstallStrategy.Copy,
	);
	return `${view?.layout?.localModsDir ?? ""} | ${strategy}`;
});

async function reload() {
	loading.value = true;
	try {
		const source = await list_client_mod_sources();
		mods.value = source.mods;
	} catch (error) {
		message.error(String(error));
	} finally {
		loading.value = false;
	}
}

function handleReport(report: InstallReport) {
	if (report.failed.length > 0) {
		for (const failure of report.failed) {
			message.error(`${failure.folder}: ${failure.error}`);
		}
	}
	if (report.installed.length > 0) {
		message.success(
			t("clientMods.installed", {
				target: targetLabel.value,
				count: report.installed.length,
			}),
		);
	}
}

async function installOne(mod: SourceMod) {
	installingFolder.value = mod.folder;
	try {
		const report = await install_client_mods([mod.folder]);
		handleReport(report);
		await list_installed_mods();
	} catch (error) {
		message.error(String(error));
	} finally {
		installingFolder.value = null;
	}
}

async function installAll() {
	if (mods.value.length === 0) return;
	installingAll.value = true;
	try {
		const report = await install_client_mods(
			mods.value.map((mod) => mod.folder),
		);
		handleReport(report);
		await list_installed_mods();
	} catch (error) {
		message.error(String(error));
	} finally {
		installingAll.value = false;
	}
}

onMounted(reload);
</script>

<style scoped>
.client-mod-row {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: var(--space-md);
	word-break: break-all;
}

.client-mod-info {
	display: flex;
	flex-direction: column;
	gap: 2px;
	min-width: 0;
}

.client-mods-loading,
.client-mods-empty {
	padding: var(--space-lg);
}
</style>
