import { useState } from "react";
import type { ReactNode } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AppAction,
  ArchiveInfo,
  CreateModalResult,
  ExtractModalResult,
  FileEntry,
  FilePreview,
  ModalState,
  ProgressPayload,
  TestReport,
  Theme,
} from "../types";
import { describeError } from "../api";
import {
  archiveName,
  formatBytes,
  formatDuration,
  formatSpeed,
  iconForName,
  parentDirectory,
} from "../utils";
import { Icon } from "./Icon";

interface ModalsProps {
  modal: ModalState | null;
  progress: ProgressPayload | null;
  archivePath: string | null;
  currentFolder: string;
  hasSelection: boolean;
  theme: Theme;
  onClose: () => void;
  onError: (message: string) => void;
  onExtractConfirm: (result: ExtractModalResult) => void;
  onCreateConfirm: (result: CreateModalResult) => void;
  onPasswordConfirm: (password: string) => void;
  onPasswordCancel: () => void;
  onPasswordClear: () => void;
  onArchivePasswordConfirm: (password: string) => void;
  onOpenExternal: () => void;
  onProgressCancel: () => void;
  onFindResultOpen: (entry: FileEntry) => void;
  onRenameConfirm: (name: string) => void;
  onAction: (action: AppAction) => void;
}

const ARCHIVE_FILTERS = [
  {
    name: "Archives",
    extensions: ["zip", "zipx", "rar", "7z", "tar", "gz", "xz", "bz2", "zst", "tgz", "txz", "tbz2", "tzst"],
  },
  { name: "All Files", extensions: ["*"] },
];

const FORMATS = ["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz", "tar.zst"] as const;
const FORMAT_EXTENSIONS: Record<string, string[]> = {
  zip: ["zip"],
  "7z": ["7z"],
  tar: ["tar"],
  "tar.gz": ["tar.gz", "tgz"],
  "tar.bz2": ["tar.bz2", "tbz2"],
  "tar.xz": ["tar.xz", "txz"],
  "tar.zst": ["tar.zst", "tzst"],
};

/** Best-effort format guess from an existing archive's file name. */
function formatFromArchive(path: string): (typeof FORMATS)[number] | null {
  const lower = path.toLowerCase();
  if (lower.endsWith(".zip") || lower.endsWith(".zipx")) return "zip";
  if (lower.endsWith(".7z")) return "7z";
  if (lower.endsWith(".tar.gz") || lower.endsWith(".tgz")) return "tar.gz";
  if (lower.endsWith(".tar.bz2") || lower.endsWith(".tbz2")) return "tar.bz2";
  if (lower.endsWith(".tar.xz") || lower.endsWith(".txz")) return "tar.xz";
  if (lower.endsWith(".tar.zst") || lower.endsWith(".tzst")) return "tar.zst";
  if (lower.endsWith(".tar")) return "tar";
  return null;
}

function DialogFrame({
  title,
  className = "",
  children,
  onClose,
}: {
  title: string;
  className?: string;
  children: ReactNode;
  onClose?: () => void;
}): JSX.Element {
  return (
    <div className={`modal ${className}`} role="dialog" aria-modal="true" aria-label={title}>
      <div className="modal-header">
        <span>{title}</span>
        {onClose ? (
          <button className="modal-close" type="button" aria-label="Close dialog" onClick={onClose}>
            ×
          </button>
        ) : null}
      </div>
      {children}
    </div>
  );
}

