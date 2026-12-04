<template>
  <n-card
      :class="[`stagger-${Math.min(index, 6)}`]"
      :aria-label="mod.name"
      class="mod-card"
      hoverable
      role="button"
      tabindex="0"
      @click="onClick()"
      @keydown.enter.prevent="onClick()"
      @keydown.space.prevent="onClick()"
  >
    <n-thing>
      <template #header>
        <div class="mod-card-header">
          <n-tooltip :show-arrow="true">
            <template #trigger>
              <div
                  :class="is_enabled(mod) ? 'enabled' : 'disabled'"
                  :aria-label="is_enabled(mod) ? $t('modCard.enabled') : $t('modCard.disabled')"
                  class="mod-status-indicator"
                  role="img"
              />
            </template>
            {{
              is_enabled(mod) ? $t("modCard.enabled") : $t("modCard.disabled")
            }}
          </n-tooltip>
          <n-text class="mod-card-title" strong>{{ mod.name }}</n-text>
          <n-tag
              v-if="mod.corePackage"
              :aria-label="$t('modCard.corePackage')"
              class="mod-badge"
              round
              size="small"
              type="info"
          >
            {{ $t('modCard.corePackage') }}
          </n-tag>
          <n-tag
              v-if="mod.hashStatus === HashStatus.Mismatch"
              :title="mod.hashDetail ?? undefined"
              class="mod-badge"
              round
              size="small"
              type="error"
          >
            {{ $t('modCard.hashMismatch') }}
          </n-tag>
          <n-tag
              v-else-if="mod.hashStatus === HashStatus.Missing"
              :title="mod.hashDetail ?? undefined"
              class="mod-badge"
              round
              size="small"
              type="error"
          >
            {{ $t('modCard.missingFiles') }}
          </n-tag>
        </div>
      </template>
      <template #description>
        <n-flex :size="8" align="center">
          <n-tag
              v-if="mod.homeDir"
              :aria-label="$t('modCard.localMod')"
              round
              size="small"
              type="default"
          >
            <n-icon :size="14" class="m-xs">
              <FolderOutline/>
            </n-icon>
            {{ $t('modCard.localMod') }}
          </n-tag>
        </n-flex>
      </template>
      <template #default>
        <n-flex :size="8" class="m-sm" vertical>
          <n-descriptions :column="1" label-placement="left" size="small">
            <n-descriptions-item :label="$t('modCard.version')">
              <InlineCode :display-text="mod.modVersion || '-'"/>
            </n-descriptions-item>
            <n-descriptions-item :label="$t('modCard.gameVersion')">
              <InlineCode :display-text="mod.gameVersion || '-'"/>
            </n-descriptions-item>
            <n-descriptions-item
                v-if="mod.steamWorkshopId > 0"
                :label="$t('modCard.steamWorkshopId')"
            >
              <n-flex :size="4" align="center">
                <InlineCode :display-text="mod.steamWorkshopId.toString()"/>
                <JumpTo :url="`https://steamcommunity.com/sharedfiles/filedetails/?id=${mod.steamWorkshopId}`"/>
              </n-flex>
            </n-descriptions-item>
            <n-descriptions-item
                v-if="mod.homeDir"
                :label="$t('modCard.homeDir')"
            >
              <n-flex :size="4" align="center">
                <InlineCode :display-text="mod.homeDir"/>
                <Reveal :path="mod.homeDir"/>
              </n-flex>
            </n-descriptions-item>
          </n-descriptions>
        </n-flex>
      </template>
    </n-thing>
  </n-card>
</template>

<script lang="ts" setup>
import { FolderOutline } from "@vicons/ionicons5";
import { enabled_mods } from "../../invokes.ts";
import { HashStatus } from "../../proto/mods.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import InlineCode from "../utils/inlineCode.vue";
import JumpTo from "../utils/jumpTo.vue";
import Reveal from "../utils/Reveal.vue";

interface Props {
	mod: BarotraumaMod;
	index: number;
}

const is_enabled = (mod: BarotraumaMod): boolean => {
	return !!enabled_mods.value.find(
		(m) => m.steamWorkshopId === mod.steamWorkshopId,
	);
};

const props = defineProps<Props>();

type Emits = (e: "modSelected", data: BarotraumaMod) => void;
const emit = defineEmits<Emits>();

const onClick = () => {
	emit("modSelected", props.mod);
};
</script>

<style scoped>
/* The .mod-card / .mod-status-indicator / .mod-card-title / .mod-badge
   selectors live in src/assets/styles.css so that the design tokens
   remain the single source of truth. */
</style>
