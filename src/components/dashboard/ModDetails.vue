<template>
  <EmptyState
      v-if="mod == null"
      :description="$t('modDetails.notSelected')"
      :icon="ImageIcon"
  />
  <n-grid
      v-else
      :cols="1"
      :x-gap="20"
      class="mod-details-grid"
  >
    <n-gi span="1">
      <n-image
          v-if="mod.previewImage"
          :src="mod.previewImage"
          width="100%"
      >
        <template #error>
          <n-icon :size="48" class="mod-details-error-icon">
            <ImageIcon/>
          </n-icon>
        </template>
      </n-image>
      <div v-else class="mod-details-placeholder">
        <n-icon :size="48">
          <ImageIcon/>
        </n-icon>
        <n-text depth="3">{{ $t('modDetails.noPreview') }}</n-text>
      </div>
    </n-gi>

    <n-gi span="1">
      <n-descriptions :column="2">
        <n-descriptions-item :label="$t('modDetails.name')" span="2">
          <InlineCode :display-text="mod.name"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.status')" span="2">
          <n-flex :size="6" align="center">
            <n-tag :type="enabledIndex >= 0 ? 'success' : 'default'" size="small">
              {{ enabledIndex >= 0 ? $t('modDetails.enabled') : $t('modDetails.disabled') }}
            </n-tag>
            <n-text v-if="enabledIndex >= 0" depth="3">
              {{ $t('modDetails.loadOrder', { order: enabledIndex + 1 }) }}
            </n-text>
          </n-flex>
        </n-descriptions-item>
        <n-descriptions-item
            v-if="mod.homeDir"
            :label="$t('modDetails.homeDir')"
            span="2"
        >
          <n-flex :size="4" align="center">
            <InlineCode :display-text="mod.homeDir"/>
            <Reveal :path="mod.homeDir"/>
          </n-flex>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.version')">
          <InlineCode :display-text="mod.modVersion || '-'"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.gameVersion')">
          <InlineCode :display-text="mod.gameVersion || '-'"/>
        </n-descriptions-item>
        <n-descriptions-item
            v-if="mod.steamWorkshopId > 0"
            :label="$t('modDetails.workshopId')"
            span="2"
        >
          <n-flex :size="4" align="center">
            <InlineCode :display-text="mod.steamWorkshopId.toString()"/>
            <JumpTo :url="`https://steamcommunity.com/sharedfiles/filedetails/?id=${mod.steamWorkshopId}`"/>
          </n-flex>
        </n-descriptions-item>
        <n-descriptions-item
            v-if="mod.creator"
            :label="$t('modDetails.author')"
            span="2"
        >
          <n-flex :size="4" align="center">
            <InlineCode :display-text="mod.creator.toString()"/>
            <JumpTo :url="`https://steamcommunity.com/profiles/${mod.creator}`"/>
          </n-flex>
        </n-descriptions-item>
        <n-descriptions-item
            v-if="mod.lastModified"
            :label="$t('modDetails.lastModified')"
        >
          <InlineCode :display-text="formatTimestampToDate(mod.lastModified)"/>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.subscribers" :label="$t('modDetails.subscribers')">
          <InlineCode :display-text="abbreviate(mod.subscribers).toString()"/>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.size" :label="$t('modDetails.size')">
          <InlineCode :display-text="bytes(mod.size) ?? '-'"/>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.fileCount" :label="$t('modDetails.fileCount')">
          <InlineCode :display-text="mod.fileCount.toLocaleString()"/>
        </n-descriptions-item>
        <n-descriptions-item
            v-if="mod.contentFileCount"
            :label="$t('modDetails.contentEntries')"
        >
          <InlineCode :display-text="mod.contentFileCount.toLocaleString()"/>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.likes" :label="$t('modDetails.likes')">
          <InlineCode :display-text="abbreviate(mod.likes).toString()"/>
        </n-descriptions-item>

        <n-descriptions-item :label="$t('modDetails.hash')" span="2">
          <n-tag
              :title="mod.hashDetail ?? undefined"
              :type="hashTagType"
              size="small"
          >
            {{ hashLabel }}
          </n-tag>
        </n-descriptions-item>
      </n-descriptions>
    </n-gi>

    <n-gi v-if="mod.tags.length > 0" span="1">
      <n-flex class="mod-display-tags">
        <n-tag
            v-for="tag in mod.tags"
            :key="tag"
            :color="getTagColorConfig(tag)"
            :aria-label="tag"
            class="mod-tag"
            round
            size="medium"
            @click="openUrl(`https://steamcommunity.com/workshop/browse/?appid=602960&requiredtags[]=${encodeURIComponent(tag)}`)"
        >
          {{ tag }}
        </n-tag>
      </n-flex>
    </n-gi>
  </n-grid>
</template>

<script lang="ts" setup>
import { openUrl } from "@tauri-apps/plugin-opener";
import { ImageOutline } from "@vicons/ionicons5";
import bytes from "bytes";
import abbreviate from "number-abbreviate";
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import getTagColorConfig from "../../composables/coloredTag.ts";
import { formatTimestampToDate } from "../../composables/utils.ts";
import { enabled_mods } from "../../invokes.ts";
import { HashStatus } from "../../proto/mods.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import EmptyState from "../utils/EmptyState.vue";
import InlineCode from "../utils/inlineCode.vue";
import JumpTo from "../utils/jumpTo.vue";
import Reveal from "../utils/Reveal.vue";

const ImageIcon = ImageOutline;
const { t } = useI18n();

interface Props {
	mod: BarotraumaMod | null;
}

const props = defineProps<Props>();

const enabledIndex = computed(() => {
	const current = props.mod;
	if (!current) return -1;
	return enabled_mods.value.findIndex((candidate) => {
		if (current.homeDir && candidate.homeDir) {
			return current.homeDir === candidate.homeDir;
		}
		return (
			current.steamWorkshopId > 0 &&
			candidate.steamWorkshopId === current.steamWorkshopId
		);
	});
});

const hashLabel = computed(() => {
	switch (props.mod?.hashStatus) {
		case HashStatus.Verified:
			return t("modDetails.hashVerified");
		case HashStatus.Mismatch:
			return t("modDetails.hashMismatch");
		case HashStatus.Missing:
			return t("modDetails.hashMissing");
		case HashStatus.Legacy:
			return t("modDetails.hashLegacy");
		case HashStatus.NotProvided:
			return t("modDetails.hashNotProvided");
		default:
			return t("modDetails.hashUnknown");
	}
});

const hashTagType = computed<"default" | "success" | "error">(() => {
	switch (props.mod?.hashStatus) {
		case HashStatus.Verified:
			return "success";
		case HashStatus.Mismatch:
		case HashStatus.Missing:
			return "error";
		case HashStatus.Legacy:
			return "default";
		default:
			return "default";
	}
});
</script>

<style scoped>
.mod-details-placeholder {
	display: flex;
	min-height: 220px;
	flex-direction: column;
	align-items: center;
	justify-content: center;
	gap: var(--space-sm);
	border: 1px dashed var(--n-border-color);
	border-radius: var(--radius-lg);
	color: var(--n-text-color-3);
}
</style>
