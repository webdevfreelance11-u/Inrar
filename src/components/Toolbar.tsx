import type { AppAction } from "../types";
import { Icon, type IconName } from "./Icon";

interface ToolbarProps {
  hasArchive: boolean;
  hasSelection: boolean;
  hasSingleFile: boolean;
  onAction: (action: AppAction) => void;
}

interface ToolDefinition {
  label: string;
  icon: IconName;
  action: AppAction;
  enabled: boolean;
  separatorBefore?: boolean;
}

export function Toolbar({ hasArchive, hasSelection, hasSingleFile, onAction }: ToolbarProps): JSX.Element {
  const tools: ToolDefinition[] = [
    { label: "Add", icon: "add", action: "add", enabled: true },
    { label: "Extract To", icon: "extract", action: "extract", enabled: hasArchive },
    { label: "Test", icon: "test", action: "test", enabled: hasArchive },
    { label: "View", icon: "view", action: "view", enabled: hasSingleFile },
    { label: "Delete", icon: "delete", action: "delete", enabled: hasSelection },
    { label: "Find", icon: "find", action: "find", enabled: hasArchive },
    { label: "Wizard", icon: "wizard", action: "wizard", enabled: true },
    { label: "Info", icon: "info", action: "properties", enabled: hasArchive },
    { label: "VirusScan", icon: "virus", action: "virus", enabled: hasArchive, separatorBefore: true },
    { label: "Comment", icon: "comment", action: "comment", enabled: hasArchive },
    { label: "SFX", icon: "sfx", action: "sfx", enabled: hasArchive },
  ];

  return (
    <div className="toolbar" role="toolbar" aria-label="Archive tools">
      {tools.map((tool) => (
        <span className="tool-slot" key={tool.label}>
          {tool.separatorBefore ? <span className="tool-separator" aria-hidden="true" /> : null}
          <button
            className="tool-btn"
            type="button"
            data-action={tool.action}
            title={tool.label}
            aria-label={tool.label}
            disabled={!tool.enabled}
            onClick={() => onAction(tool.action)}
          >
            <Icon name={tool.icon} className="tool-icon" />
            <span className="tool-label">{tool.label}</span>
          </button>
        </span>
      ))}
    </div>
  );
}
