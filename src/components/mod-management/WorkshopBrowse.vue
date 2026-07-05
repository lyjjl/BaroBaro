<template>
  <div class="p-sm">
    <n-input
        v-model:value="searchQuery"
        :placeholder="$t('browse.searchPlaceholder')"
        class="m-md"
        clearable
    >
      <template #prefix>
        <n-icon>
          <SearchIcon/>
        </n-icon>
      </template>
    </n-input>

    <n-spin :show="loading" class="w-full">
      <EmptyState
          v-if="!loading && filteredMods.length === 0"
          :description="$t('browse.noResults')"
          :muted="true"
      />

      <div v-else class="browse-grid">
        <n-card
            v-for="mod in filteredMods"
            :key="mod.publishedFileId"
            :title="mod.title"
            hoverable
            size="small"
        >
          <template #cover>
            <img
                v-if="mod.previewUrl"
                :alt="mod.title"
                :src="mod.previewUrl"
                class="browse-cover"
            />
          </template>
          <div class="browse-meta">
            <n-tag v-if="mod.subscriptions > 0" size="small" type="info">
              {{ mod.subscriptions }} subs
            </n-tag>
            <n-tag v-if="mod.favorited > 0" size="small" type="info">
              {{ mod.favorited }} favs
            </n-tag>
          </div>
          <template #action>
            <n-button
                :aria-label="$t('browse.download')"
                size="small"
                type="primary"
                @click="handleDownload(mod.publishedFileId)"
            >
              {{ $t('browse.download') }}
            </n-button>
          </template>
        </n-card>
      </div>
    </n-spin>
  </div>
</template>

<script lang="ts" setup>
import { SearchOutline } from "@vicons/ionicons5";
import { useMessage } from "naive-ui";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { download_mods, get_popular_mods } from "../../invokes.ts";
import type { WorkshopItem } from "../../proto/workshop.ts";
import EmptyState from "../utils/EmptyState.vue";

const SearchIcon = SearchOutline;

const message = useMessage();
const { t } = useI18n();
const loading = ref(false);
const searchQuery = ref("");
const popularMods = ref<WorkshopItem[]>([]);

const filteredMods = computed(() => {
	const query = searchQuery.value.toLowerCase().trim();
	if (!query) return popularMods.value;
	return popularMods.value.filter(
		(m) =>
			m.title.toLowerCase().includes(query) ||
			m.description?.toLowerCase().includes(query),
	);
});

onMounted(async () => {
	loading.value = true;
	try {
		popularMods.value = await get_popular_mods();
	} catch {
		// Silent — advisory feature
	} finally {
		loading.value = false;
	}
});

async function handleDownload(id: number) {
	try {
		await download_mods([id]);
		message.success(t("browse.downloadStarted"));
	} catch (error) {
		message.error(String(error));
	}
}
</script>