function ExtractDialog({
  hasSelection,
  defaultDestination,
  archivePath,
  onConfirm,
  onCancel,
  onError,
}: {
  hasSelection: boolean;
  defaultDestination: string;
  archivePath: string | null;
  onConfirm: (result: ExtractModalResult) => void;
  onCancel: () => void;
  onError: (message: string) => void;
}): JSX.Element {
  const [destination, setDestination] = useState(defaultDestination);
  const [overwrite, setOverwrite] = useState<ExtractModalResult["overwrite"]>("ask");
  const [selectedOnly, setSelectedOnly] = useState(hasSelection);
  const [createFolder, setCreateFolder] = useState(false);

  const browse = async (): Promise<void> => {
    try {
      const picked = await open({ directory: true, multiple: false });
      if (picked) setDestination(picked);
    } catch (error) {
      onError(`Could not choose a folder: ${describeError(error)}`);
    }
  };

  return (
    <DialogFrame title="Extract Archive" className="extract-modal" onClose={onCancel}>
      <div className="modal-body">
        <div className="form-row">
          <label htmlFor="extractDestination">Destination</label>
          <input
            id="extractDestination"
            type="text"
            value={destination}
            onChange={(event) => setDestination(event.target.value)}
            placeholder="Choose a destination folder"
          />
          <button type="button" onClick={() => void browse()}>
            Browse…
          </button>
        </div>
        <fieldset className="form-group">
          <legend>Overwrite mode</legend>
          <label className="radio-line">
            <input type="radio" name="overwrite" checked={overwrite === "ask"} onChange={() => setOverwrite("ask")} />
            Ask before overwriting
          </label>
          <label className="radio-line">
            <input
              type="radio"
              name="overwrite"
              checked={overwrite === "overwrite"}
              onChange={() => setOverwrite("overwrite")}
            />
            Overwrite existing files
          </label>
          <label className="radio-line">
            <input type="radio" name="overwrite" checked={overwrite === "skip"} onChange={() => setOverwrite("skip")} />
            Skip existing files
          </label>
        </fieldset>
        <fieldset className="form-group">
          <legend>Files to extract</legend>
          <label className="radio-line">
            <input type="radio" name="scope" checked={!selectedOnly} onChange={() => setSelectedOnly(false)} />
            All files
          </label>
          <label className="radio-line">
            <input
              type="radio"
              name="scope"
              checked={selectedOnly}
              disabled={!hasSelection}
              onChange={() => setSelectedOnly(true)}
            />
            Extract selected only
          </label>
        </fieldset>
        <label className="check-line">
          <input type="checkbox" checked={createFolder} onChange={(event) => setCreateFolder(event.target.checked)} />
          Create folder named after archive
        </label>
        {archivePath ? <p className="hint">Archive: {archivePath}</p> : null}
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button
          type="button"
          className="primary"
          disabled={destination.trim().length === 0}
          onClick={() =>
            onConfirm({
              output_dir: destination.trim(),
              overwrite,
              selected_only: selectedOnly,
              create_archive_folder: createFolder,
            })
          }
        >
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function CreateDialog({
  archivePath,
  initialPaths,
  addToExisting = false,
  currentFolder = "",
  onConfirm,
  onCancel,
  onError,
}: {
  archivePath: string | null;
  initialPaths?: string[];
  addToExisting?: boolean;
  currentFolder?: string;
  onConfirm: (result: CreateModalResult) => void;
  onCancel: () => void;
  onError: (message: string) => void;
}): JSX.Element {
  const adding = addToExisting && !!archivePath;
  const lockedFormat = adding ? formatFromArchive(archivePath) : null;
  const [paths, setPaths] = useState<string[]>(() =>
    Array.from(new Set(initialPaths ?? [])).filter((path) => typeof path === "string" && path.length > 0),
  );
  const [output, setOutput] = useState(
    adding ? (archivePath as string) : archivePath ? archiveName(archivePath) : "Archive.zip",
  );
  const [format, setFormat] = useState<(typeof FORMATS)[number]>(lockedFormat ?? "zip");
  const [level, setLevel] = useState(3);
  const [password, setPassword] = useState("");
  const [split, setSplit] = useState(0);
  const [append, setAppend] = useState(adding && (lockedFormat ?? "zip") === "zip");
  const [prefix, setPrefix] = useState(adding ? currentFolder : "");

  const addPaths = async (directory: boolean): Promise<void> => {
    try {
      const picked = await open({ multiple: true, directory });
      if (!picked) return;
      const incoming = Array.isArray(picked) ? picked : [picked];
      setPaths((current) => [...current, ...incoming.filter((path) => !current.includes(path))]);
    } catch (error) {
      onError(`Could not choose files: ${describeError(error)}`);
    }
  };

  const browseOutput = async (): Promise<void> => {
    try {
      const picked = await save({
        defaultPath: output,
        filters: [{ name: "Archive", extensions: FORMAT_EXTENSIONS[format] }],
      });
      if (picked) setOutput(picked);
    } catch (error) {
      onError(`Could not choose archive name: ${describeError(error)}`);
    }
  };

  const changeFormat = (next: (typeof FORMATS)[number]): void => {
    setFormat(next);
    if (next !== "zip") setAppend(false);
    const extension = FORMAT_EXTENSIONS[next][0];
    setOutput((current) => current.replace(/\.(zip|7z|tar|gz|bz2|xz|zst|tgz|txz|tbz2|tzst)$/i, `.${extension}`));
  };

  return (
    <DialogFrame title="Create / Add Archive" className="create-modal" onClose={onCancel}>
      <div className="modal-body">
        <div className="form-row top-row">
          <label>Files and folders</label>
          <div className="picker-buttons">
            <button type="button" onClick={() => void addPaths(false)}>
              Files…
            </button>
            <button type="button" onClick={() => void addPaths(true)}>
              Folder…
            </button>
            <button type="button" disabled={paths.length === 0} onClick={() => setPaths([])}>
              Clear
            </button>
          </div>
        </div>
        <div className="selected-files">{paths.length === 0 ? "No files selected" : paths.join("\n")}</div>
        <div className="form-row">
          <label htmlFor="archiveOutput">Archive name</label>
          <input
            id="archiveOutput"
            type="text"
            value={output}
            onChange={(event) => setOutput(event.target.value)}
            placeholder="Archive.zip"
          />
          <button type="button" onClick={() => void browseOutput()}>
            Browse…
          </button>
        </div>
        <div className="form-row">
          <label htmlFor="archivePrefix">Folder inside archive</label>
          <input
            id="archivePrefix"
            type="text"
            value={prefix}
            onChange={(event) => setPrefix(event.target.value)}
            placeholder="(top level)"
          />
        </div>
        <div className="form-row">
          <label htmlFor="archiveFormat">Format</label>
          <select
            id="archiveFormat"
            value={format}
            disabled={adding}
            onChange={(event) => changeFormat(event.target.value as (typeof FORMATS)[number])}
          >
            {FORMATS.map((option) => (
              <option key={option} value={option}>
                {option.toUpperCase()}
              </option>
            ))}
          </select>
        </div>
        <div className="form-row">
          <label htmlFor="compressionLevel">Compression</label>
          <select id="compressionLevel" value={level} onChange={(event) => setLevel(Number(event.target.value))}>
            <option value={0}>Store</option>
            <option value={1}>Fast</option>
            <option value={3}>Normal</option>
            <option value={6}>Good</option>
            <option value={9}>Best</option>
          </select>
        </div>
        <div className="form-row">
          <label htmlFor="createPassword">Password</label>
          <input
            id="createPassword"
            type="password"
            value={password}
            autoComplete="new-password"
            placeholder="Optional"
            onChange={(event) => setPassword(event.target.value)}
          />
        </div>
        <div className="form-row">
          <label htmlFor="splitVolumes">Split into volumes (MB)</label>
          <input
            id="splitVolumes"
            type="number"
            min={0}
            step={1}
            value={split}
            onChange={(event) => setSplit(Math.max(0, Number(event.target.value) || 0))}
          />
        </div>
        <label className="check-line">
          <input
            type="checkbox"
            checked={append}
            disabled={!archivePath || format !== "zip"}
            onChange={(event) => setAppend(event.target.checked)}
          />
          Add to existing archive (keep current files)
        </label>
        <p className="hint">
          New files are added beside the files already in the archive. A file with the same
          name and folder is updated; everything else is kept. Adding to an existing archive is
          supported for ZIP only.
        </p>
        <p className="hint">0 MB means no volume splitting. TAR formats do not support encryption.</p>
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button
          type="button"
          className="primary"
          disabled={paths.length === 0 || output.trim().length === 0}
          onClick={() =>
            onConfirm({
              paths,
              output: output.trim(),
              format,
              level,
              password,
              split_volumes: split,
              append,
              prefix: prefix.trim(),
            })
          }
        >
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function PasswordDialog({
  reason,
  onConfirm,
  onCancel,
  onClear,
}: {
  reason: string;
  onConfirm: (password: string) => void;
  onCancel: () => void;
  onClear: () => void;
}): JSX.Element {
  const [password, setPassword] = useState("");
  return (
    <DialogFrame title="Enter Password" className="small-modal" onClose={onCancel}>
      <div className="modal-body">
        <p className="hint">{reason}</p>
        <label className="sr-only" htmlFor="passwordValue">
          Password
        </label>
        <input
          id="passwordValue"
          type="password"
          value={password}
          autoFocus
          autoComplete="off"
          placeholder="Password"
          onChange={(event) => setPassword(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") onConfirm(password);
          }}
        />
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onClear}>
          Clear
        </button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button type="button" className="primary" onClick={() => onConfirm(password)}>
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function ArchivePasswordDialog({
  encrypted,
  onConfirm,
  onCancel,
}: {
  encrypted: boolean;
  onConfirm: (password: string) => void;
  onCancel: () => void;
}): JSX.Element {
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const mismatch = password !== confirm;

  return (
    <DialogFrame title="Protect Archive with Password" className="small-modal" onClose={onCancel}>
      <div className="modal-body">
        <p className="hint">
          {encrypted
            ? "Enter a new password for this archive, or leave both fields empty to remove protection."
            : "Enter a password to encrypt every file in this archive. Leave both fields empty to keep it unprotected."}
        </p>
        <div className="form-row">
          <label htmlFor="archiveNewPassword">New password</label>
          <input
            id="archiveNewPassword"
            type="password"
            value={password}
            autoFocus
            autoComplete="new-password"
            placeholder="Optional"
            onChange={(event) => setPassword(event.target.value)}
          />
        </div>
        <div className="form-row">
          <label htmlFor="archiveConfirmPassword">Confirm password</label>
          <input
            id="archiveConfirmPassword"
            type="password"
            value={confirm}
            autoComplete="new-password"
            placeholder="Repeat password"
            onChange={(event) => setConfirm(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !mismatch) onConfirm(password);
            }}
          />
        </div>
        {mismatch ? <p className="hint">The passwords do not match.</p> : null}
        <p className="hint">Changing an archive password rewrites the ZIP. Only ZIP archives are supported.</p>
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button
          type="button"
          className="primary"
          disabled={mismatch}
          onClick={() => onConfirm(password)}
        >
          {password ? "Protect" : "Remove Password"}
        </button>
      </div>
    </DialogFrame>
  );
}

function ProgressDialog({
  payload,
  onCancel,
}: {
  payload: ProgressPayload | null;
  onCancel: () => void;
}): JSX.Element {
  const percent = Math.max(0, Math.min(100, payload?.percent ?? 0));
  return (
    <DialogFrame title={payload ? `${payload.phase} — ${payload.status}` : "Working…"} className="progress-modal">
      <div className="modal-body">
        <div className="progress-track" role="progressbar" aria-valuenow={Math.round(percent)} aria-valuemin={0} aria-valuemax={100}>
          <div className="progress-fill" style={{ width: `${percent}%` }} />
        </div>
        <div className="progress-percent">{Math.round(percent)}%</div>
        <div className="progress-current">{payload?.current || payload?.message || "Starting…"}</div>
        <table className="props-table progress-table">
          <tbody>
            <tr>
              <td>Processed</td>
              <td>
                {formatBytes(payload?.bytes_done ?? 0)} / {formatBytes(payload?.bytes_total ?? 0)}
              </td>
            </tr>
            <tr>
              <td>Speed</td>
              <td>{formatSpeed(payload?.speed_bps ?? 0)}</td>
            </tr>
            <tr>
              <td>Elapsed</td>
              <td>{formatDuration(payload?.elapsed_ms ?? 0)}</td>
            </tr>
            <tr>
              <td>Remaining</td>
              <td>{formatDuration(payload?.remaining_ms ?? 0)}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </DialogFrame>
  );
}

function TestDialog({ report, onClose }: { report: TestReport; onClose: () => void }): JSX.Element {
  return (
    <DialogFrame title="Archive Test Result" className="test-modal" onClose={onClose}>
      <div className="modal-body">
        <p className={report.ok ? "report-ok" : "report-error"}>
          {report.ok ? "All files passed the integrity test." : "Some files failed the integrity test."}
        </p>
        <table className="props-table">
          <tbody>
            <tr>
              <td>Files tested</td>
              <td>{report.tested}</td>
            </tr>
            <tr>
              <td>Failures</td>
              <td>{report.failures.length}</td>
            </tr>
            <tr>
              <td>Elapsed</td>
              <td>{formatDuration(report.elapsed_ms)}</td>
            </tr>
          </tbody>
        </table>
        {report.failures.length > 0 ? (
          <ul className="failure-list">
            {report.failures.map((failure, index) => (
              <li key={`${failure}-${index}`}>{failure}</li>
            ))}
          </ul>
        ) : null}
      </div>
      <div className="modal-footer">
        <button type="button" className="primary" onClick={onClose}>
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function ViewDialog({
  preview,
  name,
  onClose,
  onOpenExternal,
  onError,
}: {
  preview: FilePreview;
  name: string;
  onClose: () => void;
  onOpenExternal: () => void;
  onError: (message: string) => void;
}): JSX.Element {
  const isImage = preview.mime.toLowerCase().startsWith("image/") && preview.base64.length > 0;
  return (
    <DialogFrame title={`View — ${name}`} className="view-modal" onClose={onClose}>
      <div className="modal-body view-body">
        {preview.is_text ? (
          <textarea className="view-text" value={preview.text} readOnly spellCheck={false} aria-label="File contents" />
        ) : isImage ? (
          <img className="view-image" src={`data:${preview.mime};base64,${preview.base64}`} alt={name} />
        ) : (
          <div className="view-binary">
            <Icon name={iconForName(name)} className="view-binary-icon" />
            <p>This file cannot be displayed as text or image.</p>
            <p className="hint">
              {preview.mime || "Unknown type"} — {formatBytes(preview.size)}
            </p>
          </div>
        )}
        {preview.truncated ? <p className="hint">Preview was truncated because the file is large.</p> : null}
      </div>
      <div className="modal-footer">
        <button
          type="button"
          disabled={!preview.is_text || typeof navigator.clipboard === "undefined"}
          onClick={() => {
            void navigator.clipboard.writeText(preview.text).then(
              () => onError("File contents copied to clipboard."),
              () => onError("Could not copy file contents."),
            );
          }}
        >
          Copy text
        </button>
        <button type="button" onClick={onOpenExternal}>
          Open with default app
        </button>
        <button type="button" className="primary" onClick={onClose}>
          Close
        </button>
      </div>
    </DialogFrame>
  );
}

function InfoDialog({
  info,
  mode,
  onClose,
}: {
  info: ArchiveInfo;
  mode: "info" | "properties";
  onClose: () => void;
}): JSX.Element {
  return (
    <DialogFrame title={mode === "properties" ? "Archive Properties" : "Archive Information"} onClose={onClose}>
      <div className="modal-body">
        <table className="props-table">
          <tbody>
            <tr>
              <td>Name</td>
              <td>{archiveName(info.path)}</td>
            </tr>
            <tr>
              <td>Format</td>
              <td>{info.format.toUpperCase()}</td>
            </tr>
            <tr>
              <td>Encrypted</td>
              <td>{info.encrypted ? "Yes" : "No"}</td>
            </tr>
            <tr>
              <td>Archive size</td>
              <td>{formatBytes(info.file_size)}</td>
            </tr>
            <tr>
              <td>Entries</td>
              <td>{info.entries}</td>
            </tr>
            <tr>
              <td>Original size</td>
              <td>{formatBytes(info.total_size)}</td>
            </tr>
            <tr>
              <td>Packed size</td>
              <td>{formatBytes(info.packed_size)}</td>
            </tr>
            <tr>
              <td>Ratio</td>
              <td>{info.ratio.toFixed(1)}%</td>
            </tr>
            <tr>
              <td>Comment</td>
              <td>{info.comment || "—"}</td>
            </tr>
            <tr>
              <td>Path</td>
              <td>{info.path}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div className="modal-footer">
        <button type="button" className="primary" onClick={onClose}>
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function RenameDialog({
  from,
  onConfirm,
  onCancel,
}: {
  from: string;
  onConfirm: (name: string) => void;
  onCancel: () => void;
}): JSX.Element {
  const initial = from.replace(/\\/g, "/").split("/").filter(Boolean).pop() ?? from;
  const [name, setName] = useState(initial);
  return (
    <DialogFrame title="Rename" className="small-modal" onClose={onCancel}>
      <div className="modal-body">
        <label htmlFor="renameValue">New name</label>
        <input
          id="renameValue"
          type="text"
          value={name}
          autoFocus
          onChange={(event) => setName(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && name.trim()) onConfirm(name.trim());
          }}
        />
        <p className="hint">Original: {from}</p>
      </div>
      <div className="modal-footer">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button type="button" className="primary" disabled={!name.trim()} onClick={() => onConfirm(name.trim())}>
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

function FindResultsDialog({
  entries,
  query,
  onOpenEntry,
  onClose,
}: {
  entries: FileEntry[];
  query: string;
  onOpenEntry: (entry: FileEntry) => void;
  onClose: () => void;
}): JSX.Element {
  return (
    <DialogFrame title={`Find results — ${query}`} className="results-modal" onClose={onClose}>
      <div className="modal-body">
        <p className="hint">{entries.length} matching entry(ies). Double-click one to browse to it.</p>
        <div className="results-list">
          {entries.map((entry) => (
            <button
              className="results-row"
              type="button"
              key={entry.path}
              onDoubleClick={() => onOpenEntry(entry)}
              onClick={() => onOpenEntry(entry)}
            >
              <Icon
                name={entry.is_dir ? "folder" : iconForName(entry.name || entry.path)}
                className="row-icon"
              />
              <span className="results-name">{entry.name || entry.path}</span>
              <span className="results-path">{entry.path}</span>
              <span className="results-size">{formatBytes(entry.size)}</span>
            </button>
          ))}
          {entries.length === 0 ? <p className="hint">No matches found.</p> : null}
        </div>
      </div>
      <div className="modal-footer">
        <button type="button" className="primary" onClick={onClose}>
          Close
        </button>
      </div>
    </DialogFrame>
  );
}

function SettingsDialog({
  theme,
  onAction,
  onClose,
}: {
  theme: Theme;
  onAction: (action: AppAction) => void;
  onClose: () => void;
}): JSX.Element {
  return (
    <DialogFrame title="Settings" className="settings-modal" onClose={onClose}>
      <div className="modal-body">
        <fieldset className="form-group">
          <legend>Theme</legend>
          <label className="radio-line">
            <input
              type="radio"
              name="theme"
              checked={theme === "light"}
              onChange={() => onAction("themeLight")}
            />
            Light
          </label>
          <label className="radio-line">
            <input type="radio" name="theme" checked={theme === "dark"} onChange={() => onAction("themeDark")} />
            Dark
          </label>
        </fieldset>
        <p className="hint">Recent archives and favorites are kept locally, on this device.</p>
        <div className="form-row">
          <button type="button" onClick={() => onAction("clearRecent")}>
            Clear recent list
          </button>
          <button type="button" onClick={() => onAction("clearFavorites")}>
            Clear favorites
          </button>
        </div>
      </div>
      <div className="modal-footer">
        <button type="button" className="primary" onClick={onClose}>
          OK
        </button>
      </div>
    </DialogFrame>
  );
}

export function Modals({
  modal,
  progress,
  archivePath,
  currentFolder,
  hasSelection,
  theme,
  onClose,
  onError,
  onExtractConfirm,
  onCreateConfirm,
  onPasswordConfirm,
  onPasswordCancel,
  onPasswordClear,
  onArchivePasswordConfirm,
  onOpenExternal,
  onProgressCancel,
  onFindResultOpen,
  onRenameConfirm,
  onAction,
}: ModalsProps): JSX.Element | null {
  if (!modal) return null;

  const isProgress = modal.kind === "progress";
  const close = (): void => {
    if (!isProgress) onClose();
  };

  let content: JSX.Element;
  switch (modal.kind) {
    case "extract":
      content = (
        <ExtractDialog
          hasSelection={hasSelection}
          defaultDestination={modal.defaultDestination ?? (archivePath ? parentDirectory(archivePath) : "")}
          archivePath={archivePath}
          onConfirm={onExtractConfirm}
          onCancel={onClose}
          onError={onError}
        />
      );
      break;
    case "create":
      content = (
        <CreateDialog
          archivePath={archivePath}
          initialPaths={modal.initialPaths}
          addToExisting={modal.addToExisting}
          currentFolder={currentFolder}
          onConfirm={onCreateConfirm}
          onCancel={onClose}
          onError={onError}
        />
      );
      break;
    case "password":
      content = (
        <PasswordDialog
          reason={modal.reason}
          onConfirm={onPasswordConfirm}
          onCancel={onPasswordCancel}
          onClear={onPasswordClear}
        />
      );
      break;
    case "progress":
      content = <ProgressDialog payload={progress} onCancel={onProgressCancel} />;
      break;
    case "archivePassword":
      content = (
        <ArchivePasswordDialog
          encrypted={modal.encrypted}
          onConfirm={onArchivePasswordConfirm}
          onCancel={onClose}
        />
      );
      break;
    case "test":
      content = <TestDialog report={modal.report} onClose={onClose} />;
      break;
    case "view":
      content = (
        <ViewDialog
          preview={modal.preview}
          name={modal.name}
          onClose={onClose}
          onOpenExternal={onOpenExternal}
          onError={onError}
        />
      );
      break;
    case "info":
      content = <InfoDialog info={modal.info} mode={modal.mode} onClose={onClose} />;
      break;
    case "rename":
      content = <RenameDialog from={modal.from} onConfirm={onRenameConfirm} onCancel={onClose} />;
      break;
    case "comment":
      content = (
        <DialogFrame title="Archive Comment" onClose={onClose}>
          <div className="modal-body">
            <textarea className="view-text comment-text" value={modal.comment || "(No comment)"} readOnly />
            <p className="hint">{modal.path}</p>
          </div>
          <div className="modal-footer">
            <button type="button" className="primary" onClick={onClose}>
              OK
            </button>
          </div>
        </DialogFrame>
      );
      break;
    case "findResults":
      content = (
        <FindResultsDialog
          entries={modal.entries}
          query={modal.query}
          onOpenEntry={onFindResultOpen}
          onClose={onClose}
        />
      );
      break;
    case "notice":
      content = (
        <DialogFrame title={modal.title} className="small-modal" onClose={onClose}>
          <div className="modal-body">
            <p className="hint">{modal.message}</p>
          </div>
          <div className="modal-footer">
            <button type="button" className="primary" onClick={onClose}>
              OK
            </button>
          </div>
        </DialogFrame>
      );
      break;
    case "about":
      content = (
        <DialogFrame title="About InRar" className="small-modal" onClose={onClose}>
          <div className="modal-body about-body">
            <Icon name="sfx" className="about-icon" />
            <div>
              <strong>InRar</strong>
              <p>Free and open-source archive manager built with Tauri and React.</p>
              <p>Opens ZIP, RAR, 7Z, TAR and TAR-compressed archives.</p>
            </div>
          </div>
          <div className="modal-footer">
            <button type="button" className="primary" onClick={onClose}>
              OK
            </button>
          </div>
        </DialogFrame>
      );
      break;
    case "settings":
      content = <SettingsDialog theme={theme} onAction={onAction} onClose={onClose} />;
      break;
  }

  return (
    <div className="modal-backdrop" onMouseDown={(event) => {
      if (event.target === event.currentTarget) close();
    }}>
      {content}
    </div>
  );
}
