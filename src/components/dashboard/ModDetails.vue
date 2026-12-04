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
    <n-gi v-if="mod.previewImage" span="1">
      <n-image :src="mod.previewImage" width="100%">
        <template #error>
          <n-icon :size="48" class="mod-details-error-icon">
            <ImageIcon/>
          </n-icon>
        </template>
      </n-image>
    </n-gi>

    <n-gi span="1">
      <n-descriptions :column="1">
        <n-descriptions-item
            v-if="mod.description?.trim()"
            :content-style="{ overflowWrap: 'anywhere' }"
            :label="$t('modDetails.description')"
        >
          <n-ellipsis :line-clamp="5">{{ mod.description }}</n-ellipsis>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.creator" :label="$t('modDetails.author')">
          <n-flex :size="4" align="center">
            <InlineCode :display-text="mod.creator.toString()"/>
            <JumpTo :url="`https://steamcommunity.com/profiles/${mod.creator}`"/>
          </n-flex>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.lastModified" :label="$t('modDetails.lastUpdated')">
          <InlineCode :display-text="formatTimestampToDate(mod.lastModified)"/>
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
        <n-descriptions-item v-if="mod.subscribers" :label="$t('modDetails.subscribers')">
          <InlineCode :display-text="abbreviate(mod.subscribers).toString()"/>
        </n-descriptions-item>
        <n-descriptions-item v-if="mod.likes" :label="$t('modDetails.likes')">
          <InlineCode :display-text="abbreviate(mod.likes).toString()"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.hash')">
          <n-tag :type="hashTagType" size="small">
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
import { HashStatus } from "../../proto/mods.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import EmptyState from "../utils/EmptyState.vue";
import InlineCode from "../utils/inlineCode.vue";
import JumpTo from "../utils/jumpTo.vue";

const ImageIcon = ImageOutline;
const { t } = useI18n();

interface Props {
	mod: BarotraumaMod | null;
}

const props = defineProps<Props>();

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
		default:
			return "default";
	}
});
</script>
