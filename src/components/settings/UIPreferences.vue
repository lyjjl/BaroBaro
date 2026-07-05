<template>
  <n-grid :cols="1" :x-gap="16" :y-gap="24">
    <n-gi>
      <n-card class="form-section animate-fade-in">
        <template #header>
          <n-flex :size="12" align="center">
            <n-icon :size="20">
              <SettingsIcon/>
            </n-icon>
            <n-text strong class="text-lg">
              {{ $t('settings.appearanceLanguage') }}
            </n-text>
          </n-flex>
        </template>

        <n-flex :size="16" vertical>
          <n-form-item :label="$t('settings.languageLabel')" label-placement="left">
            <n-select
                v-model:value="languageModel"
                :aria-label="$t('settings.languageLabel')"
                :options="[
                  { label: langShowMapping[Language.EN], value: Language.EN },
                  { label: langShowMapping[Language.ZH], value: Language.ZH },
                ]"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.themeLabel')" label-placement="left">
            <n-select
                v-model:value="themeModel"
                :aria-label="$t('settings.themeLabel')"
                :options="[
                  { label: $t('settings.light'), value: Theme.Light },
                  { label: $t('settings.dark'), value: Theme.Dark },
                ]"
            />
          </n-form-item>
        </n-flex>
      </n-card>
    </n-gi>

    <n-gi>
      <n-card class="form-section animate-fade-in">
        <template #header>
          <n-flex :size="12" align="center">
            <n-icon :size="20">
              <ImageIcon/>
            </n-icon>
            <n-text strong class="text-lg">
              {{ $t('settings.backgroundCustomization') }}
            </n-text>
          </n-flex>
        </template>

        <n-flex :size="16" vertical>
          <n-form-item :label="$t('settings.backgroundImage')" label-placement="left">
            <n-flex :size="8" align="center">
              <n-input
                  v-model:value="backgroundImageModel"
                  :aria-label="$t('settings.backgroundImage')"
                  :placeholder="$t('settings.noImageSelected')"
                  readonly
              />
              <n-button
                  :aria-label="$t('settings.browseForImage')"
                  @click="selectBackgroundImage"
              >
                {{ $t('settings.browseForImage') }}
              </n-button>
              <n-button
                  v-if="backgroundImageModel"
                  :aria-label="$t('settings.clear')"
                  class="clear-button"
                  type="error"
                  @click="clearBackgroundImage"
              >
                {{ $t('settings.clear') }}
              </n-button>
            </n-flex>
          </n-form-item>

          <n-form-item :label="$t('settings.backgroundOpacity')" label-placement="left">
            <n-slider
                v-model:value="backgroundOpacityModel"
                :aria-label="$t('settings.backgroundOpacity')"
                :max="1"
                :min="0"
                :step="0.05"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.backgroundBlur')" label-placement="left">
            <n-slider
                v-model:value="backgroundBlurModel"
                :aria-label="$t('settings.backgroundBlur')"
                :max="20"
                :min="0"
                :step="1"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.foregroundOpacity')" label-placement="left">
            <n-slider
                v-model:value="foregroundOpacityModel"
                :aria-label="$t('settings.foregroundOpacity')"
                :max="1"
                :min="0"
                :step="0.05"
            />
          </n-form-item>
        </n-flex>
      </n-card>
    </n-gi>
  </n-grid>
</template>

<script lang="ts" setup>
import { ImageOutline, SettingsOutline } from "@vicons/ionicons5";
import { open } from "@tauri-apps/plugin-dialog";
import { computed, inject, type Ref } from "vue";
import { setTheme, setTransparent } from "../../composables/useTheme.ts";
import type { Config } from "../../proto/config.ts";
import { Language, Theme, UIConfig } from "../../proto/config.ts";

const SettingsIcon = SettingsOutline;
const ImageIcon = ImageOutline;

const langShowMapping: Record<Language, string> = {
	[Language.EN]: "English",
	[Language.ZH]: "中文",
	[Language.UNRECOGNIZED]: "Unknown",
};

const draft = inject<Ref<Config>>("settingsDraft")!;

function ensureUI(): NonNullable<Config["uiConfig"]> {
	if (!draft.value.uiConfig) {
		draft.value.uiConfig = UIConfig.fromPartial({});
	}
	return draft.value.uiConfig;
}

const languageModel = computed({
	get: () => draft.value.uiConfig?.language ?? Language.EN,
	set: (value) => {
		ensureUI().language = value;
		setTheme();
	},
});

const themeModel = computed({
	get: () => draft.value.uiConfig?.theme ?? Theme.Light,
	set: (value) => {
		ensureUI().theme = value;
		setTheme();
	},
});

const backgroundImageModel = computed({
	get: () => draft.value.uiConfig?.backgroundImage ?? "",
	set: (value) => {
		ensureUI().backgroundImage = value;
	},
});

const backgroundOpacityModel = computed({
	get: () => draft.value.uiConfig?.backgroundOpacity ?? 0.5,
	set: (value) => {
		ensureUI().backgroundOpacity = value;
	},
});

const backgroundBlurModel = computed({
	get: () => draft.value.uiConfig?.backgroundBlur ?? 0,
	set: (value) => {
		ensureUI().backgroundBlur = value;
	},
});

const foregroundOpacityModel = computed({
	get: () => draft.value.uiConfig?.foregroundOpacity ?? 0.4,
	set: (value) => {
		ensureUI().foregroundOpacity = value;
		setTransparent();
	},
});

const selectBackgroundImage = async () => {
	try {
		const selectedPath = await open({
			multiple: false,
			title: "Select Background Image",
			filters: [
				{ name: "Images", extensions: ["png", "jpg", "jpeg", "gif", "webp"] },
			],
		});
		if (selectedPath) {
			backgroundImageModel.value = selectedPath as string;
		}
	} catch (error) {
		console.error("Failed to select background image:", error);
	}
};

const clearBackgroundImage = () => {
	backgroundImageModel.value = "";
};
</script>

<style scoped>
.form-section {
	transition: all var(--transition-base);
}

.form-section:hover {
	box-shadow: var(--shadow-sm);
}
</style>
