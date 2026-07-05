#!/usr/bin/env node
// scripts/check_inline_styles.cjs
// Fails the build if any SFC has a layout/typography inline style
// (margin/padding/gap/font-size/color/background) instead of a token or class.
// Dynamic values (e.g. :style="...") are allowed.

const fs = require("fs");
const path = require("path");

const ROOT = path.join(__dirname, "..", "src", "components");
const BANNED = [
	/margin\s*:/,
	/padding\s*:/,
	/^\s*gap\s*:/,
	/font-size\s*:/,
	/^\s*color\s*:/,
	/background\s*:/,
];

const failures = [];

function walk(dir) {
	for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) {
			walk(full);
			continue;
		}
		if (!entry.name.endsWith(".vue")) continue;
		const src = fs.readFileSync(full, "utf8");
		const lines = src.split(/\r?\n/);
		lines.forEach((line, i) => {
			// Only flag static `style="..."` attributes (not :style="...").
			if (/(?<!:)\sstyle\s*=\s*"/.test(line)) {
				for (const re of BANNED) {
					if (re.test(line)) {
						failures.push(
							`${full}:${i + 1}: ${line.trim()}`,
						);
						break;
					}
				}
			}
		});
	}
}

walk(ROOT);

if (failures.length > 0) {
	console.error(`Inline style violations (${failures.length}):`);
	for (const f of failures) console.error(`  ${f}`);
	process.exit(1);
}
console.log("No layout/typography inline styles in components.");
