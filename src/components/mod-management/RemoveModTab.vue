<template>
  <ModGrid
      :mods="installed_mod"
      :selected-mods="selectedMods"
      @toggle-select="toggleModSelection"
      @clear-selection="clearSelection"
  >
    <template #bulk-actions>
      <n-button
          :disabled="selectedMods.size === 0"
          class="mg-action-btn"
          size="medium"
          type="error"
          @click="showBulkDeleteDialog = true"
      >
        {{ $t('modManagement.deleteSelected', {count: selectedMods.size}) }}
      </n-button>
    </template>

    <template #mod-actions="{ mod }">
      <div class="rm-actions">
        <n-button
            class="rm-delete-btn"
            type="error"
            @click.stop="showDeleteDialog(mod)"
        >
          {{ $t('modManagement.deleteMod') }}
        </n-button>
      </div>
    </template>
  </ModGrid>

  <!-- Individual delete confirmation dialog -->
  <n-modal v-model:show="showIndividualDeleteDialog" :title="$t('modManagement.deleteMod')" preset="dialog">
    <div v-if="modToDelete">
      <p>{{ $t('modManagement.confirmDeleteSingle', {name: modToDelete.name}) }}</p>
      <p class="dialog-helper-text">
        {{ $t('modManagement.deleteWarning') }}
      </p>
    </div>
    <template #action>
      <n-button ghost @click="cancelDelete">{{ $t('app.cancel') }}</n-button>
      <n-button :loading="isDeleting" type="error" @click="confirmDelete">{{ $t('app.delete') }}</n-button>
    </template>
  </n-modal>

  <!-- Bulk delete confirmation dialog -->
  <n-modal v-model:show="showBulkDeleteDialog" :title="$t('modManagement.deleteMod')" preset="dialog">
    <div>
      <p>{{ $t('modManagement.confirmDeleteMultiple', {count: selectedMods.size}) }}</p>
      <p class="dialog-helper-text">
        {{ $t('modManagement.deleteWarning') }}
      </p>
    </div>
    <template #action>
      <n-button ghost @click="cancelBulkDelete">{{ $t('app.cancel') }}</n-button>
      <n-button :loading="isDeleting" type="error" @click="confirmBulkDelete">
        {{ $t('modManagement.deleteSelected', {count: selectedMods.size}) }}
      </n-button>
    </template>
  </n-modal>
</template>

<script lang="ts" setup>
import { useMessage } from "naive-ui";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import {
	installed_mod,
	list_installed_mods,
	uninstall_mod_folders,
	uninstall_mods,
} from "../../invokes.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import ModGrid from "./ModGrid.vue";

const message = useMessage();
const { t } = useI18n();

// Selection management
const selectedMods = ref(new Set<number>());

// Dialog states
const showIndividualDeleteDialog = ref(false);
const showBulkDeleteDialog = ref(false);
const modToDelete = ref<BarotraumaMod | null>(null);
const isDeleting = ref(false);

function toggleModSelection(modId: number) {
	const isSelected = selectedMods.value.has(modId);
	if (isSelected) {
		selectedMods.value.delete(modId);
	} else {
		selectedMods.value.add(modId);
	}
}

function clearSelection() {
	selectedMods.value.clear();
}

function showDeleteDialog(mod: BarotraumaMod) {
	modToDelete.value = mod;
	showIndividualDeleteDialog.value = true;
}

function cancelDelete() {
	showIndividualDeleteDialog.value = false;
	modToDelete.value = null;
}

function cancelBulkDelete() {
	showBulkDeleteDialog.value = false;
}

async function confirmDelete() {
	if (!modToDelete.value) return;

	isDeleting.value = true;
	try {
		const folder = modToDelete.value.homeDir
			?.split(/[\\/]/)
			.filter(Boolean)
			.pop();
		if (modToDelete.value.steamWorkshopId === 0 && folder) {
			await uninstall_mod_folders([folder]);
		} else {
			await uninstall_mods([modToDelete.value.steamWorkshopId]);
		}
		message.success(`Successfully deleted "${modToDelete.value.name}"`);

		await list_installed_mods();

		selectedMods.value.delete(modToDelete.value.steamWorkshopId);
	} catch (error) {
		console.error("Failed to delete mod:", error);
		message.error(`Failed to delete "${modToDelete.value.name}"`);
	} finally {
		isDeleting.value = false;
		cancelDelete();
	}
}

async function confirmBulkDelete() {
	if (selectedMods.value.size === 0) return;

	isDeleting.value = true;
	const modIds = Array.from(selectedMods.value).filter((id) => id > 0);
	const selectedModCount = modIds.length;
	if (selectedModCount === 0) {
		message.warning(t("modManagement.localModsNotBulkDeleted"));
		isDeleting.value = false;
		return;
	}

	try {
		await uninstall_mods(modIds);
		message.success(`Successfully deleted ${selectedModCount} mod(s)`);

		await list_installed_mods();

		clearSelection();
	} catch (error) {
		console.error("Failed to delete mods:", error);
		message.error(`Failed to delete ${selectedModCount} mod(s)`);
	} finally {
		isDeleting.value = false;
		cancelBulkDelete();
	}
}

onMounted(async () => {
	await list_installed_mods();
});
</script>

<style scoped>
.rm-actions {
	flex-shrink: 0;
}

.rm-delete-btn {
	border-radius: var(--radius-sm);
	display: flex;
	align-items: center;
	justify-content: center;
	font-size: var(--text-sm);
	transition: all var(--transition-base);
	box-shadow: 0 2px 6px var(--color-danger-soft);
}

.rm-delete-btn:hover {
	transform: scale(1.05);
	box-shadow: 0 4px 12px var(--color-danger-soft-hover);
}
</style>
