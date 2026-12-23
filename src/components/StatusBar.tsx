import { formatBytes } from "../utils";
import { Icon } from "./Icon";

interface StatusBarProps {
  message: string;
  selectedCount: number;
  selectedSize: number;
  fileCount: number;
  folderCount: number;
  archiveSize: number;
  hasPassword: boolean;
  onPasswordClick: () => void;
}

export function StatusBar({
  message,
  selectedCount,
  selectedSize,
  fileCount,
  folderCount,
  archiveSize,
  hasPassword,
  onPasswordClick,
}: StatusBarProps): JSX.Element {
  return (
    <footer className="statusbar">
      <button
        className={`lock-btn${hasPassword ? " locked" : ""}`}
        type="button"
        title={hasPassword ? "Password set — click to change" : "Set password"}
        aria-label={hasPassword ? "Password set, change password" : "Set password"}
        onClick={onPasswordClick}
      >
        <Icon name="lock" className="lock-icon" />
      </button>
      <span className="status-text" title={message} role="status">
        {message}
      </span>
      <span className="spacer" />
      {selectedCount > 0 ? (
        <span className="status-selection">
          Selected {selectedCount} ({formatBytes(selectedSize)})
        </span>
      ) : null}
      <span className="status-totals">
        {fileCount} file(s), {folderCount} folder(s)
      </span>
      <span className="status-size">{archiveSize > 0 ? formatBytes(archiveSize) : ""}</span>
    </footer>
  );
}
