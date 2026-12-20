import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { I18nProvider } from "../../i18n/I18nContext";
import { AboutDialog } from "./AboutDialog";

const info = {
  name: "FrameBridge Studio Rust Edition",
  version: "1.1.0",
  appId: "io.framebridge.ruststudio",
  executableName: "framebridge-rust-studio",
  dataDir: "/tmp/example/data",
  configDir: "/tmp/example/config",
  projectsDir: "/tmp/example/data/projects",
  dbPath: "/tmp/example/data/framebridge.db",
  benchRaf: false,
};

describe("AboutDialog", () => {
  it("renders version, identity, paths and engine status", () => {
    const html = renderToStaticMarkup(
      <I18nProvider lang="en">
        <AboutDialog
          appInfo={info}
          engines={[
            {
              id: "hyperframes",
              displayName: "HyperFrames",
              installed: true,
              cliPath: "/usr/bin/hyperframes",
              studioGuiPath: null,
              version: "0.10.54",
              notes: "",
            },
          ]}
          onClose={() => {}}
        />
      </I18nProvider>
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain("1.1.0");
    expect(html).toContain("io.framebridge.ruststudio");
    expect(html).toContain("framebridge-rust-studio");
    expect(html).toContain("/tmp/example/data");
    expect(html).toContain("HyperFrames");
    expect(html).toContain("0.10.54");
  });
});
