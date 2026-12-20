#!/usr/bin/env node
/**
 * Safe, zero-dependency cleanup utility for FrameBridge Studio Rust Edition.
 *
 * Modes:
 *   cache  - Remove reproducible debug artifacts, release build intermediates
 *            (build/, rlib), incremental caches, packaging staging, downloaded
 *            .sysroot .deb archives, and Vite caches. Keeps the compiled release
 *            binary, dist/, dist-packages/, node_modules/, and .sysroot/usr/.
 *   build  - Remove src-tauri/target/, dist/, .sysroot/debs/, and Vite caches.
 *            Keeps source code, lockfiles, node_modules/, .sysroot/usr/, docs/, and
 *            authoritative dist-packages/ (AppImage, DEB, RPM, SHA256SUMS).
 *   all    - Everything in `build` plus node_modules/ and .sysroot/ (requires --yes or
 *            interactive confirmation). Still preserves source code, lockfiles, docs/,
 *            and dist-packages/.
 *
 * Flags:
 *   --dry-run   Report every candidate path and exact reclaimable bytes without deleting.
 *   --yes       Confirm `all` mode non-interactively.
 */

import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, "..");

const PROTECTED_PREFIXES = [
  "src",
  "src-tauri/src",
  "src-tauri/tests",
  "src-tauri/icons",
  "src-tauri/packaging",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
  "package.json",
  "pnpm-lock.yaml",
  "dist-packages",
  "docs",
  "design-system",
  "scripts",
];

const MODE_TARGETS = {
  cache: [
    "src-tauri/target/debug",
    "src-tauri/target/release/incremental",
    "src-tauri/target/release/bundle",
    "src-tauri/target/release/build",
    "src-tauri/target/release/examples",
    "src-tauri/target/release/libframebridge_rust_studio_lib.rlib",
    "src-tauri/target/tmp",
    ".sysroot/debs",
    "node_modules/.vite",
    "node_modules/.cache",
  ],
  build: [
    "src-tauri/target",
    "dist",
    ".sysroot/debs",
    "node_modules/.vite",
    "node_modules/.cache",
  ],
  all: [
    "src-tauri/target",
    "dist",
    ".sysroot",
    "node_modules",
  ],
};

function formatBytes(bytes) {
  if (bytes === 0) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx === 0 ? 0 : 2)} ${units[idx]}`;
}

function isProtected(relPath) {
  const norm = relPath.split(path.sep).join("/");
  return PROTECTED_PREFIXES.some(
    (p) => norm === p || norm.startsWith(`${p}/`)
  );
}

function getPathSize(targetPath) {
  let stat;
  try {
    stat = fs.lstatSync(targetPath);
  } catch {
    return 0;
  }
  if (stat.isSymbolicLink() || !stat.isDirectory()) {
    return stat.size;
  }
  let total = 0;
  let entries;
  try {
    entries = fs.readdirSync(targetPath);
  } catch {
    return 0;
  }
  for (const name of entries) {
    total += getPathSize(path.join(targetPath, name));
  }
  return total;
}

function confirmInteractive(promptText) {
  return new Promise((resolve) => {
    if (!process.stdin.isTTY) {
      resolve(false);
      return;
    }
    const rl = readline.createInterface({
      input: process.stdin,
      output: process.stdout,
    });
    rl.question(promptText, (answer) => {
      rl.close();
      resolve(answer.trim().toLowerCase() === "y" || answer.trim().toLowerCase() === "yes");
    });
  });
}

function assertSafeTarget(rel) {
  const resolved = path.resolve(ROOT_DIR, rel);
  if (!resolved.startsWith(`${ROOT_DIR}${path.sep}`)) {
    throw new Error(`Refusing to touch path outside repository root: ${rel}`);
  }
  if (isProtected(rel)) {
    throw new Error(`Refusing to touch protected path: ${rel}`);
  }
  let parent = path.dirname(resolved);
  while (parent !== ROOT_DIR) {
    try {
      if (fs.lstatSync(parent).isSymbolicLink()) {
        throw new Error(`Refusing to traverse build directory symlink: ${path.relative(ROOT_DIR, parent)}`);
      }
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
    parent = path.dirname(parent);
  }
  return resolved;
}

async function main() {
  const args = process.argv.slice(2);
  const mode = args.find((a) => !a.startsWith("-")) ?? "";
  const dryRun = args.includes("--dry-run");
  const yes = args.includes("--yes");

  if (!Object.prototype.hasOwnProperty.call(MODE_TARGETS, mode)) {
    console.error("Usage: node scripts/clean.mjs <cache|build|all> [--dry-run] [--yes]");
    process.exit(1);
  }

  const candidates = [];
  let totalBytes = 0;

  for (const rel of MODE_TARGETS[mode]) {
    const abs = assertSafeTarget(rel);
    if (!fs.existsSync(abs)) continue;
    const size = getPathSize(abs);
    candidates.push({ rel, abs, size });
    totalBytes += size;
  }

  if (candidates.length === 0) {
    console.log(`[clean:${mode}] Nothing to remove (already clean).`);
    return;
  }

  console.log(
    `[clean:${mode}] ${dryRun ? "DRY RUN — would remove" : "Targets to remove"}:`
  );
  for (const item of candidates) {
    console.log(`  - ${item.rel} (${formatBytes(item.size)} / ${item.size} B)`);
  }
  console.log(
    `[clean:${mode}] Total ${dryRun ? "reclaimable" : "size"}: ${formatBytes(totalBytes)} (${totalBytes} B)`
  );
  console.log(
    "[clean] Preserved: src/, src-tauri/src/, Cargo.lock, pnpm-lock.yaml, docs/, dist-packages/"
  );

  if (dryRun) return;

  if (mode === "all" && !yes) {
    const ok = await confirmInteractive(
      "Proceed with deleting node_modules/ and .sysroot/ (requires `pnpm install` + sysroot setup to rebuild)? [y/N] "
    );
    if (!ok) {
      console.log(
        "[clean:all] Aborted safely. Re-run interactively or pass --yes to confirm."
      );
      process.exit(1);
    }
  }

  let removedBytes = 0;
  for (const item of candidates) {
    fs.rmSync(assertSafeTarget(item.rel), { recursive: true, force: true });
    removedBytes += item.size;
    console.log(`  removed: ${item.rel}`);
  }
  console.log(
    `[clean:${mode}] Done. Freed approximately ${formatBytes(removedBytes)} (${removedBytes} B).`
  );
}

main().catch((err) => {
  console.error("[clean] Error:", err.message);
  process.exit(1);
});
