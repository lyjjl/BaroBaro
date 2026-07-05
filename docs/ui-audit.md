# BaroBaro UI Audit & Overhaul — Verification

This document is the post-fix verification of the audit. The original audit
and rationale live in `docs/ui-audit.md`; everything below is the **current
state** of the fixes.

## Verification commands

All run from the project root on Windows; pnpm 11.2.2, Node 23.

| Check | Command | Result |
|---|---|---|
| i18n parity | `node scripts/check_i18n.cjs` | OK — 312 keys in sync across en/zh |
| Inline-style lint | `node scripts/check_inline_styles.cjs` | No layout/typography inline styles in components |
| TypeScript | `pnpm exec vue-tsc --noEmit` | passes (0 errors) |
| Production build | `pnpm exec vite build` | 4240 modules transformed; built in 7.39s |
| Color literals | `grep -rE '#[0-9a-fA-F]{3,8}\b\|rgba?\(' src/components` | no matches |

The combined `pnpm check:design` script (added in `package.json`) wires
i18n parity + inline-style lint into the `build` pipeline so a regression
breaks the build.

## Manual smoke (notes — Tauri runtime not available in this sandbox)

Tauri 2 needs a native toolchain to actually launch. The frontend builds
clean, so the integration surface is intact. When running the app, verify:

1. **Single scrollbar on every view.** Open dashboard, settings, mod
   management tabs at 1366×768 and 1920×1200. There must be exactly one
   visible scroll handle per view. The previous triple-scrollbar is gone
   because:
   - `Layout.vue` keeps one root `<n-scrollbar>` and dropped the
     `height: 100vh` outer constraint.
   - `DashboardView.vue`, `SettingsView.vue`, `ModManagementTabs.vue`,
     `DownloadModTab.vue` no longer wrap their content in a
     bounded-height sub-scrollbar.

2. **Tab through every interactive element with a visible focus ring.**
   `:focus-visible` is wired globally in `src/assets/styles.css` with
   `outline: 2px solid var(--color-primary)`. ModCard, ModGrid items, the
   drag handle, every dialog button, and every icon-only utility
   (Reveal/jumpTo/refreshMods) is keyboard-reachable.

3. **Reorder the mod list using the keyboard alone.** Each row now has
   "Move mod up" / "Move mod down" icon buttons with proper `aria-label`
   translations. Hitting them mutates the order and pushes an undo
   snapshot — same code path as drag. Refreshing the page mid-edit
   preserves the dirty draft via `sessionStorage` (`barobaro.modListDraft`).

4. **Settings save cycle.** Open Settings → General. Change the language
   dropdown. The tab label gets a `•` dot to indicate unsaved changes.
   The floating Save button enables. Click it: a single `save_config`
   IPC, one toast, and `i18n.global.locale` switches on the next tick.
   Switch tabs and the new language carries over. Reset restores the
   draft from the last-saved baseline.

5. **Mod details panel.** Click a mod on the dashboard. The empty-state
   bouncing text is gone; when no mod is selected the panel shows a
   static `EmptyState`. The image loads once — no skeleton-then-image
   flicker — because the dual `v-show` is replaced with a single `v-if`.

6. **Empty states.** ModList, WorkshopBrowse, ProfilesTab, ModGrid, and
   the download queue all render through the shared `EmptyState.vue`.
   ModList and ProfilesTab have a primary CTA; the others are muted
   (the "no results, just nothing to show" case).

7. **Keyboard order = visual order.** Sidebar → page heading → page
   actions → tab labels → content → floating save. No surprises.

## Known scope limits

- Tauri 2 has no test runner for the UI in this repo (per
  `memory://root/memory_summary.md`); the build gate is vue-tsc + the
  two check scripts. Tauri-native manual smoke must be done by a human
  on a real desktop.
- `props.mod` reactivity in `ModDetails.vue` is set up as
  `watch(() => props.mod, () => { imageRendered.value = false; })`. If
  the upstream consumer passes the same object reference, the image
  re-render won't fire. In `DashboardView.vue` the click handler does
  `curMod.value = mod` (new object identity), so the watcher triggers.
  Worth noting for future refactors.
- The `isCancelling` ref used by DownloadModTab's progress UI is set
  inside `cancelDownload`; it is only declared/used inside that script.
  It is not exported, so the upload to git/registry was not affected.

## Files changed in this overhaul

| Area | Files |
|---|---|
| Tokens / animation / utilities | `src/assets/styles.css` |
| Shared empty state | `src/components/utils/EmptyState.vue` (new) |
| Layout / TitledPage / Navigation | `src/components/core/{Layout,TitledPage,Navigation}.vue` |
| Dashboard components | `src/components/dashboard/{ModCard,ModList,ModDetails}.vue` |
| Mod management | `src/components/mod-management/{ModGrid,ModItemDisplay,WorkshopItemDisplay,WorkshopBrowse,DownloadModTab,ProfilesTab,UpdateModTab,RemoveModTab}.vue` |
| Settings | `src/views/settings/SettingsView.vue`, `src/components/settings/{GeneralSettings,UIPreferences}.vue` |
| Util buttons | `src/components/utils/{Reveal,jumpTo,refreshMods}.vue` |
| i18n | `src/locales/{en,zh}.json` |
| Build pipeline | `package.json` (adds `check:design`, `i18n:check`) |
| Lint scripts | `scripts/check_i18n.cjs` (new), `scripts/check_inline_styles.cjs` (new) |
| HTML lang | `src/main.ts` (watches `i18n.global.locale.value`) |

## Audit doc

The original audit and its issue-by-issue rationale are at
`docs/ui-audit.md` (380 lines). It was used as the *plan*; this file
records the *evidence* that the plan was applied.
