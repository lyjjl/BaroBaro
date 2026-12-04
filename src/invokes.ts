import { invoke } from "@tauri-apps/api/core";
import { computed, type Ref, ref } from "vue";
import { BuildInfo } from "./proto/build_info.ts";
import { Config, ServerInstance } from "./proto/config";
import type { BarotraumaMod, ModList } from "./proto/mods";
import type { WorkshopItem } from "./proto/workshop.ts";

export const config: Ref<Config> = ref(Config.create());
export const installed_mod: Ref<BarotraumaMod[]> = ref([]);
export const mod_lists: Ref<ModList[]> = ref([]);
export const enabled_mods: Ref<BarotraumaMod[]> = ref([]);

/** null means the client; otherwise a dedicated server instance id. */
export const current_target: Ref<string | null> = ref(
	localStorage.getItem("barobaro.target") || null,
);
export const server_views: Ref<ServerView[]> = ref([]);

export const BAROTRAUMA_GAME_ID: number = 602960;

export interface ServerPathCandidate {
	label: string;
	path: string;
	exists: boolean;
}

export interface ServerLayout {
	installDir: string;
	configFile: string;
	configDir: string;
	localModsDir: string;
	modListsDir: string;
	workshopInstalledDirs: string[];
	configExists: boolean;
	localModsExists: boolean;
	usingDataDirOverride: boolean;
	candidates: ServerPathCandidate[];
	notes: string[];
}

export interface ServerView {
	instance: ServerInstance;
	layout: ServerLayout | null;
	error: string | null;
}

export interface InstalledModReport {
	modId: number;
	folder: string;
	source: string;
	target: string;
	strategy: string;
	replaced: boolean;
	files: number;
	directories: number;
	links: number;
	alreadyPresent: boolean;
}

export interface FailedModReport {
	modId: number;
	folder: string;
	error: string;
}

export interface InstallReport {
	target: string;
	targetLabel: string;
	localModsDir: string;
	configFile: string;
	strategy: string;
	installed: InstalledModReport[];
	failed: FailedModReport[];
}

export interface InstallPreviewItem {
	modId: number;
	folder: string;
	source: string | null;
	target: string;
	strategy: string;
	alreadyPresent: boolean;
	error: string | null;
}

export interface InstallPreview {
	target: string;
	targetLabel: string;
	localModsDir: string;
	configFile: string;
	strategy: string;
	items: InstallPreviewItem[];
}

export interface SourceDir {
	path: string;
	exists: boolean;
	label: string;
}

export interface SourceMod {
	folder: string;
	path: string;
	steamWorkshopId: number | null;
	origin: string;
}

export interface ClientSourceView {
	dirs: SourceDir[];
	mods: SourceMod[];
}

export interface UninstallReport {
	target: string;
	removed: string[];
	backups: string[];
	errors: string[];
}

export interface ImportReport {
	serverId: string;
	profileName: string;
	installed: string[];
	alreadyPresent: string[];
	missing: string[];
	profilePath: string;
}

export async function refresh_config() {
	config.value = await invoke("read_config").then((data) =>
		Config.fromJSON(data),
	);
}

export const active_profile = computed<string | null>(() => {
	if (current_target.value) {
		const stored = config.value.servers.find(
			(instance) => instance.id === current_target.value,
		);
		return stored?.activeProfile ?? null;
	}
	return config.value.activeProfile ?? null;
});

export const current_target_label = computed<string>(() => {
	if (!current_target.value) return "Client";
	const server = server_views.value.find(
		(view) => view.instance.id === current_target.value,
	);
	return server?.instance.name || server?.instance.installDir || "Server";
});

export const is_server_target = computed(() => current_target.value !== null);

function targetArg(value: string | null = current_target.value) {
	return value === null ? null : value;
}

export async function load_servers() {
	server_views.value = await invoke<ServerView[]>("list_servers");
	if (
		current_target.value !== null &&
		!server_views.value.some(
			(view) => view.instance.id === current_target.value,
		)
	) {
		current_target.value = null;
		localStorage.setItem("barobaro.target", "client");
	}
}

export async function set_current_target(id: string | null) {
	current_target.value = id;
	localStorage.setItem("barobaro.target", id ?? "client");
	installed_mod.value = [];
	enabled_mods.value = [];
	mod_lists.value = [];
	await invoke("set_active_server", { id });
	await reload_target_data();
}

export async function reload_target_data() {
	const results = await Promise.allSettled([
		list_installed_mods(),
		list_enabled_mods(),
		list_mod_lists(),
	]);
	for (const result of results) {
		if (result.status === "rejected") {
			console.warn("Target data could not be loaded:", result.reason);
		}
	}
	if (installed_mod.value.length > 0) {
		try {
			await retrieve_mod_metadata();
		} catch (error) {
			console.warn("Mod metadata could not be retrieved:", error);
		}
	}
}

export async function save_config() {
	await invoke("write_config", { config: config.value });
	await refresh_config();
}

