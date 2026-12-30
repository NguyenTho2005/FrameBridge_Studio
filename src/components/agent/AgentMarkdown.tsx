import React from "react";

function inline(text: string) {
  return text.split(/(`[^`\n]+`|\*\*[^*\n]+\*\*|\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))/g).map((part, index) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return <code key={index}>{part.slice(1, -1)}</code>;
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return <strong key={index}>{part.slice(2, -2)}</strong>;
    }
    const link = /^\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)$/.exec(part);
    // Render remote links as text to keep replies inside the desktop WebView.
    return link ? <span key={index}>{link[1]} ({link[2]})</span> : part;
  });
}

export const AgentMarkdown = React.memo(function AgentMarkdown({ text }: { text: string }) {
  const blocks = text.split(/(```[^\n]*\n[\s\S]*?(?:```|$))/g);
  return <div className="agent-reply">{blocks.map((block, index) => {
    if (!block.trim()) return null;
    if (block.startsWith("```")) {
      return <pre key={index}><code>{block.slice(block.indexOf("\n") + 1).replace(/```$/, "")}</code></pre>;
    }
    return <React.Fragment key={index}>{block.trim().split(/\n[ \t]*\n/).map((paragraph, part) => {
      const lines = paragraph.split("\n");
      if (lines.every((line) => /^\s*[-*] /.test(line))) {
        return <ul key={part}>{lines.map((line, item) => <li key={item}>{inline(line.replace(/^\s*[-*] /, ""))}</li>)}</ul>;
      }
      if (lines.every((line) => /^\s*\d+\. /.test(line))) {
        return <ol key={part}>{lines.map((line, item) => <li key={item}>{inline(line.replace(/^\s*\d+\. /, ""))}</li>)}</ol>;
      }
      return <p key={part}>{lines.map((line, row) => <React.Fragment key={row}>
        {row > 0 && <br />}{/^#{1,6} /.test(line) ? <strong>{inline(line.replace(/^#{1,6} /, ""))}</strong> : inline(line)}
      </React.Fragment>)}</p>;
    })}</React.Fragment>;
  })}</div>;
});
