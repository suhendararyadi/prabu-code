import React from "react";
import { AlertTriangle } from "lucide-react";
import { reloadHostWebApp } from "../api/client";

interface ErrorBoundaryProps {
  /** What stopped working, as the user knows it. */
  name: string;
  /** Tries again when this changes, for example after opening another chat. */
  resetKey?: unknown;
  /** For dialogs: shows the error in one, with a way to close it. */
  onClose?: () => void;
  /** A single line, for one item in a list. */
  compact?: boolean;
  children: React.ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
  stack: string;
  copied: boolean;
}

const NO_ERROR: ErrorBoundaryState = { error: null, stack: "", copied: false };

/** Keeps an error in one part of the app from blanking the whole screen. */
export class ErrorBoundary extends React.Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state = NO_ERROR;

  static getDerivedStateFromError(thrown: unknown): Partial<ErrorBoundaryState> {
    return { error: thrown instanceof Error ? thrown : new Error(String(thrown)) };
  }

  componentDidCatch(_: unknown, info: React.ErrorInfo) {
    this.setState({ stack: info.componentStack ?? "" });
  }

  componentDidUpdate(prev: ErrorBoundaryProps) {
    if (this.state.error && prev.resetKey !== this.props.resetKey) this.setState(NO_ERROR);
  }

  copyDetails = async () => {
    const { error, stack } = this.state;
    const details = [`${this.props.name}: ${error}`, error?.stack, stack].filter(Boolean).join("\n\n");
    try {
      await navigator.clipboard.writeText(details);
      this.setState({ copied: true });
    } catch {
      // The message itself is on screen.
    }
  };

  render() {
    const { name, onClose, compact, children } = this.props;
    const { error, copied } = this.state;
    if (!error) return children;
    if (compact) {
      return <div className="system-pill level-error">This {name} could not be shown.</div>;
    }

    const card = (
      <div className="crash-card" role="alert">
        <AlertTriangle size={22} />
        <h3>{name} stopped working</h3>
        <p>Your chats and files are safe. Agents that were working keep going.</p>
        <pre>{error.message || "Unknown error"}</pre>
        <div className="crash-actions">
          <button type="button" className="btn-sm btn-primary" onClick={reloadHostWebApp}>
            Reload app
          </button>
          <button
            type="button"
            className="btn-sm btn-secondary"
            onClick={onClose ?? (() => this.setState(NO_ERROR))}
          >
            {onClose ? "Close" : "Try again"}
          </button>
          <button type="button" className="btn-sm btn-secondary" onClick={this.copyDetails}>
            {copied ? "Copied" : "Copy details"}
          </button>
        </div>
      </div>
    );
    return <div className={onClose ? "modal-backdrop" : "crash-pane"}>{card}</div>;
  }
}