export async function reset_config() {
	config.value = await invoke("get_default_config").then((data) =>
		Config.fromJSON(data),
	);
	server_views.value = [];
	current_target.value = null;
}

export async function list_installed_mods() {
	installed_mod.value = await invoke("list_installed_mods", {
		target: targetArg(),
	});
}

export async function download_mods(mods: number[]) {
	await invoke("download_mods", { mods });
}

export async function cancel_download() {
	await invoke("cancel_download");
}

export async function list_mod_lists() {
	mod_lists.value = await invoke("list_mod_lists", { target: targetArg() });
}

export async function get_build_info(): Promise<BuildInfo> {
	return await invoke("get_build_info").then((data) =>
		BuildInfo.fromJSON(data),
	);
}

export async function list_enabled_mods() {
	enabled_mods.value = await invoke("list_enabled_mods", {
		target: targetArg(),
	});
}

// Retrieve metadata for installed mods.
export async function retrieve_mod_metadata() {
	await refresh_config();

	const retried = await invoke<BarotraumaMod[]>("retrieve_mod_metadata", {
		mods: installed_mod.value,
		batchSize: config.value.metadataRetrieveBatchsize,
	});

	const enabled_mapping = new Map(
		enabled_mods.value.map((mod) => [mod.steamWorkshopId, mod]),
	);

	const installed_mapping = new Map(
		installed_mod.value.map((mod) => [mod.steamWorkshopId, mod]),
	);

	retried.forEach((mod) => {
		const enabledMod = enabled_mapping.get(mod.steamWorkshopId);
		const installedMod = installed_mapping.get(mod.steamWorkshopId);
		if (enabledMod !== undefined) {
			Object.assign(enabledMod, mod);
		}
		if (installedMod !== undefined) {
			Object.assign(installedMod, mod);
		}
	});
}

export async function is_barotrauma_mod(
	item: number | WorkshopItem,
): Promise<boolean> {
	if (typeof item === "number") {
		return await invoke("is_barotrauma_mod", { itemId: item });
	}
	return item.consumerAppId === BAROTRAUMA_GAME_ID;
}

export async function install_mods(
	modIds: number[],
	options?: { strategy?: number; source?: string },
): Promise<InstallReport> {
	return await invoke("install_mods", {
		modIds,
		target: targetArg(),
		strategy: options?.strategy ?? null,
		source: options?.source ?? null,
	});
}

export async function install_client_mods(
	folders: string[],
	options?: { strategy?: number; source?: string },
): Promise<InstallReport> {
	return await invoke("install_client_mods", {
		folders,
		target: targetArg(),
		strategy: options?.strategy ?? null,
		source: options?.source ?? null,
	});
}

export async function list_client_mod_sources(): Promise<ClientSourceView> {
	return await invoke("list_client_mod_sources");
}

export async function preview_install(
	modIds: number[],
	options?: { strategy?: number; source?: string },
): Promise<InstallPreview> {
	return await invoke("preview_install", {
		modIds,
		target: targetArg(),
		strategy: options?.strategy ?? null,
		source: options?.source ?? null,
	});
}

export async function get_background_image(): Promise<string | null> {
	return await invoke("get_background_image");
}

export async function get_mod_occupation(modId: number): Promise<number> {
	return await invoke("get_mod_occupation", {
		modId,
		target: targetArg(),
	});
}

export async function get_mod_hash(modId: number): Promise<string> {
	return await invoke("get_mod_hash", { modId, target: targetArg() });
}

export async function get_mod_occupation_by_folder(
	folder: string,
): Promise<number> {
	return await invoke("get_mod_occupation_by_folder", {
		folder,
		target: targetArg(),
	});
}

export async function get_mod_hash_by_folder(folder: string): Promise<string> {
	return await invoke("get_mod_hash_by_folder", {
		folder,
		target: targetArg(),
	});
}

/** Status for a single mod in an update check. */
export interface ModUpdateStatus {
	modId: number;
	needsUpdate: boolean;
	storedHash: string | null;
	currentHash: string | null;
}

export async function check_mod_updates(
	modIds: number[],
): Promise<ModUpdateStatus[]> {
	return await invoke("check_mod_updates", { modIds, target: targetArg() });
}

export async function get_workshop_items(
	itemIds: number[],
): Promise<WorkshopItem[]> {
	return await invoke("get_workshop_items", { itemIds });
}

export async function uninstall_mods(
	modIds: number[],
): Promise<UninstallReport> {
	return await invoke("uninstall_mods", { modIds, target: targetArg() });
}

export async function uninstall_mod_folders(
	folders: string[],
): Promise<UninstallReport> {
	return await invoke("uninstall_mod_folders", {
		folders,
		target: targetArg(),
	});
}

export async function create_mod_list(profileName: string): Promise<ModList> {
	const result: ModList = await invoke("create_mod_list", {
		profileName,
		target: targetArg(),
	});
	await list_mod_lists();
	return result;
}

export async function delete_mod_list(profileName: string): Promise<void> {
	await invoke("delete_mod_list", {
		profileName,
		target: targetArg(),
	});
	await list_mod_lists();
	await refresh_config();
}

