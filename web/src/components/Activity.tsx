import React, { useState } from "react";
import { AlertCircle, ChevronDown, ChevronRight, Loader2 } from "lucide-react";
import {
  ActivityStep,
  formatToolInputPreview,
  humanizeTool,
  summarizeActivity,
  ToolStep,
} from "./chatEntries";
import { DiffLines, isDiffText, stripAnsi } from "./MarkdownBody";

const Line: React.FC<{
  title: string;
  target?: string;
  running?: boolean;
  failed?: string;
  children?: React.ReactNode;
}> = ({ title, target, running, failed, children }) => {
  const [open, setOpen] = useState(false);
  return (
    <div className="activity">
      <button
        type="button"
        className="activity-line"
        onClick={() => setOpen(!open)}
        disabled={!children}
        aria-expanded={children ? open : undefined}
      >
        {running && <Loader2 size={14} className="spin activity-icon" />}
        <span className="activity-title truncate">{title}</span>
        {target && <span className="activity-target truncate">{target}</span>}
        {failed && (
          <span className="activity-failed">
            <AlertCircle size={13} /> {failed}
          </span>
        )}
        {children && (open ? <ChevronDown size={14} /> : <ChevronRight size={14} />)}
      </button>
      {open && <div className="activity-body">{children}</div>}
    </div>
  );
};

const ToolDetails: React.FC<{ step: ToolStep }> = ({ step }) => {
  const input = formatToolInputPreview(step.args);
  const output = stripAnsi(step.output);
  return (
    <div className="tool-details">
      {input && (
        <div className="tool-section">
          <div className="tool-section-label">Input</div>
          <pre className="tool-step-pre">{input}</pre>
        </div>
      )}
      {output && (
        <div className="tool-section">
          <div className="tool-section-label">{step.isError ? "Error" : "Output"}</div>
          <pre className={`tool-step-pre ${step.isError ? "error" : ""}`}>
            {isDiffText("", output) ? <DiffLines code={output} /> : output}
          </pre>
        </div>
      )}
    </div>
  );
};

const hasDetails = (step: ToolStep) => !!step.output || Object.keys(step.args).length > 0;

const Step: React.FC<{ step: ActivityStep; live: boolean }> = ({ step, live }) => {
  if (step.kind === "thinking") {
    return (
      <Line title="Thought process">
        <pre className="thought-body">{stripAnsi(step.text)}</pre>
      </Line>
    );
  }
  const { verb, activeVerb, target } = humanizeTool(step);
  const running = live && !step.hasResult;
  return (
    <Line
      title={running ? `${activeVerb}…` : verb}
      target={target}
      running={running}
      failed={step.isError ? "Failed" : undefined}
    >
      {hasDetails(step) && <ToolDetails step={step} />}
    </Line>
  );
};

/** Everything the agent did between two messages, as one line that opens. */
export const Activity = React.memo<{ steps: ActivityStep[]; live: boolean }>(({ steps, live }) => {
  if (steps.length === 1) return <Step step={steps[0]} live={live} />;
  const { title, target, running, failed } = summarizeActivity(steps, live);
  return (
    <Line
      title={title}
      target={target}
      running={running}
      failed={failed > 0 ? `${failed} failed` : undefined}
    >
      {steps.map((step) => (
        <Step key={step.id} step={step} live={live} />
      ))}
    </Line>
  );
});
Activity.displayName = "Activity";
