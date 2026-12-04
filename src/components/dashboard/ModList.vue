<template>
  <div ref="listContainer">
    <div
        v-for="(element, index) in enabled_mods"
        :key="modKey(element)"
        data-draggable
        class="mod-list-row"
    >
      <div
          :aria-label="$t('modList.dragHandle')"
          class="mod-list-drag-handle"
          role="button"
          tabindex="0"
      >
        <n-icon :size="20">
          <MenuIcon/>
        </n-icon>
      </div>
      <div class="mod-list-body">
        <ModCard :index="index + 1" :mod="element" @mod-selected="viewMod"/>
      </div>
      <div class="mod-list-order-controls">
        <n-button
            :aria-label="$t('modList.moveUp')"
            :disabled="index === 0"
            circle
            quaternary
            size="small"
            @click.stop="moveBy(index, -1)"
        >
          <n-icon>
            <ChevronUpIcon/>
          </n-icon>
        </n-button>
        <n-button
            :aria-label="$t('modList.moveDown')"
            :disabled="index === enabled_mods.length - 1"
            circle
            quaternary
            size="small"
            @click.stop="moveBy(index, 1)"
        >
          <n-icon>
            <ChevronDownIcon/>
          </n-icon>
        </n-button>
      </div>
    </div>
    <EmptyState
        v-if="enabled_mods.length === 0"
        :description="$t('modList.empty')"
        :icon="ArchiveIcon"
        class="m-lg"
    >
      <n-button type="primary" @click="$router.push('/mods')">
        {{ $t('modList.browseWorkshop') }}
      </n-button>
    </EmptyState>
  </div>
  <div v-if="orderChanged" class="mod-list-save-bar">
    <n-button v-if="undoStack.length > 0" @click="undoOrder">
      {{ $t('modList.undo') }}
    </n-button>
    <n-button :loading="saving" type="primary" @click="saveOrder">
      {{ $t('modList.saveOrder') }}
    </n-button>
  </div>
</template>

<script lang="ts" setup>
import {
	ArchiveOutline,
	ChevronDownOutline,
	ChevronUpOutline,
	MenuOutline,
} from "@vicons/ionicons5";
import { useMessage } from "naive-ui";
import Sortable from "sortablejs";
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
	clear_active_profile,
	enabled_mods,
	list_enabled_mods,
	reorder_enabled_folders,
} from "../../invokes.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import EmptyState from "../utils/EmptyState.vue";
import ModCard from "./ModCard.vue";

const ArchiveIcon = ArchiveOutline;
const MenuIcon = MenuOutline;
const ChevronUpIcon = ChevronUpOutline;
const ChevronDownIcon = ChevronDownOutline;

const emit = defineEmits(["viewingMod"]);
const message = useMessage();
const { t } = useI18n();

const orderChanged = ref(false);
const saving = ref(false);
const listContainer = ref<HTMLElement | null>(null);
const undoStack = ref<BarotraumaMod[][]>([]);

let sortable: Sortable | null = null;
function modKey(mod: BarotraumaMod): string {
	return String(mod.steamWorkshopId) || `${mod.name}-${mod.homeDir ?? ""}`;
}

function viewMod(mod: BarotraumaMod) {
	emit("viewingMod", mod);
}

// Persist a dirty draft across reloads so the user doesn't lose work.
const STORAGE_KEY = "barobaro.modListDraft";
watch(orderChanged, (val) => {
	if (val) {
		sessionStorage.setItem(
			STORAGE_KEY,
			JSON.stringify(enabled_mods.value.map((m) => m.steamWorkshopId)),
		);
	} else {
		sessionStorage.removeItem(STORAGE_KEY);
	}
});

function applyMove(from: number, to: number) {
	if (from === to || from < 0 || to < 0) return;
	if (from >= enabled_mods.value.length || to >= enabled_mods.value.length)
		return;
	undoStack.value.push([...enabled_mods.value]);
	const items = [...enabled_mods.value];
	const [moved] = items.splice(from, 1);
	items.splice(to, 0, moved);
	enabled_mods.value = items;
	orderChanged.value = true;
}

function moveBy(index: number, delta: number) {
	applyMove(index, index + delta);
}

onMounted(async () => {
	await nextTick();
	const el = listContainer.value;
	if (!el) return;
	sortable = Sortable.create(el, {
		animation: 150,
		handle: ".mod-list-drag-handle",
		draggable: "[data-draggable]",
		forceFallback: true,
		onEnd(evt) {
			const { oldIndex, newIndex } = evt;
			if (oldIndex == null || newIndex == null || oldIndex === newIndex) return;
			applyMove(oldIndex, newIndex);
		},
	});
});

onUnmounted(() => {
	sortable?.destroy();
	undoStack.value = [];
});

async function saveOrder() {
	saving.value = true;
	try {
		const folders = enabled_mods.value
			.map((m) => m.homeDir?.split(/[\\/]/).filter(Boolean).pop())
			.filter((folder): folder is string => !!folder);
		await reorder_enabled_folders(folders);
		await list_enabled_mods();
		await clear_active_profile();
		orderChanged.value = false;
		undoStack.value = [];
		message.success(t("modList.orderSaved"));
	} catch (error) {
		message.error(String(error));
	} finally {
		saving.value = false;
	}
}

function undoOrder() {
	if (undoStack.value.length === 0) return;
	enabled_mods.value = undoStack.value.pop()!;
	if (undoStack.value.length === 0) {
		orderChanged.value = false;
	}
	message.info(t("modList.orderUndone"));
}
</script>

<style scoped>
.sortable-ghost {
	opacity: 0.4;
}
</style>