export async function apply_mod_list(profileName: string): Promise<void> {
	await invoke("apply_mod_list", {
		profileName,
		target: targetArg(),
	});
	await list_installed_mods();
	await list_enabled_mods();
	await refresh_config();
	await load_servers();
}

export async function set_active_profile(name: string): Promise<void> {
	await invoke("set_active_profile", {
		profileName: name,
		target: targetArg(),
	});
	await refresh_config();
	await load_servers();
}

export async function clear_active_profile(): Promise<void> {
	await invoke("clear_active_profile", { target: targetArg() });
	await refresh_config();
	await load_servers();
}

export async function reorder_enabled_mods(
	orderedIds: number[],
): Promise<void> {
	await invoke("reorder_enabled_mods", {
		orderedIds,
		target: targetArg(),
	});
}

export async function reorder_enabled_folders(
	folders: string[],
): Promise<void> {
	await invoke("reorder_enabled_folders", {
		folders,
		target: targetArg(),
	});
}

/** Result of comparing two mod profiles. */
export interface ProfileDiff {
	onlyInA: string[];
	onlyInB: string[];
	inBoth: string[];
}

export async function rename_profile(
	oldName: string,
	newName: string,
): Promise<ModList> {
	const result = (await invoke("rename_profile", {
		oldName,
		newName,
		target: targetArg(),
	})) as ModList;
	await list_mod_lists();
	await refresh_config();
	return result;
}

export async function compare_profiles(
	nameA: string,
	nameB: string,
): Promise<ProfileDiff> {
	return await invoke("compare_profiles", {
		nameA,
		nameB,
		target: targetArg(),
	});
}

export async function export_profile(
	profileName: string,
	exportPath: string,
): Promise<void> {
	await invoke("export_profile", {
		profileName,
		exportPath,
		target: targetArg(),
	});
}

export async function import_profile(path: string): Promise<ModList> {
	const result = (await invoke("import_profile", {
		path,
		target: targetArg(),
	})) as ModList;
	await list_mod_lists();
	return result;
}

/** A dependency declared by a mod that is not satisfied by any enabled mod. */
export interface MissingDependency {
	modName: string;
	modSteamId: number;
	dependencyName: string;
	dependencySteamId: number | null;
}

/** Result of conflict detection among enabled mods. */
export interface ConflictReport {
	missingDependencies: MissingDependency[];
}

/** Detects missing dependencies among currently enabled mods. */
export async function detect_mod_conflicts(): Promise<ConflictReport> {
	return await invoke("detect_mod_conflicts", { target: targetArg() });
}

/** Status of a single mod's workshop update check. */
export interface WorkshopUpdateStatus {
	modId: number;
	modName: string;
	hasUpdate: boolean;
	localLastModified: number | null;
	workshopLastUpdated: number | null;
}

/** Network connectivity status. */
export interface NetworkStatus {
	steamApi: boolean;
	steamcmdAvailable: boolean;
	steamcmdExecutable: string | null;
	clientConfigured: boolean;
	serverCount: number;
}

/** Checks installed mods against Steam Workshop for available updates. */
export async function check_workshop_updates(): Promise<
	WorkshopUpdateStatus[]
> {
	return await invoke("check_workshop_updates", { target: targetArg() });
}

/** Checks network connectivity to Steam services. */
export async function check_network_status(): Promise<NetworkStatus> {
	return await invoke("check_network_status");
}

/** Returns popular Barotrauma mods from the Steam Workshop. */
export async function get_popular_mods(): Promise<WorkshopItem[]> {
	return await invoke("get_popular_mods");
}

// ---------------------------------------------------------------------------
// Dedicated server management
// ---------------------------------------------------------------------------

export async function detect_server_layout(
	installDir: string,
	dataDir?: string | null,
): Promise<ServerLayout> {
	return await invoke("detect_server_layout", {
		installDir,
		dataDir: dataDir || null,
	});
}

export async function add_server(
	instance: ServerInstance,
): Promise<ServerView> {
	const view = await invoke<ServerView>("add_server", { instance });
	await refresh_config();
	await load_servers();
	return view;
}

export async function update_server(
	instance: ServerInstance,
): Promise<ServerView> {
	const view = await invoke<ServerView>("update_server", { instance });
	await refresh_config();
	await load_servers();
	return view;
}

export async function remove_server(id: string): Promise<void> {
	await invoke("remove_server", { id });
	if (current_target.value === id) {
		await set_current_target(null);
	}
	await refresh_config();
	await load_servers();
}

export async function import_client_to_server(
	serverId: string,
	profileName?: string,
	overwrite = false,
): Promise<ImportReport> {
	return await invoke("import_client_to_server", {
		serverId,
		profileName: profileName || null,
		overwrite,
	});
}

export async function list_config_backups(): Promise<string[]> {
	return await invoke("list_config_backups", { target: targetArg() });
}

export async function restore_config_backup(fileName: string): Promise<void> {
	await invoke("restore_config_backup_command", {
		fileName,
		target: targetArg(),
	});
}
