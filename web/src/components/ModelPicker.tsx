import React, { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, ChevronLeft, ChevronRight, Loader2, RefreshCw, Search } from "lucide-react";
import { AgentKind, EngineOptions, OptionChoice, OptionList } from "../api/client";
import { chosenMainModel, currentChoice, mainModels, shortModelName } from "./engineOptions";
import { Popover } from "./Popover";

export interface EngineItem {
  kind: AgentKind;
  label: string;
  desc: string;
  ready: boolean;
}

interface PickerProps {
  options: EngineOptions | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChoose: (option: string, value: string) => void;
}

interface ModelPickerProps extends PickerProps {
  engineName: string;
  loading: boolean;
  /** Set while the chat has not started, when the agent can still be changed. */
  engines?: { items: EngineItem[]; current: AgentKind; onSelect: (kind: AgentKind) => void };
  /** Agents only accept models from their own list. */
  allowCustomModel: boolean;
  onRefresh: () => void;
}

const Row: React.FC<{
  name: string;
  description?: string;
  selected?: boolean;
  /** Opens another page that shows `value` now. */
  value?: string;
  opens?: boolean;
  onClick: () => void;
}> = ({ name, description, selected, value, opens, onClick }) => (
  <button
    type="button"
    className={`menu-row ${selected ? "selected" : ""}`}
    aria-current={selected || undefined}
    onClick={onClick}
  >
    <span className="menu-row-text">
      <span className="menu-row-name">{name}</span>
      {description && <span className="menu-row-desc">{description}</span>}
    </span>
    {value && <span className="menu-row-value">{value}</span>}
    {opens && <ChevronRight size={16} className="menu-row-icon" />}
    {selected && <Check size={16} className="menu-row-icon" />}
  </button>
);

function choiceRow(
  list: OptionList,
  choice: OptionChoice,
  onClick: () => void,
  selected = choice.value === list.current
) {
  const { name, label, description } = choice;
  const adds = label && label !== name && !description.includes(label);
  return (
    <Row
      key={choice.value || "default"}
      name={name}
      description={[adds && label, description].filter(Boolean).join(" · ")}
      selected={selected}
      onClick={onClick}
    />
  );
}

