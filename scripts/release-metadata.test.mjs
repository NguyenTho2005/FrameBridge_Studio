import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (relative) => readFileSync(resolve(root, relative), "utf8");

describe("release metadata", () => {
  test("reports release version 1.9.0 and preserves application identity and prior release history", () => {
    const packageJson = JSON.parse(read("package.json"));
    const tauriConfig = JSON.parse(read("src-tauri/tauri.conf.json"));
    const cargoToml = read("src-tauri/Cargo.toml");
    const cargoLock = read("src-tauri/Cargo.lock");
    const metainfo = read("src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml");
    const desktopTemplate = read("src-tauri/packaging/io.framebridge.ruststudio.desktop");

    expect(packageJson.version).toBe("1.9.0");
    expect(metainfo).toContain('<release version="1.9.0" date="2027-01-02"/>');
    expect(metainfo).toContain('<release version="1.8.1" date="2026-12-30"/>');
    expect(metainfo).toContain('<release version="1.8.0" date="2026-12-30"/>');
    expect(metainfo).toContain('<release version="1.7.1" date="2026-12-30"/>');
    expect(metainfo).toContain('<release version="1.7.0" date="2026-12-30"/>');
    expect(metainfo).toContain('<release version="1.6.2" date="2026-12-27"/>');
    expect(metainfo).toContain('<release version="1.6.1" date="2026-12-27"/>');
    expect(metainfo).toContain('<release version="1.6.0" date="2026-12-26"/>');
    expect(metainfo).toContain('<release version="1.5.5" date="2026-12-26"/>');
    expect(metainfo).toContain('<release version="1.5.4" date="2026-12-25"/>');
    expect(metainfo).toContain('<release version="1.5.3" date="2026-12-22"/>');
    expect(metainfo).toContain('<release version="1.5.2" date="2026-12-22"/>');
    expect(metainfo).toContain('<release version="1.5.1" date="2026-12-22"/>');
    expect(metainfo).toContain('<release version="1.5.0" date="2026-12-22"/>');
    expect(metainfo).toContain('<release version="1.4.0" date="2026-12-22"/>');
    expect(metainfo).toContain('<release version="1.3.1" date="2026-12-21"/>');
    expect(tauriConfig.version).toBe(packageJson.version);
    expect(cargoToml).toMatch(new RegExp(`^version = "${packageJson.version}"$`, "m"));
    expect(cargoLock).toMatch(
      new RegExp(`name = "framebridge-rust-studio"\\nversion = "${packageJson.version}"`)
    );
    expect(tauriConfig.identifier).toBe("io.framebridge.ruststudio");
    expect(tauriConfig.mainBinaryName).toBe("framebridge-rust-studio");

    expect(metainfo).toContain('<release version="1.3.0" date="2026-12-21"/>');
    expect(metainfo).toContain('<release version="1.2.0" date="2026-12-21"/>');
    expect(metainfo).toContain('<release version="1.1.0" date="2026-12-20"/>');
    expect(metainfo).toContain('<release version="1.0.0" date="2026-12-19"/>');
    expect(metainfo).toContain("<id>io.framebridge.ruststudio</id>");
    expect(metainfo).toContain("<binary>framebridge-rust-studio</binary>");
    expect(metainfo).toContain('<launchable type="desktop-id">io.framebridge.ruststudio.desktop</launchable>');
    expect(desktopTemplate).toContain("Exec=framebridge-rust-studio %U");
    expect(desktopTemplate).toContain("Icon=framebridge-rust-studio");
    expect(desktopTemplate).toContain("StartupWMClass=framebridge-rust-studio");
  });
});
