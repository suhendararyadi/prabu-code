import React, { useEffect, useRef, useState } from "react";
import { Check, Copy, Pencil, RotateCcw, Terminal } from "lucide-react";
import { attachmentUrl } from "../api/client";
import { splitMessage } from "./chatEntries";
import { MarkdownBody } from "./MarkdownBody";

const LONG_LINES = 12;
const LONG_TEXT = 900;

const CopyButton: React.FC<{ text: string }> = ({ text }) => {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number>();
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return; // The WebView can deny the clipboard.
    }
    setCopied(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };
  const label = copied ? "Copied" : "Copy";
  return (
    <button type="button" className="msg-action" onClick={() => void copy()} title={label} aria-label={label}>
      {copied ? <Check size={15} /> : <Copy size={15} />}
    </button>
  );
};

export const AssistantMessage = React.memo<{ text: string }>(({ text }) => (
  <div className="msg msg-assistant">
    <MarkdownBody text={text} />
    <div className="msg-actions">
      <CopyButton text={text} />
    </div>
  </div>
));
AssistantMessage.displayName = "AssistantMessage";

interface UserMessageProps {
  message: string;
  fromTerminal?: boolean;
  onEdit: () => void;
  /** Set on the last message once the agent has stopped. */
  onRetry?: () => void;
}

export const UserMessage: React.FC<UserMessageProps> = ({ message, fromTerminal, onEdit, onRetry }) => {
  const [open, setOpen] = useState(false);
  const [zoomed, setZoomed] = useState<string | null>(null);
  const { images, text } = splitMessage(message);
  const isLong = text.length > LONG_TEXT || text.split("\n").length > LONG_LINES;
  return (
    <div className="msg-user-wrap">
      {images.length > 0 && (
        <div className="msg-images">
          {images.map((path) => (
            <button
              key={path}
              type="button"
              className={path === zoomed ? "zoomed" : undefined}
              onClick={() => setZoomed(path === zoomed ? null : path)}
              aria-label={path === zoomed ? "Make image smaller" : "Make image larger"}
            >
              <img src={attachmentUrl(path)} alt="Attached" />
            </button>
          ))}
        </div>
      )}
      {text && (
        <div className="msg msg-user">
          <div className={`prewrap ${isLong && !open ? "msg-clamped" : ""}`}>{text}</div>
          {isLong && (
            <button type="button" className="msg-more" onClick={() => setOpen(!open)}>
              {open ? "Show less" : "Show more"}
            </button>
          )}
        </div>
      )}
      <div className="msg-actions">
        {fromTerminal && (
          <span className="msg-origin">
            <Terminal size={12} /> Terminal
          </span>
        )}
        {text && <CopyButton text={text} />}
        <button type="button" className="msg-action" onClick={onEdit} title="Edit and send again" aria-label="Edit and send again">
          <Pencil size={15} />
        </button>
        {onRetry && (
          <button type="button" className="msg-action" onClick={onRetry} title="Send again" aria-label="Send again">
            <RotateCcw size={15} />
          </button>
        )}
      </div>
    </div>
  );
};
