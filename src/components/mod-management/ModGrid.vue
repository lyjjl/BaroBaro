<template>
  <div>
    <EmptyState
        v-if="mods.length === 0"
        :description="$t('modManagement.noInstalledMods')"
        :muted="true"
    />

    <div v-else>
      <div class="mg-bulk-actions">
        <slot name="bulk-actions"/>
        <n-button
            :aria-label="$t('modManagement.clearSelection')"
            :disabled="selectedMods.size === 0"
            ghost
            size="medium"
            @click="$emit('clear-selection')"
        >
          {{ $t('modManagement.clearSelection') }}
        </n-button>
      </div>

      <div
          v-for="mod in mods"
          :key="mod.homeDir || String(mod.steamWorkshopId)"
          :class="{ selected: selectedMods.has(mod.steamWorkshopId) }"
          :aria-pressed="selectedMods.has(mod.steamWorkshopId)"
          class="mg-item"
          role="button"
          tabindex="0"
          @click="$emit('toggle-select', mod.steamWorkshopId)"
          @keydown.enter.prevent="$emit('toggle-select', mod.steamWorkshopId)"
          @keydown.space.prevent="$emit('toggle-select', mod.steamWorkshopId)"
      >
        <div class="mg-content">
          <div class="mg-info">
            <div class="mg-header">
              <h4 class="mg-title">{{ mod.name }}</h4>
              <div class="mg-tags">
                <n-tag
                    v-for="tag in mod.tags.slice(0, 3)"
                    :key="tag"
                    :style="getTagStyle(tag)"
                    round
                    size="small"
                >
                  {{ tag }}
                </n-tag>
                <span v-if="mod.tags.length > 3" class="mg-more-tags">+{{ mod.tags.length - 3 }}</span>
              </div>
            </div>
            <div class="mg-details">
              <span class="mg-detail-item">v{{ mod.modVersion }}</span>
              <span class="mg-detail-item">Game: {{ mod.gameVersion }}</span>
            </div>
          </div>
          <slot :mod="mod" name="mod-actions"/>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts" setup>
import getTagColorConfig from "../../composables/coloredTag.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import EmptyState from "../utils/EmptyState.vue";

defineProps<{
	mods: BarotraumaMod[];
	selectedMods: Set<number>;
}>();

defineEmits<{
	"toggle-select": [modId: number];
	"clear-selection": [];
}>();

function getTagStyle(tag: string) {
	const config = getTagColorConfig(tag);
	return {
		cursor: "pointer",
		transition: "all 0.2s ease",
		opacity: "0.85",
		...config,
	};
}
</script>

<style scoped>
.mg-title {
	margin: 0;
	font-size: var(--text-base);
	font-weight: 600;
	color: var(--n-text-color);
	line-height: 1.2;
	flex: 1;
	white-space: nowrap;
	overflow: hidden;
	text-overflow: ellipsis;
}

.mg-more-tags {
	color: var(--n-text-color-2);
	font-size: 11px;
	font-weight: 500;
}

@media (max-width: 768px) {
	.mg-header {
		flex-direction: column;
		align-items: flex-start;
	}

	.mg-tags {
		max-width: none;
	}

	.mg-details {
		flex-wrap: wrap;
	}
}
</style>

