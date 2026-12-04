<template>
  <n-grid :cols="1" :x-gap="16" :y-gap="16">
    <n-gi>
      <n-card class="animate-fade-in">
        <template #header>
          <n-h3>{{ $t('settings.gameAndSteam') }}</n-h3>
        </template>

        <n-form :label-width="180">
          <n-form-item :label="$t('settings.gameHome')">
            <n-input-group>
              <n-input
                  v-model:value="draft.gameHome"
                  :placeholder="$t('settings.gameHomePlaceholder')"
                  readonly
              />
              <n-button
                  :aria-label="$t('settings.browse')"
                  @click="browseGamePath"
              >
                {{ $t('settings.browse') }}
              </n-button>
            </n-input-group>
          </n-form-item>

          <n-form-item :label="$t('settings.steamCmdHome')">
            <n-input-group>
              <n-input
                  v-model:value="draft.steamcmdHome"
                  :placeholder="$t('settings.steamCmdHomePlaceholder')"
                  readonly
              />
              <n-button
                  :aria-label="$t('settings.browse')"
                  @click="browseSteamCmdPath"
              >
                {{ $t('settings.browse') }}
              </n-button>
            </n-input-group>
          </n-form-item>

          <n-form-item :label="$t('settings.steamCmdExecutable')">
            <n-input-group>
              <n-input
                  v-model:value="steamcmdExecutable"
                  :placeholder="$t('settings.steamCmdExecutablePlaceholder')"
                  readonly
              />
              <n-button @click="browseSteamCmdExecutable">{{ $t('settings.browse') }}</n-button>
              <n-button v-if="steamcmdExecutable" @click="clearSteamCmdExecutable">
                {{ $t('settings.clear') }}
              </n-button>
            </n-input-group>
          </n-form-item>

          <n-form-item :label="$t('settings.steamUsername')">
            <n-input
                v-model:value="steamcmdUsername"
                :aria-label="$t('settings.steamUsername')"
                :placeholder="$t('settings.steamUsernamePlaceholder')"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.steamPassword')">
            <n-input
                v-model:value="steamcmdPassword"
                :aria-label="$t('settings.steamPassword')"
                :placeholder="passwordPlaceholder"
                :show-password-on="'click'"
                type="password"
            />
            <p class="dialog-helper-text">
              {{ $t('settings.passwordStored') }}
            </p>
          </n-form-item>

          <n-form-item :label="$t('settings.parallelDownloads')">
            <n-input-number
                v-model:value="parallel"
                :aria-label="$t('settings.parallelDownloads')"
                :max="10"
                :min="1"
                :placeholder="$t('settings.parallelDownloadsPlaceholder')"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.installStrategy')">
            <div class="strategy-field">
              <n-select
                  v-model:value="installStrategy"
                  :aria-label="$t('settings.installStrategy')"
                  :options="installStrategyOptions"
              />
              <p class="dialog-helper-text">{{ strategyHint }}</p>
            </div>
          </n-form-item>
        </n-form>
      </n-card>
    </n-gi>

    <n-gi>
      <n-card class="form-section animate-fade-in">
        <template #header>
          <n-h3>{{ $t('settings.loggingAndAdvanced') }}</n-h3>
        </template>

        <n-form :label-width="220">
          <n-form-item :label="$t('settings.logLevel')">
            <n-select
                v-model:value="loglevel"
                :aria-label="$t('settings.logLevel')"
                :options="logLevelOptions"
            />
          </n-form-item>

          <n-form-item :label="$t('settings.metadataRetrieveBatchsize')">
            <n-input-number
                v-model:value="metadataBatchSize"
                :aria-label="$t('settings.metadataRetrieveBatchsize')"
                :min="0"
                :placeholder="$t('settings.metadataRetrieveBatchsizePlaceholder')"
            />
          </n-form-item>
        </n-form>
      </n-card>
    </n-gi>
  </n-grid>
</template>

