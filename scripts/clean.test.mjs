import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, test } from "vitest";

const temporary = [];
function fixture() {
  const base = mkdtempSync(join(tmpdir(), "framebridge-clean-test-"));
  temporary.push(base);
  const root = join(base, "workspace");
  mkdirSync(join(root, "scripts"), { recursive: true });
  const script = join(root, "scripts", "clean.mjs");
  copyFileSync(new URL("./clean.mjs", import.meta.url), script);
  return { base, root, script };
}

afterEach(() => {
  for (const directory of temporary.splice(0)) rmSync(directory, { recursive: true, force: true });
});

test("cleanup never traverses a build directory symlink into an outside directory", () => {
  const { base, root, script } = fixture();
  const outside = join(base, "other-data");
  mkdirSync(join(outside, "debug"), { recursive: true });
  const data = join(outside, "debug", "keep.txt");
  writeFileSync(data, "preserved");
  mkdirSync(join(root, "src-tauri"));
  symlinkSync(outside, join(root, "src-tauri", "target"));
  const result = spawnSync(process.execPath, [script, "cache"], { encoding: "utf8" });
  expect(existsSync(data)).toBe(true);
  expect(result.status).toBe(1);
});

test("dry run preserves cache contents and staged packages", () => {
  const { root, script } = fixture();
  const cache = join(root, "src-tauri", "target", "debug");
  const packages = join(root, "dist-packages");
  mkdirSync(cache, { recursive: true });
  mkdirSync(packages);
  const artifact = join(packages, "framebridge.deb");
  writeFileSync(artifact, "release");
  const dryRun = spawnSync(process.execPath, [script, "cache", "--dry-run"], { encoding: "utf8" });
  expect(dryRun.status, String(dryRun.error ?? dryRun.stderr)).toBe(0);
  expect(existsSync(cache)).toBe(true);
  const cleanup = spawnSync(process.execPath, [script, "cache"], { encoding: "utf8" });
  expect(cleanup.status, String(cleanup.error ?? cleanup.stderr)).toBe(0);
  expect(existsSync(cache)).toBe(false);
  expect(existsSync(artifact)).toBe(true);
});