export const ModelPicker: React.FC<ModelPickerProps> = ({
  options,
  open,
  onOpenChange,
  onChoose,
  engineName,
  loading,
  engines,
  allowCustomModel,
  onRefresh,
}) => {
  const anchor = useRef<HTMLButtonElement>(null);
  const [page, setPage] = useState("main");
  const [search, setSearch] = useState("");
  useEffect(() => {
    if (open) return;
    setPage("main");
    setSearch("");
  }, [open]);

  const close = () => onOpenChange(false);
  const model = options?.model ?? null;
  const chosenModel = currentChoice(model);
  const effort = options?.effort ?? null;
  const chosenEffort = effort?.current ? currentChoice(effort) : undefined;

  // Lists that open on their own page and lead back to the models.
  const lists = [options?.provider, effort, ...(options?.other ?? [])].filter(
    (l): l is OptionList => !!l
  );
  const openList = lists.find((l) => l.id === page);

  const heading = (title: string) => (
    <button type="button" className="menu-back" onClick={() => setPage("main")}>
      <ChevronLeft size={16} /> {title}
    </button>
  );

  const pickModel = (value: string) => {
    onChoose("model", value);
    close();
  };

  const renderMain = () => (
    <>
      {engines && (
        <Row name="Agent" value={engineName} opens onClick={() => setPage("engine")} />
      )}
      {options?.provider && (
        <Row
          name={options.provider.name}
          value={currentChoice(options.provider)?.name}
          opens
          onClick={() => setPage(options.provider!.id)}
        />
      )}
      {(engines || options?.provider) && <div className="menu-divider" />}
      {options?.notice && <p className="menu-notice">{options.notice}</p>}
      {!options && (
        <p className="menu-notice">
          {loading ? `Asking ${engineName} for its models…` : `No answer from ${engineName}.`}
        </p>
      )}
      {model &&
        mainModels(model).map((c) =>
          choiceRow(model, c, () => pickModel(c.value), c === chosenMainModel(model))
        )}
      {effort && (
        <>
          <div className="menu-divider" />
          <Row
            name="Effort"
            value={currentChoice(effort)?.name}
            opens
            onClick={() => setPage(effort.id)}
          />
        </>
      )}
      {(options?.other ?? []).map((list) => (
        <Row
          key={list.id}
          name={list.name}
          value={currentChoice(list)?.name}
          opens
          onClick={() => setPage(list.id)}
        />
      ))}
      <div className="menu-divider" />
      {model ? (
        <Row name="More models" opens onClick={() => setPage("models")} />
      ) : (
        <Row name="Try again" onClick={onRefresh} />
      )}
    </>
  );

  const renderModels = (list: OptionList) => {
    const words = search.trim().toLowerCase();
    const found = list.choices.filter((c) =>
      `${c.name} ${c.value} ${c.label} ${c.group}`.toLowerCase().includes(words)
    );
    const groups = [...new Set(found.map((c) => c.group))];
    const custom = search.trim();
    return (
      <>
        <div className="menu-head">
          {heading("Models")}
          <button
            type="button"
            className="icon-btn"
            onClick={onRefresh}
            disabled={loading}
            aria-label="Refresh models"
          >
            <RefreshCw size={15} className={loading ? "spin" : undefined} />
          </button>
        </div>
        <label className="menu-search">
          <Search size={15} />
          <input
            value={search}
            placeholder="Search models"
            onChange={(e) => setSearch(e.target.value)}
          />
        </label>
        {groups.map((group) => (
          <React.Fragment key={group || "models"}>
            {group && <div className="menu-label">{group}</div>}
            {found
              .filter((c) => c.group === group)
              .map((c) => choiceRow(list, c, () => pickModel(c.value)))}
          </React.Fragment>
        ))}
        {allowCustomModel && custom && !list.choices.some((c) => c.value === custom) && (
          <Row
            name={`Use “${custom}”`}
            description="A model id that is not in the list"
            onClick={() => pickModel(custom)}
          />
        )}
        {found.length === 0 && !allowCustomModel && <p className="menu-notice">No models found.</p>}
      </>
    );
  };

  const renderPage = () => {
    if (page === "engine" && engines) {
      return (
        <>
          {heading("Agent")}
          {engines.items.map((item) => (
            <Row
              key={item.kind}
              name={item.label}
              description={item.desc}
              selected={item.kind === engines.current}
              onClick={() => {
                engines.onSelect(item.kind);
                setPage("main");
              }}
            />
          ))}
        </>
      );
    }
    if (page === "models" && model) return renderModels(model);
    if (openList) {
      return (
        <>
          {heading(openList === effort ? "Effort" : openList.name)}
          {openList.choices.map((c) =>
            choiceRow(openList, c, () => {
              onChoose(openList === effort ? "effort" : openList.id, c.value);
              if (openList === options?.provider) setPage("main");
              else close();
            })
          )}
        </>
      );
    }
    return renderMain();
  };

  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="composer-pill"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label="Model and effort"
        onClick={() => onOpenChange(!open)}
      >
        {!options && loading && <Loader2 size={13} className="spin" />}
        <span className="truncate">{chosenModel ? shortModelName(chosenModel) : engineName}</span>
        {chosenEffort && <span className="composer-pill-extra">{chosenEffort.name}</span>}
        <ChevronDown size={13} />
      </button>
      <Popover open={open} title="Model" anchor={anchor} onClose={close}>
        {renderPage()}
      </Popover>
    </>
  );
};

export const ModePicker: React.FC<PickerProps> = ({ options, open, onOpenChange, onChoose }) => {
  const anchor = useRef<HTMLButtonElement>(null);
  const mode = options?.mode;
  if (!mode) return null;
  const name = currentChoice(mode)?.name || mode.name;
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="composer-pill"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label="Mode"
        onClick={() => onOpenChange(!open)}
      >
        <span className="truncate">{name === "Default" ? "Default mode" : name}</span>
        <ChevronDown size={13} />
      </button>
      <Popover open={open} title="Mode" anchor={anchor} onClose={() => onOpenChange(false)}>
        {mode.choices.map((c) =>
          choiceRow(mode, c, () => {
            onChoose("mode", c.value);
            onOpenChange(false);
          })
        )}
      </Popover>
    </>
  );
};
