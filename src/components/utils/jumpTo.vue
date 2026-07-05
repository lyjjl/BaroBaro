<template>
  <slot/>
  <n-button
      :aria-label="$t ? $t('utils.openUrl', { url }) : `Open ${url}`"
      class="inline-action"
      size="small"
      text
      @click="openUrl(url)"
  >
    <n-icon size="1.2em">
      <OpenOutline/>
    </n-icon>
  </n-button>
</template>

<script lang="ts" setup>
import { openUrl } from "@tauri-apps/plugin-opener";
import { OpenOutline } from "@vicons/ionicons5";
import { inject } from "vue";

interface Props {
	url: string;
}

defineProps<Props>();

const $t = inject<((key: string, params?: Record<string, unknown>) => string) | null>(
	"i18n_t",
	null,
);
</script>
