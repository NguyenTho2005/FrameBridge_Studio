import type { SkillInfo, TaskMode } from "../types";

export type NleAutoMode = "chat" | "analyze" | "plan" | "edit" | "review" | "export";

export interface StudioIntentContext {
  previousMode?: TaskMode | null;
}

function stripPromptHeader(raw: string): string {
  let out = raw.trim();
  for (let i = 0; i < 4; i++) {
    const next = out
      .replace(/^(?:#{1,6}|>|[-*•])\s+/u, "")
      .replace(/^[*_]+/u, "")
      .replace(/^(?:task|nhiệm vụ|yêu cầu|brief|prompt|mục tiêu)\s*[*_]*\s*[:\-–—]\s*[*_]*/u, "")
      .replace(/^(?:please|hãy)\s+/u, "")
      .trimStart();
    if (next === out) break;
    out = next;
  }
  return out;
}

function isInformationalQuestion(instruction: string, head: string): boolean {
  const hasActionImperative =
    /\b(?:tạo|dựng|sửa|chỉnh|thay|đổi|thêm|xóa|render|xuất|create|make|build|edit|fix|replace|add|delete|export)\b/u.test(
      head
    ) ||
    /\b(?:chèn vào|thay bằng|đổi sang|sửa lại|chỉnh lại|xuất mp4|render draft|render final)\b/u.test(
      instruction
    );
  if (hasActionImperative) return false;
  return (
    /(?:có bao nhiêu|bao nhiêu|có những\s+[^\n.!?]{0,40}\s+nào|là gì|ở đâu|như thế nào|tại sao|vì sao|cho (?:tôi|mình) biết|\bliệt kê\b)/u.test(
      instruction
    ) ||
    /^(?:how many|what (?:is|are)|which |where (?:is|are)|why |list all |show me what )/u.test(
      head
    )
  );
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
  const firstLine =
    instruction
      .split(/\r?\n/u)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? "";
  const head = stripPromptHeader(firstLine)
    .replace(/^(?:(?:vậy|thế thì)[,\s]+)?(?:(?:tôi|mình|tớ)\s+muốn\s+)?(?:(?:bạn|anh|em)\s+)?(?:hãy\s+)?/u, "")
    .replace(/^(tạo|dựng|làm|viết)\s+(?:giúp|cho)\s+(?:tôi|mình|tớ|em|anh)\s+/u, "$1 ");
  const endsWithQuestion = /\?(?:["'”’)\]]*)$/u.test(instruction.trimEnd());

  // Destructive project deletion stays read-only so safety confirmation is required.
  if (
    /\b(delete|remove)\s+(this\s+)?(entire\s+|whole\s+)?project\b|xóa\s+(toàn bộ|hết|cả)\s+(dự án|project)/u.test(
      instruction
    )
  ) {
    return "chat";
  }

  const reviewThenEdit =
    /^(review|inspect|evaluate|xem|đọc|đánh giá|kiểm tra)(?:\s|$)/u.test(head) &&
    /(?:\s|,|\.)+(?:and|then|rồi|và)\s+(?:tự\s+)?(?:edit|fix|refine|improve|adjust|chỉnh|sửa|fix lỗi|tinh chỉnh)(?=$|[\s.,!])/u.test(instruction);

  // Explicit read-only review questions get read-only review context (no edits).
  if (
    /^(is this video|does this video look|review|critique|inspect|evaluate|xem lại|đánh giá|kiểm tra)(\s|$)/u.test(
      head
    ) &&
    !reviewThenEdit
  ) {
    return "review";
  }
  if (
    /^video (này|hiện tại) (có đẹp|ổn|tốt|thế nào|ra sao)/u.test(head)
  ) {
    return "review";
  }

  if (
    firstLine.includes("?") ||
    endsWithQuestion ||
    isInformationalQuestion(instruction, head) ||
    /(?:được không|được ko|như thế nào|là sao|hay không)$/u.test(head)
  ) {
    return "chat";
  }

  if (
    /^(plan|brainstorm|outline|lập kế hoạch|lên kế hoạch|lên ý tưởng|viết kịch bản|tạo kịch bản)(\s|$)/u.test(
      head
    )
  ) {
    return "plan";
  }

  if (
    /\b(?:without editing|(?:do not|don't)\s+(?:(?:render|export)\s+(?:or|and)\s+)?(?:edit|modify|change|write|touch|update|overwrite|delete|remove|make\s+(?:any\s+)?changes?|save|create\s+files?))\b|không (?:sửa|thay đổi|chỉnh)|(?:đừng|chưa)\s+(?:sửa|thay đổi|chỉnh)\s+(?:tệp|file|mã|code|nguồn)/u.test(
      instruction
    )
  ) {
    return "chat";
  }

  if (reviewThenEdit) return "edit";

  const prev = context?.previousMode;
  const hasActiveProduction = prev === "generate" || prev === "edit" || prev === "plan";
  const negatedAction =
    /\b(?:chưa|không|đừng|khoan)\s+(?:triển khai|làm|chạy|bắt đầu|thực hiện|sửa|chỉnh)\b|\b(?:not yet|don't|do not)\s+(?:implement|proceed|start|run|build|continue)\b/u.test(
      instruction
    );

  if (/(?:^|[\s,])(?:chưa|không|đừng|khoan)\s+(?:tạo|dựng|tiếp tục|làm|triển khai|sửa|chỉnh)(?:$|[\s.,!])/u.test(head)) return "chat";
  if (hasActiveProduction && !negatedAction && !/^(?:thêm|add) (?:quyền|api key|permission|access)/u.test(head) && /^(?:thêm|add|làm (?:đi|tiếp|luôn)|(?:hoàn thiện|hoàn thành|làm nốt|dựng tiếp|finish|complete) (?:the |this )?(?:video|phim|clip|cảnh|scenes?)|(?:đọc|kiểm tra|xem) (?:lại )?lỗi (?:và|rồi) (?:fix|sửa)|(?:fix|sửa) (?:the )?(?:lỗi|render error|export error))(?:$|[\s.,!])/u.test(head)) return "edit";
  if (/^(?:(?:làm|dựng|chạy|triển khai)\s+(?:đi|luôn|ngay)[,\s]+)?(?:tạo|dựng|làm|viết|create|make|build)\s+(?:đủ\s+|all\s+|those\s+)?\d+\s+(?:cảnh|phân cảnh|shots?|scenes?)(?:$|[\s.,:;])/u.test(head)) return hasActiveProduction ? "edit" : "generate";

  // Resume / continue inherits the prior session's capability scope.
  if (
    /^(?:(?:ok|oke|okay|ừ|ừm|vâng|được|ổn rồi|ổn|rồi|yes|sure|alright)[,\s.!]*)?(?:cứ\s+)?(?:tiếp|tiếp tục|làm tiếp|chạy tiếp|continue|resume|proceed|go ahead|keep going|carry on)(?:\s+(?:đi|nhé|nha|nào|luôn|ngay|bạn|phiên|task|session)){0,2}$/u.test(
      head
    )
  ) {
    if (hasActiveProduction && !negatedAction) return prev === "plan" ? "edit" : prev;
    return "chat";
  }

  // A planning response may ask for confirmation before making the first edit.
  // Keep bare acknowledgements and discussion of a plan read-only.
  if (
    (/^(?:tiếp tục|làm tiếp) (?:trên )?dự án (?:hiện tại|này)(?:[,. ]|$)/u.test(head) &&
      /(?:[.,]\s*|\s+(?:và|rồi)\s+)(?:xuất mp4|render (?:draft|final)|dùng công cụ framebridge_render_video)(?:[,. ]|$)/u.test(instruction) &&
      !/(?:không|chưa|đừng) (?:xuất|render|dùng công cụ)/u.test(instruction)) ||
    /^(?:tiếp tục|làm tiếp|continue|resume) (?:the |this )?(?:video|clip|composition)(?:[\s.,]|$)/u.test(head) ||
    /^xác nhận kế hoạch[^.!?\n]*[.,!]\s*triển khai ngay(?:[\s.,!]|$)/u.test(head) ||
    /^(?:triển khai (?:ngay )?kế hoạch video|implement (?:the )?video plan)(?:[\s.,!]|$)/u.test(head) ||
    (context?.previousMode === "plan" && /^(?:triển khai ngay|implement now)$/u.test(head))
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

  // Generation / creation imperatives (including markdown-headed and skill-directed creation).
  if (
    /^(?:(?:làm|dựng|chạy|triển khai)\s+(?:đi|luôn|ngay)[,\s]+)?(tạo|dựng|làm|viết|create|make|build)\s+(?:a |an |một |1 )?(?:(?:\d+(?:\.\d+)?[- ]?(?:s|sec|seconds?|giây|minutes?|phút)|\d+x\d+|\d+p|4k|\d+\s?fps|\d+:\d+|vertical|horizontal|portrait|landscape|dọc|ngang|short|đặc biệt|special|mới|new|hyperframes|raea|remotion|trên\s+(?:raea|hyperframes|remotion))\s+){0,8}(?:video|clip|phim|hoạt hình|tập(?:\s+đặc\s+biệt)?|short|composition|episode|animation|cảnh)(?=$|[\s.,:;—–\-])/u.test(
      head
    ) ||
    /^(sử dụng|dùng|use)\s+.+\s+(để\s+(tạo|làm|dựng)|to\s+(make|create|build))\s+(?:a |an |một |1 )?(?:video|clip|phim|tập(?:\s+đặc\s+biệt)?|short|composition)(?=$|[\s.,:;—–\-])/u.test(
      head
    )
  ) {
    return hasActiveProduction && /(?:hoàn chỉnh|này|đó|hiện tại|đang làm)(?:$|[\s.,!])/u.test(head)
      ? "edit" : "generate";
  }

  // Editing, media insertion, voice, subtitles, and autonomous self-refinement.
  if (
    /^(tự\s+đánh\s+giá\s+và\s+(chỉnh|sửa|tinh chỉnh)|tự\s+chỉnh|tự\s+tinh\s+chỉnh)/u.test(
      head
    ) ||
    (/^(thêm|tìm|sửa|chỉnh|chỉnh sửa|đổi|thay đổi|thay|đồng bộ|tạo voice|tạo giọng|làm đẹp hơn|tinh chỉnh|cải thiện|add|find|change|edit|refine|improve|sync|update|insert|replace)\s+/u.test(
      head + " "
    ) &&
      !/\b(example|sample prompt)\b/u.test(instruction) &&
      /video|hình ảnh|ảnh|voice|giọng đọc|lồng tiếng|lời thoại|phụ đề|karaoke|motion|tiêu đề|nội dung|cảnh|chuyển động|đẹp hơn|composition|title|image|scene|subtitle|animation|narration|audio/u.test(
        instruction
      ))
  ) {
    return "edit";
  }

  // Natural confirmation & direction follow-ups stay in production mode when a session is already active.
  if (
    hasActiveProduction &&
    !negatedAction &&
    (/^(?:(?:ok|oke|okay|ừ|ừm|vâng|được|ổn rồi|ổn|rồi|đồng ý|chốt|tốt|ngon|yes|sure|alright|yep|sounds good|looks good)[,\s.!]*)+(?:(?:cứ|hãy|thì|vậy)\s+)*(?:triển khai|làm|chạy|bắt đầu|tiếp|tiếp tục|dựng|tạo|viết|thực hiện|dùng|chọn|sửa|chỉnh|bỏ|thêm|đổi|thay|build|implement|proceed|start|run|execute|do it|go ahead|use|pick|follow|fix|update|keep)(?=$|[\s.,!:])/u.test(
      head
    ) ||
      /^(?:cứ\s+)?(?:triển khai|làm đi|làm luôn|làm ngay|chạy đi|chạy luôn|bắt đầu đi|bắt đầu luôn|tiếp đi|tiếp luôn|dùng\s+\S+|chọn\s+(?:phương án|cách|option|mục)|làm theo\s+|theo phương án|go ahead|proceed|start building|build it|do it)(?=$|[\s.,!:])/u.test(
        head
      ))
  ) {
    return "edit";
  }

  return "chat";
}

export function inferSessionPreviousMode(userPrompts: string[]): TaskMode | null {
  let prev: TaskMode | null = null;
  let lastProduction: TaskMode | null = null;
  for (const prompt of userPrompts) {
    const m = studioIntent(prompt, { previousMode: prev });
    const normalized: TaskMode = m === "final" ? "render" : m;
    if (normalized === "generate" || normalized === "edit" || normalized === "plan") {
      lastProduction = normalized;
      prev = normalized;
    } else {
      prev = lastProduction;
    }
  }
  return lastProduction;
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
