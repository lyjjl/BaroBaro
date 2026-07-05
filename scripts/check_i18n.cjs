#!/usr/bin/env node
// scripts/check_i18n.cjs
// Verify that every locale file has identical top-level structure.
// Fails the build (non-zero exit) if any key is missing in any locale.

const fs = require("fs");
const path = require("path");

const LOCALES_DIR = path.join(__dirname, "..", "src", "locales");
const REFERENCE = "en.json";

function loadJson(file) {
	const raw = fs.readFileSync(path.join(LOCALES_DIR, file), "utf8");
	return JSON.parse(raw);
}

function flatKeys(obj, prefix = "") {
	const out = [];
	for (const key of Object.keys(obj)) {
		const full = prefix ? `${prefix}.${key}` : key;
		const val = obj[key];
		if (val && typeof val === "object" && !Array.isArray(val)) {
			out.push(...flatKeys(val, full));
		} else {
			out.push(full);
		}
	}
	return out;
}

function main() {
	const ref = loadJson(REFERENCE);
	const refKeys = new Set(flatKeys(ref));
	const files = fs
		.readdirSync(LOCALES_DIR)
		.filter((f) => f.endsWith(".json") && f !== REFERENCE);

	let totalMissing = 0;
	for (const file of files) {
		const data = loadJson(file);
		const keys = new Set(flatKeys(data));
		const missing = [...refKeys].filter((k) => !keys.has(k));
		const extra = [...keys].filter((k) => !refKeys.has(k));
		if (missing.length === 0 && extra.length === 0) {
			console.log(`OK  ${file} (${keys.size} keys, in sync)`);
		} else {
			totalMissing += missing.length + extra.length;
			console.error(`FAIL ${file}`);
			if (missing.length > 0) {
				console.error(`  missing (in ${REFERENCE} but not in ${file}):`);
				for (const k of missing) console.error(`    - ${k}`);
			}
			if (extra.length > 0) {
				console.error(`  extra (in ${file} but not in ${REFERENCE}):`);
				for (const k of extra) console.error(`    + ${k}`);
			}
		}
	}

	if (totalMissing > 0) {
		console.error(
			`\n${totalMissing} key mismatch(es) across locales. Build aborted.`,
		);
		process.exit(1);
	}
	console.log("\nAll locales are in sync.");
}

main();
