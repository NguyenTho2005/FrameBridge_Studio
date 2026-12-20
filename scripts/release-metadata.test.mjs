import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (relative) => readFileSync(resolve(root, relative), "utf8");

describe("release metadata", () => {
  test("reports version 1.1.0 and preserves the application identity", () => {
    const packageJson = JSON.parse(read("package.json"));
    const tauriConfig = JSON.parse(read("src-tauri/tauri.conf.json"));
    const cargoToml = read("src-tauri/Cargo.toml");
    const cargoLock = read("src-tauri/Cargo.lock");
    const metainfo = read("src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml");

    expect(packageJson.version).toBe("1.1.0");
    expect(tauriConfig.version).toBe(packageJson.version);
    expect(cargoToml).toMatch(new RegExp(`^version = "${packageJson.version}"$`, "m"));
    expect(cargoLock).toMatch(
      new RegExp(`name = "framebridge-rust-studio"\\nversion = "${packageJson.version}"`)
    );
    expect(tauriConfig.identifier).toBe("io.framebridge.ruststudio");
    expect(tauriConfig.mainBinaryName).toBe("framebridge-rust-studio");

    expect(metainfo).toContain('<release version="1.1.0" date="2026-12-20"/>');
    expect(metainfo).toContain('<release version="1.0.0" date="2026-12-19"/>');
    expect(metainfo).toContain("<id>io.framebridge.ruststudio</id>");
    expect(metainfo).toContain("<binary>framebridge-rust-studio</binary>");
  });
});
