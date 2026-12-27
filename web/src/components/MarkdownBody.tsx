import React, { useMemo, useState } from "react";
import ReactMarkdown, { Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Check, Copy } from "lucide-react";
import { highlightCodeLine } from "../utils/syntax";

interface MarkdownBodyProps {
  text: string;
}

const ANSI_OSC_RE = /\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)/g;
const ANSI_CSI_RE = /\u001b\[[0-9;?]*[ -/]*[@-~]/g;
const ANSI_SINGLE_RE = /\u001b[@-Z\\-_]/g;

export function stripAnsi(input: string): string {
  return input
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_SINGLE_RE, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "");
}

export function normalizeStreamingMarkdown(raw: string): string {
  const cleaned = stripAnsi(raw);
  const lines = cleaned.split("\n");
  let openFence: string | null = null;
  let patched = false;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.length <= 8000) {
      const m = line.match(/^\s{0,3}(`{3,}|~{3,})/);
      if (m) {
        const marker = m[1];
        if (!openFence) {
          openFence = marker;
        } else if (
          marker[0] === openFence[0] &&
          marker.length >= openFence.length &&
          /^\s{0,3}(`{3,}|~{3,})\s*$/.test(line)
        ) {
          openFence = null;
        }
        continue;
      }
    }
    // Guard remark-gfm link parser against pathological long lines with unbalanced '['.
    if (!openFence && line.length > 2000 && line.includes("[") && !line.includes("](")) {
      lines[i] = line.replace(/\[/g, "\\[");
      patched = true;
    }
  }

  const body = patched ? lines.join("\n") : cleaned;
  return openFence ? `${body}\n${openFence}` : body;
}

export function isDiffText(lang: string, code: string): boolean {
  const low = lang.toLowerCase();
  if (low === "diff" || low === "patch") return true;
  if (!low) {
    const trimmed = code.trimStart();
    return (
      trimmed.startsWith("diff --git ") ||
      (trimmed.startsWith("--- ") && trimmed.includes("\n+++ "))
    );
  }
  return false;
}

export const DiffLines: React.FC<{ code: string }> = ({ code }) => {
  const lines = code.split("\n");
  return (
    <>
      {lines.map((line, i) => {
        let cls = "";
        if (line.startsWith("diff --git") || line.startsWith("index ") || line.startsWith("--- ") || line.startsWith("+++ ")) {
          cls = "meta";
        } else if (line.startsWith("@@")) {
          cls = "hunk";
        } else if (line.startsWith("+")) {
          cls = "add";
        } else if (line.startsWith("-")) {
          cls = "del";
        }
        return (
          <span key={i} className={`md-code-diff-line ${cls}`}>
            {line || " "}
            {"\n"}
          </span>
        );
      })}
    </>
  );
};

const HighlightedCode: React.FC<{ lang: string; code: string }> = ({ lang, code }) => {
  const lines = code.split("\n");
  if (lines.length > 300) {
    return <>{code}</>;
  }
  return (
    <>
      {lines.map((line, i) => {
        const toks = highlightCodeLine(line, lang);
        return (
          <React.Fragment key={i}>
            {toks.map((t, j) =>
              t.kind === "plain" ? (
                t.text
              ) : (
                <span key={j} className={`tok-${t.kind}`}>
                  {t.text}
                </span>
              )
            )}
            {i < lines.length - 1 ? "\n" : null}
          </React.Fragment>
        );
      })}
    </>
  );
};

const CodeBlock: React.FC<{ lang: string; code: string }> = ({ lang, code }) => {
  const [copied, setCopied] = useState(false);
  const diffMode = isDiffText(lang, code);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // clipboard denied in restricted WebView context
    }
  };

  return (
    <div className="md-code-block">
      <div className="md-code-head">
        <span className="md-code-lang mono">{lang || (diffMode ? "diff" : "text")}</span>
        <button type="button" className="md-copy-btn" onClick={handleCopy} title="Copy code">
          {copied ? <Check size={12} /> : <Copy size={12} />}
          <span>{copied ? "Copied" : "Copy"}</span>
        </button>
      </div>
      <pre className="md-code-pre">
        <code>
          {diffMode ? (
            <DiffLines code={code} />
          ) : (
            <HighlightedCode lang={lang} code={code} />
          )}
        </code>
      </pre>
    </div>
  );
};

function isSafeHttpUrl(href?: string): boolean {
  if (!href) return false;
  try {
    const u = new URL(href);
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

function extractNodeText(node: React.ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(extractNodeText).join("");
  if (React.isValidElement<{ children?: React.ReactNode }>(node)) {
    return extractNodeText(node.props.children);
  }
  return "";
}

const mdComponents: Components = {
  pre: ({ children }) => {
    const arr = React.Children.toArray(children);
    const first = arr[0];
    if (React.isValidElement<{ className?: string; children?: React.ReactNode }>(first)) {
      const cls = first.props.className || "";
      const match = cls.match(/language-([a-zA-Z0-9_+-]+)/);
      const lang = match ? match[1] : "";
      const code = extractNodeText(first.props.children).replace(/\n$/, "");
      return <CodeBlock lang={lang} code={code} />;
    }
    return <pre className="md-code-pre">{children}</pre>;
  },
  code: ({ className, children, ...props }) => (
    <code className={`md-inline-code mono ${className || ""}`.trim()} {...props}>
      {children}
    </code>
  ),
  table: ({ children }) => (
    <div className="md-table-wrap">
      <table className="md-table">{children}</table>
    </div>
  ),
  a: ({ href, children }) => {
    if (!isSafeHttpUrl(href)) {
      return <span>{children}</span>;
    }
    return (
      <a className="md-link" href={href} target="_blank" rel="noopener noreferrer">
        {children}
      </a>
    );
  },
  p: ({ children }) => <p className="md-p">{children}</p>,
  ul: ({ className, children }) => (
    <ul className={`md-list ${className || ""}`.trim()}>{children}</ul>
  ),
  ol: ({ className, children }) => (
    <ol className={`md-list ordered ${className || ""}`.trim()}>{children}</ol>
  ),
  li: ({ className, children }) => (
    <li className={className?.includes("task-list-item") ? "md-task-item" : undefined}>
      {children}
    </li>
  ),
  blockquote: ({ children }) => <blockquote className="md-blockquote">{children}</blockquote>,
  hr: () => <hr className="md-hr" />,
  input: ({ type, checked }) => {
    if (type === "checkbox") {
      return <input type="checkbox" checked={!!checked} readOnly disabled className="md-checkbox" />;
    }
    return null;
  },
};

export const MarkdownBody: React.FC<MarkdownBodyProps> = React.memo(({ text }) => {
  const normalized = useMemo(() => normalizeStreamingMarkdown(text), [text]);
  return (
    <div className="md-body">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={mdComponents}>
        {normalized}
      </ReactMarkdown>
    </div>
  );
});
MarkdownBody.displayName = "MarkdownBody";
