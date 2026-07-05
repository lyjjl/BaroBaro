<template>
  <EmptyState
      v-if="mod == null || mod.previewImage === undefined"
      :description="$t('modDetails.notSelected')"
      :icon="ImageIcon"
  />
  <n-grid
      v-else
      :cols="7"
      :x-gap="20"
      class="mod-details-grid"
  >
    <n-gi span="4">
      <n-image
          v-if="imageRendered"
          :src="mod.previewImage"
          width="100%"
          @load="imageRendered = true"
      >
        <template #error>
          <n-icon :size="48" class="mod-details-error-icon">
            <ImageIcon/>
          </n-icon>
        </template>
      </n-image>
      <n-skeleton
          v-else
          :sharp="false"
          :size="'large'"
          class="mod-details-preview-skeleton"
      />
    </n-gi>

    <n-gi v-if="!!mod.creator" span="3">
      <n-descriptions :column="2">
        <n-descriptions-item :label="$t('modDetails.name')" span="2">
          <InlineCode :display-text="mod.name"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.author')" span="2">
          <InlineCode :display-text="(mod.creator ?? 0).toString()"/>
          <JumpTo :url="`https://steamcommunity.com/profiles/${mod.creator}`"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.lastModified')">
          <InlineCode :display-text="formatTimestampToDate(mod.lastModified ?? 0)"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.subscribers')">
          <InlineCode :display-text="abbreviate(mod.subscribers ?? 0).toString()"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.size')">
          <InlineCode :display-text="bytes(mod.size ?? 0) ?? 'null'"/>
        </n-descriptions-item>
        <n-descriptions-item :label="$t('modDetails.likes')">
          <InlineCode :display-text="abbreviate(mod.likes ?? 0).toString()"/>
        </n-descriptions-item>
      </n-descriptions>
    </n-gi>
    <n-gi v-else span="3">
      <n-skeleton :height="24" :repeat="6" text/>
    </n-gi>

    <n-gi v-if="mod.tags" span="7">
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
    <n-gi v-else span="7">
      <n-flex>
        <n-skeleton
            v-for="i in 4"
            :key="i"
            class="mod-details-tags-skeleton"
            round
        />
      </n-flex>
    </n-gi>
  </n-grid>
</template>

<script lang="ts" setup>
import { openUrl } from "@tauri-apps/plugin-opener";
import { ImageOutline } from "@vicons/ionicons5";
import bytes from "bytes";
import abbreviate from "number-abbreviate";
import { ref, watch } from "vue";
import getTagColorConfig from "../../composables/coloredTag.ts";
import { formatTimestampToDate } from "../../composables/utils.ts";
import type { BarotraumaMod } from "../../proto/mods.ts";
import EmptyState from "../utils/EmptyState.vue";
import InlineCode from "../utils/inlineCode.vue";
import JumpTo from "../utils/jumpTo.vue";

const ImageIcon = ImageOutline;

const imageRendered = ref(false);

interface Props {
	mod: BarotraumaMod | null;
}

const props = defineProps<Props>();
watch(
	() => props.mod,
	() => {
		imageRendered.value = false;
	},
);
</script>


