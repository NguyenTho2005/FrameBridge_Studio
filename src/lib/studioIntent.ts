import type { SkillInfo, TaskMode } from "../types";

export type NleAutoMode = "chat" | "analyze" | "plan" | "edit" | "review" | "export";

export interface StudioIntentContext {
  previousMode?: TaskMode | null;
}

// Pure deterministic routing for the unified autonomous composer.
// Only explicit production imperatives may select a write-capable mode.
export function studioIntent(
  prompt: string,
  context?: StudioIntentContext
): TaskMode | "final" {
  const text = prompt
    .normalize("NFC")
    .trim()
    .toLowerCase()
    .replace(/[.!]+$/, "")
    .replace(/^(please|hãy)\s+/u, "");

  // Keep the original prompt (and its restrictions) intact for the adapter.
  const instruction = text
    .replace(/https?:\/\/[^\s?]+\?(?=[^\s?=]+=)/gu, "")
    .replace(/\bdo not (?:try|use) other urls(?=$|[.!])/gu, "");

  // Destructive project deletion stays read-only so safety confirmation is required.
  if (
    /\b(delete|remove)\s+(this\s+)?(entire\s+|whole\s+)?project\b|xóa\s+(toàn bộ|hết|cả)\s+(dự án|project)/u.test(
      instruction
    )
  ) {
    return "chat";
  }

  // Explicit read-only review questions get read-only review context (no edits).
  if (
    /^(is this video|does this video look|review|critique|inspect|evaluate|xem lại|đánh giá|kiểm tra)(\s|$)/u.test(
      instruction
    ) &&
    !/\b(and|rồi|và)\s+(edit|fix|refine|improve|adjust|chỉnh|sửa|tinh chỉnh)\b/u.test(
      instruction
    ) &&
    !/^tự\s+đánh\s+giá\s+và\s+(chỉnh|sửa|tinh chỉnh)/u.test(instruction)
  ) {
    return "review";
  }
  if (
    /^video (này|hiện tại) (có đẹp|ổn|tốt|thế nào|ra sao)/u.test(instruction)
  ) {
    return "review";
  }

  if (
    instruction.includes("?") ||
    /\b(?:without editing|(?:do not|don't)\s+(?:edit|modify|change|write|touch|update|overwrite|delete|remove|render|export|make\s+(?:any\s+)?changes?|save|create\s+files?))\b|không (?:sửa|thay đổi|chỉnh)/u.test(
      instruction
    )
  ) {
    return "chat";
  }

  // Resume / continue inherits the prior session's capability scope.
  if (/^(tiếp tục|làm tiếp|continue|resume)(\s+(đi|nhé|phiên|task|session))?$/u.test(text)) {
    const prev = context?.previousMode;
    if (prev && prev !== "chat" && prev !== "render") return prev;
    return "chat";
  }

  if (
    /^(plan|brainstorm|outline|lập kế hoạch|lên kế hoạch|lên ý tưởng|viết kịch bản|tạo kịch bản)(\s|$)/u.test(
      text
    )
  ) {
    return "plan";
  }

  // A planning response may ask for confirmation before making the first edit.
  // Keep bare acknowledgements and discussion of a plan read-only.
  if (
    (/^(?:tiếp tục|làm tiếp) (?:trên )?dự án (?:hiện tại|này)(?:[,. ]|$)/u.test(text) &&
      /(?:[.,]\s*|\s+(?:và|rồi)\s+)(?:xuất mp4|render (?:draft|final)|dùng công cụ framebridge_render_video)(?:[,. ]|$)/u.test(text) &&
      !/(?:không|chưa|đừng) (?:xuất|render|dùng công cụ)/u.test(text)) ||
    /^(?:tiếp tục|làm tiếp|continue|resume) (?:the |this )?(?:video|clip|composition)(?:[\s.,]|$)/u.test(text) ||
    /^xác nhận kế hoạch[^.!?\n]*[.,!]\s*triển khai ngay(?:[\s.,!]|$)/u.test(text) ||
    /^(?:triển khai (?:ngay )?kế hoạch video|implement (?:the )?video plan)(?:[\s.,!]|$)/u.test(text) ||
    (context?.previousMode === "plan" && /^(?:triển khai ngay|implement now)$/u.test(text))
  ) {
    return "edit";
  }

  // Standalone draft/final render triggers (only when NOT combined with generate/edit clauses).
  if (
    /^(render draft|render bản nháp|kết xuất bản nháp|xuất bản nháp)$/u.test(
      text
    )
  ) {
    return "render";
  }
  if (
    /^(xuất|export|render|kết xuất)\s+(video|mp4|final|video mp4|video mp4 1080p|mp4 1080p|bản cuối|bản hoàn chỉnh)(\s+1080p)?$/u.test(
      text
    )
  ) {
    return "final";
  }

  // Generation / creation imperatives (including skill-directed creation).
  if (
    /^(tạo|dựng|làm|create|make|build)\s+(a |an |một )?(?:(?:\d+(?:\.\d+)?[- ]?(?:s|sec|seconds?|giây|minutes?|phút)|\d+x\d+|\d+p|4k|\d+\s?fps|\d+:\d+|vertical|horizontal|portrait|landscape|short|hyperframes|raea|remotion)\s+){0,6}(video|clip|phim|hoạt hình)(\s|$)/u.test(
      text
    ) ||
    /^(sử dụng|dùng|use)\s+.+\s+(để\s+(tạo|làm|dựng)|to\s+(make|create|build))\s+(a |an |một )?(video|clip|phim)/u.test(
      text
    )
  ) {
    return "generate";
  }

  // Editing, media insertion, voice, subtitles, and autonomous self-refinement.
  if (
    /^(tự\s+đánh\s+giá\s+và\s+(chỉnh|sửa|tinh chỉnh)|tự\s+chỉnh|tự\s+tinh\s+chỉnh)/u.test(
      text
    ) ||
    (/^(thêm|tìm|sửa|chỉnh|chỉnh sửa|đổi|thay đổi|đồng bộ|tạo voice|tạo giọng|làm đẹp hơn|tinh chỉnh|cải thiện|add|find|change|edit|refine|improve|sync|update|insert|replace)\s+/u.test(
      text + " "
    ) &&
      !/\b(example|sample prompt)\b/u.test(text) &&
      /video|hình ảnh|ảnh|voice|giọng đọc|lồng tiếng|lời thoại|phụ đề|karaoke|motion|tiêu đề|nội dung|cảnh|chuyển động|đẹp hơn|composition|title|image|scene|subtitle|animation|narration|audio/u.test(
        text
      ))
  ) {
    return "edit";
  }

  return "chat";
}

export function nleAutoIntent(prompt: string): NleAutoMode {
  const text = prompt
    .normalize("NFC")
    .trim()
    .toLowerCase()
    .replace(/[.!]+$/, "")
    .replace(/^(please|hãy)\s+/u, "");
  if (!text) return "chat";
  if (
    /^(xin chào|chào|chào bạn|hi|hello|hey|alo|cảm ơn|thanks)(\s|$)/u.test(text) ||
    text.includes("?") && !/(video|clip|timeline|audio|subtitle|phụ đề|cảnh)/u.test(text)
  ) {
    return "chat";
  }
  if (/^(analyze|phân tích|inspect|kiểm tra)(\s|$)/u.test(text)) return "analyze";
  if (/^(review|đánh giá|xem lại|critique)(\s|$)/u.test(text)) return "review";
  if (/^(plan|lập kế hoạch|lên kế hoạch|outline)(\s|$)/u.test(text)) return "plan";
  if (/^(export|xuất|render|kết xuất)(\s|$)/u.test(text)) return "export";
  if (
    /\b(do not|don't|without editing)\b|không (sửa|thay đổi|chỉnh)/u.test(text)
  ) {
    return "chat";
  }
  if (text.includes("?")) return "analyze";
  return "edit";
}

export function studioSkills(
  selected: string[],
  catalog: Pick<
    SkillInfo,
    "id" | "name" | "available" | "disabled" | "supportedEngines" | "isMechPixel"
  >[],
  engine: string,
  prompt: string
) {
  const ids = new Set<string>();
  const lowerEngine = engine.toLowerCase();
  for (const id of selected) {
    const match = catalog.find(
      (s) => s.id === id || s.name.toLowerCase() === id.toLowerCase()
    );
    if (
      match &&
      match.available &&
      !match.disabled &&
      (!match.supportedEngines.length ||
        match.supportedEngines.some((e) => e.toLowerCase() === lowerEngine))
    ) {
      ids.add(match.id);
    } else if (!match) {
      // Preserve explicit IDs not yet in catalog so backend can report missing honestly.
      ids.add(id);
    }
  }
  for (const skill of catalog) {
    if (
      !skill.available ||
      skill.disabled ||
      (skill.supportedEngines.length &&
        !skill.supportedEngines.some((e) => e.toLowerCase() === lowerEngine))
    ) {
      continue;
    }
    if (
      skill.name.toLowerCase() === lowerEngine ||
      (lowerEngine === "remotion" && skill.name.toLowerCase() === "remotion-best-practices") ||
      (skill.isMechPixel && /mech[ -]?pixel/i.test(prompt))
    ) {
      ids.add(skill.id);
    }
  }
  return [...ids];
}
