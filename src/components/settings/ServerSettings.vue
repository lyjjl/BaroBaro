<template>
  <div class="server-settings">
    <n-alert class="server-note" type="info">
      {{ $t('servers.externalHint') }}
    </n-alert>

    <div v-if="server_views.length > 0" class="server-list">
      <n-card
          v-for="view in server_views"
          :key="view.instance.id"
          :title="view.instance.name"
          size="small"
      >
        <template #header-extra>
          <n-tag :type="view.layout?.configExists ? 'success' : 'error'" size="small">
            {{ view.layout?.configExists ? $t('servers.ready') : $t('servers.notReady') }}
          </n-tag>
        </template>

        <n-descriptions :column="1" bordered label-placement="left" size="small">
          <n-descriptions-item :label="$t('servers.installDir')">
            {{ view.instance.installDir }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.configFile')">
            {{ view.layout?.configFile || '-' }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.localMods')">
            {{ view.layout?.localModsDir || '-' }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.modLists')">
            {{ view.layout?.modListsDir || '-' }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.workshopDirs')">
            {{ view.layout?.workshopInstalledDirs.join(', ') || '-' }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('settings.installStrategy')">
            {{ installStrategyToJSON(view.instance.installStrategy) }}
          </n-descriptions-item>
        </n-descriptions>

        <n-alert v-if="view.error" class="server-alert" type="error">
          {{ view.error }}
        </n-alert>
        <n-alert
            v-else-if="view.layout && view.layout.notes.length > 0"
            class="server-alert"
            type="default"
        >
          <ul class="server-note-list">
            <li v-for="note in view.layout.notes" :key="note">{{ note }}</li>
          </ul>
        </n-alert>

        <template #action>
          <n-space justify="end">
            <n-button size="small" @click="editServer(view)">
              {{ $t('servers.edit') }}
            </n-button>
            <n-button
                :disabled="current_target_id === view.instance.id"
                size="small"
                type="primary"
                @click="selectServer(view.instance.id)"
            >
              {{ current_target_id === view.instance.id ? $t('servers.selected') : $t('servers.select') }}
            </n-button>
            <n-button size="small" type="error" @click="promptRemove(view)">
              {{ $t('app.delete') }}
            </n-button>
          </n-space>
        </template>
      </n-card>
    </div>

    <n-card :title="editingId ? $t('servers.editTitle') : $t('servers.addTitle')" size="small">
      <n-form :label-width="200">
        <n-form-item :label="$t('servers.name')">
          <n-input
              v-model:value="draft.name"
              :placeholder="$t('servers.namePlaceholder')"
          />
        </n-form-item>

        <n-form-item :label="$t('servers.installDir')">
          <n-input-group>
            <n-input
                v-model:value="draft.installDir"
                :placeholder="$t('servers.installDirPlaceholder')"
                readonly
            />
            <n-button @click="browseInstallDir">{{ $t('settings.browse') }}</n-button>
          </n-input-group>
        </n-form-item>

        <n-form-item :label="$t('servers.dataDir')">
          <n-input-group>
            <n-input
                v-model:value="draft.dataDir"
                :placeholder="$t('servers.dataDirPlaceholder')"
                clearable
            />
            <n-button @click="browseDataDir">{{ $t('settings.browse') }}</n-button>
          </n-input-group>
        </n-form-item>

        <n-form-item :label="$t('settings.installStrategy')">
          <n-select v-model:value="draft.installStrategy" :options="strategyOptions"/>
        </n-form-item>
      </n-form>

      <p class="dialog-helper-text">{{ $t('servers.strategyHint') }}</p>
      <p class="dialog-helper-text">{{ $t('settings.softlinkHint') }}</p>
      <p class="dialog-helper-text">{{ $t('settings.hardlinkHint') }}</p>

      <n-alert v-if="detectionError" class="server-alert" type="error">
        {{ detectionError }}
      </n-alert>

      <div v-if="detection" class="server-detection">
        <n-descriptions :column="1" bordered label-placement="left" size="small">
          <n-descriptions-item :label="$t('servers.configFile')">
            {{ detection.configFile }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.localMods')">
            {{ detection.localModsDir }}
          </n-descriptions-item>
          <n-descriptions-item :label="$t('servers.modLists')">
            {{ detection.modListsDir }}
          </n-descriptions-item>
        </n-descriptions>

        <n-alert v-if="!detection.configExists" class="server-alert" type="warning">
          {{ $t('servers.configMissing') }}
        </n-alert>

        <ul class="server-candidate-list">
          <li v-for="candidate in detection.candidates" :key="candidate.path">
            <n-tag :type="candidate.exists ? 'success' : 'default'" size="small">
              {{ candidate.exists ? $t('servers.exists') : $t('servers.missing') }}
            </n-tag>
            {{ candidate.label }}: {{ candidate.path }}
          </li>
        </ul>
      </div>

      <template #action>
        <n-space>
          <n-button :disabled="!draft.installDir" @click="detect">
            {{ $t('servers.detect') }}
          </n-button>
          <n-button
              :disabled="!draft.installDir"
              :loading="saving"
              type="primary"
              @click="save"
          >
            {{ editingId ? $t('settings.save') : $t('servers.add') }}
          </n-button>
          <n-button v-if="editingId" @click="resetDraft">
            {{ $t('app.cancel') }}
          </n-button>
        </n-space>
      </template>
    </n-card>

    <n-modal
        v-model:show="showRemoveDialog"
        :title="$t('servers.removeTitle')"
        preset="dialog"
    >
      <p>{{ $t('servers.removeConfirm', { name: removing?.instance.name }) }}</p>
      <template #action>
        <n-button ghost @click="showRemoveDialog = false">{{ $t('app.cancel') }}</n-button>
        <n-button :loading="removingBusy" type="error" @click="confirmRemove">
          {{ $t('app.delete') }}
        </n-button>
      </template>
    </n-modal>
  </div>
</template>

<script lang="ts" setup>
import { open } from "@tauri-apps/plugin-dialog";
import { useMessage } from "naive-ui";
import { computed, onMounted, reactive, ref } from "vue";
import { useI18n } from "vue-i18n";
import type { ServerInstance } from "../../proto/config";
import { InstallStrategy, installStrategyToJSON } from "../../proto/config";
import type { ServerLayout, ServerView } from "../../invokes.ts";
import {
	add_server,
	current_target,
	detect_server_layout,
	load_servers,
	remove_server,
	server_views,
	set_current_target,
	update_server,
} from "../../invokes.ts";

const message = useMessage();
const { t } = useI18n();

const editingId = ref<string | null>(null);
const current_target_id = computed(() => current_target.value);
const saving = ref(false);
const detection = ref<ServerLayout | null>(null);
const detectionError = ref<string | null>(null);
const showRemoveDialog = ref(false);
const removing = ref<ServerView | null>(null);
const removingBusy = ref(false);

const draft = reactive({
	name: "",
	installDir: "",
	dataDir: undefined as string | undefined,
	installStrategy: InstallStrategy.Copy as InstallStrategy,
});

const strategyOptions = [
	{
		label: installStrategyToJSON(InstallStrategy.Copy),
		value: InstallStrategy.Copy,
	},
	{
		label: installStrategyToJSON(InstallStrategy.Softlink),
		value: InstallStrategy.Softlink,
	},
	{
		label: installStrategyToJSON(InstallStrategy.Hardlink),
		value: InstallStrategy.Hardlink,
	},
];

function resetDraft() {
	editingId.value = null;
	draft.name = "";
	draft.installDir = "";
	draft.dataDir = undefined;
	draft.installStrategy = InstallStrategy.Copy;
	detection.value = null;
	detectionError.value = null;
}

function editServer(view: ServerView) {
	editingId.value = view.instance.id;
	draft.name = view.instance.name;
	draft.installDir = view.instance.installDir;
	draft.dataDir = view.instance.dataDir;
	draft.installStrategy = view.instance.installStrategy;
	detection.value = view.layout;
	detectionError.value = view.error;
}

async function browseInstallDir() {
	const selected = await open({ directory: true, multiple: false });
	if (selected) {
		draft.installDir = selected as string;
		await detect();
	}
}

async function browseDataDir() {
	const selected = await open({ directory: true, multiple: false });
	if (selected) {
		draft.dataDir = selected as string;
		await detect();
	}
}

async function detect() {
	detectionError.value = null;
	detection.value = null;
	try {
		detection.value = await detect_server_layout(
			draft.installDir,
			draft.dataDir,
		);
	} catch (error) {
		detectionError.value = String(error);
	}
}

async function save() {
	if (!draft.installDir.trim()) return;
	saving.value = true;
	try {
		const existing = editingId.value
			? server_views.value.find((view) => view.instance.id === editingId.value)
			: null;
		const instance: ServerInstance = {
			id: editingId.value ?? "",
			name: draft.name.trim() || "Dedicated Server",
			installDir: draft.installDir.trim(),
			dataDir: draft.dataDir?.trim() || undefined,
			installStrategy: draft.installStrategy,
			activeProfile: existing?.instance.activeProfile,
		};
		const view = editingId.value
			? await update_server(instance)
			: await add_server(instance);
		message.success(
			editingId.value
				? t("servers.updated", { name: view.instance.name })
				: t("servers.added", { name: view.instance.name }),
		);
		resetDraft();
		if (!current_target.value) {
			await set_current_target(view.instance.id);
		}
	} catch (error) {
		message.error(String(error));
	} finally {
		saving.value = false;
	}
}

async function selectServer(id: string) {
	await set_current_target(id);
	message.success(t("servers.selected"));
}

function promptRemove(view: ServerView) {
	removing.value = view;
	showRemoveDialog.value = true;
}

async function confirmRemove() {
	if (!removing.value) return;
	removingBusy.value = true;
	try {
		await remove_server(removing.value.instance.id);
		message.success(t("servers.removed"));
		showRemoveDialog.value = false;
		removing.value = null;
	} catch (error) {
		message.error(String(error));
	} finally {
		removingBusy.value = false;
	}
}

onMounted(async () => {
	await load_servers();
});
</script>

<style scoped>
.server-settings {
	display: flex;
	flex-direction: column;
	gap: var(--space-md);
}

.server-note {
	margin-bottom: var(--space-sm);
}

.server-list {
	display: flex;
	flex-direction: column;
	gap: var(--space-md);
}

.server-alert {
	margin-top: var(--space-sm);
}

.server-detection {
	margin-top: var(--space-md);
	display: flex;
	flex-direction: column;
	gap: var(--space-sm);
}

.server-note-list,
.server-candidate-list {
	margin: 0;
	padding-left: var(--space-lg);
	color: var(--n-text-color-2);
	font-size: var(--text-sm);
	line-height: 1.6;
}

.server-candidate-list {
	word-break: break-all;
}
</style>
