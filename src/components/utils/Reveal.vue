<template>
  <slot/>
  <n-button
      :aria-label="$t ? $t('utils.revealInFolder', { path }) : `Reveal ${path} in file manager`"
      class="inline-action"
      size="small"
      text
      @click="revealItemInDir(path)"
  >
    <n-icon size="1.2em">
      <FolderOpenOutline/>
    </n-icon>
  </n-button>
</template>

<script lang="ts" setup>
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { FolderOpenOutline } from "@vicons/ionicons5";
import { inject } from "vue";

interface Props {
	path: string;
}

defineProps<Props>();

// Provide an aria-label translation when an i18n instance is available
// (so this util can be used both inside and outside the i18n provider scope).
const $t = inject<((key: string, params?: Record<string, unknown>) => string) | null>(
	"i18n_t",
	null,
);
</script>