<script lang="ts" setup>
import { message, open } from "@tauri-apps/plugin-dialog";
import { computed, inject, onMounted, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { refresh_config } from "../../invokes.ts";
import type { Config } from "../../proto/config.ts";
import {
	InstallStrategy,
	installStrategyToJSON,
	Level,
	levelToJSON,
	SteamCmdConfig,
} from "../../proto/config.ts";

const { t } = useI18n();

const draft = inject<Ref<Config>>("settingsDraft")!;

const loglevel = computed({
	get: () => draft.value.loglevel,
	set: (newValue) => {
		if (newValue === Level.UNRECOGNIZED) newValue = Level.Info;
		draft.value.loglevel = newValue;
	},
});

const installStrategy = computed({
	get: () => draft.value.installStrategy,
	set: (newValue) => {
		if (newValue === InstallStrategy.UNRECOGNIZED)
			newValue = InstallStrategy.Copy;
		draft.value.installStrategy = newValue;
	},
});

const steamcmdUsername = computed({
	get: () => draft.value.steamcmdConfig?.username ?? "",
	set: (newValue) => {
		if (!draft.value.steamcmdConfig) {
			draft.value.steamcmdConfig = SteamCmdConfig.fromPartial({
				username: newValue,
			});
		} else {
			draft.value.steamcmdConfig.username = newValue;
		}
	},
});

const steamcmdPassword = computed({
	get: () => draft.value.steamcmdConfig?.password ?? "",
	set: (newValue) => {
		if (!draft.value.steamcmdConfig) {
			draft.value.steamcmdConfig = SteamCmdConfig.fromPartial({
				password: newValue,
			});
		} else {
			draft.value.steamcmdConfig.password = newValue;
		}
	},
});

const parallel = computed({
	get: () => draft.value.steamcmdConfig?.parallel ?? 1,
	set: (newValue) => {
		if (!draft.value.steamcmdConfig) {
			draft.value.steamcmdConfig = SteamCmdConfig.fromPartial({
				parallel: newValue,
			});
		} else {
			draft.value.steamcmdConfig.parallel = newValue;
		}
	},
});

const metadataBatchSize = computed({
	get: () => (draft.value as any).metadataBatchSize ?? 0,
	set: (newValue) => {
		(draft.value as any).metadataBatchSize = newValue;
	},
});

// Password UX: when a value is already stored, show a placeholder instead
// of the actual value. Typing in the field writes the new value normally.
const passwordPlaceholder = computed(() =>
	steamcmdPassword.value
		? t("settings.passwordSet")
		: t("settings.steamPasswordPlaceholder"),
);

const logLevelOptions = [
	{ label: levelToJSON(Level.Trace), value: Level.Trace },
	{ label: levelToJSON(Level.Debug), value: Level.Debug },
	{ label: levelToJSON(Level.Info), value: Level.Info },
	{ label: levelToJSON(Level.Warn), value: Level.Warn },
	{ label: levelToJSON(Level.Error), value: Level.Error },
];

const installStrategyOptions = [
	{
		label: installStrategyToJSON(InstallStrategy.Copy),
		value: InstallStrategy.Copy,
	},
	{
		label: installStrategyToJSON(InstallStrategy.Softlink),
		value: InstallStrategy.Softlink,
	},
	{
		label: installStrategyToJSON(InstallStrategy.Hardlink),
		value: InstallStrategy.Hardlink,
	},
];

const strategyHint = computed(() => {
	switch (installStrategy.value) {
		case InstallStrategy.Softlink:
			return t("settings.softlinkHint");
		case InstallStrategy.Hardlink:
			return t("settings.hardlinkHint");
		default:
			return t("settings.strategyCopyHint");
	}
});

const steamcmdExecutable = computed({
	get: () => draft.value.steamcmdConfig?.executable ?? "",
	set: (newValue) => {
		if (!draft.value.steamcmdConfig) {
			draft.value.steamcmdConfig = SteamCmdConfig.fromPartial({
				executable: newValue,
			});
		} else {
			draft.value.steamcmdConfig.executable = newValue || undefined;
		}
	},
});

function clearSteamCmdExecutable() {
	steamcmdExecutable.value = "";
}

const browseSteamCmdExecutable = async () => {
	try {
		const selected = await open({
			directory: false,
			multiple: false,
			title: t("settings.selectSteamCmdExecutableTitle"),
		});
		if (selected) {
			steamcmdExecutable.value = selected as string;
		}
	} catch (error) {
		await showError(t("settings.steamCmdExecutable"), error);
	}
};

const showError = async (title: string, error: any) => {
	console.error(title, error);
	await message(`Error: ${error.message || error}`, { title, kind: "error" });
};

const browseGamePath = async () => {
	try {
		const selected = await open({
			directory: true,
			multiple: false,
			title: t("settings.selectGamePathTitle"),
		});

		if (selected) {
			draft.value.gameHome = selected as string;
		}
	} catch (error) {
		await showError(t("settings.gamePathError"), error);
	}
};

const browseSteamCmdPath = async () => {
	try {
		const selected = await open({
			directory: true,
			multiple: false,
			title: t("settings.selectSteamCmdPathTitle"),
		});

		if (selected) {
			draft.value.steamcmdHome = selected as string;
		}
	} catch (error) {
		await showError(t("settings.steamCmdPathError"), error);
	}
};

onMounted(() => {
	refresh_config();
});
</script>

<style scoped>
.strategy-field {
	display: flex;
	flex-direction: column;
	gap: var(--space-xs);
	max-width: 420px;
}
</style>
