import { describe, expect, it } from "vitest";
import { draftKey, mergeReadyRow, type Attachment, type AttachmentRow } from "./attachmentState";

const attachment: Attachment = {
  id: "stable-file-id",
  originalFilename: "Screenshot.png",
  path: "/project/assets/attachments/screenshot.png",
  reference: "assets/attachments/screenshot.png",
  mimeType: "image/png",
  sizeBytes: 201,
  mediaMetadata: {},
};
const importing = (requestId: string): AttachmentRow => ({
  requestId, name: "Screenshot.png", status: "importing",
});

describe("chat attachment drafts", () => {
  it("scopes saved drafts by project and workspace", () => {
    expect(draftKey("video", null)).toBe("");
    expect(new Set([
      draftKey("video", "one"), draftKey("script", "one"), draftKey("nle", "one"),
      draftKey("video", "two"), draftKey("studio-review", "one"),
    ]).size).toBe(5);
  });

  it("replaces the placeholder in place and coalesces duplicate imported files", () => {
    const rows = mergeReadyRow([importing("first"), importing("second")], "second", attachment);
    expect(rows[0].status).toBe("importing");
    expect(rows[1]).toMatchObject({ requestId: "second", attachment, status: "ready" });
    expect(mergeReadyRow(rows, "first", attachment)).toEqual([rows[1]]);
  });

  it("never resurrects a cancelled or removed attachment", () => {
    expect(mergeReadyRow([], "missing", attachment)).toEqual([]);
    const leaving: AttachmentRow = { ...importing("first"), status: "removing" };
    expect(mergeReadyRow([leaving], "first", attachment)).toEqual([leaving]);
  });
});
