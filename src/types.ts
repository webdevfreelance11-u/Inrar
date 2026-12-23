// Shared types for the InRar frontend. The command shapes below are the
// locked Tauri contract; the Rust side implements exactly these names/fields.

export interface FileEntry {
  name: string;
  path: string;
  size: number;
  compressed_size: number;
  method: string;
  modified: string;
  crc32: string;
  is_dir: boolean;
}

export interface ArchiveInfo {
  path: string;
  format: string;
  file_size: number;
  entries: number;
  total_size: number;
  packed_size: number;
  ratio: number;
  comment: string;
  encrypted: boolean;
}

export interface TestReport {
  ok: boolean;
  tested: number;
  failures: string[];
  elapsed_ms: number;
}

export interface FilePreview {
  name: string;
  mime: string;
  is_text: boolean;
  text: string;
  base64: string;
  size: number;
  truncated: boolean;
}

export interface ProgressPayload {
  job_id: string;
  phase: "extract" | "create" | "test" | "delete" | "view";
  percent: number;
  bytes_done: number;
  bytes_total: number;
  speed_bps: number;
  elapsed_ms: number;
  remaining_ms: number;
  current: string;
  status: "running" | "done" | "cancelled" | "error";
  message: string;
}

export interface ExtractOptions {
  archive_path: string;
  output_dir: string;
  password: string;
  entries: string[];
  overwrite: "ask" | "overwrite" | "skip";
  create_archive_folder: boolean;
  job_id: string;
}

export interface CreateOptions {
  paths: string[];
  output: string;
  format: string;
  compression_level: number;
  password: string;
  split_volumes: number;
  append: boolean;
  prefix: string;
  job_id: string;
}

export type Theme = "light" | "dark";
export type SortKey = "name" | "size" | "packed" | "type" | "modified" | "crc";
export type OverwriteMode = ExtractOptions["overwrite"];

export type AppAction =
  | "open"
  | "openContaining"
  | "create"
  | "add"
  | "extract"
  | "extractHere"
  | "extractSelected"
  | "test"
  | "properties"
  | "password"
  | "clearPassword"
  | "archivePassword"
  | "exit"
  | "view"
  | "openExternal"
  | "copy"
  | "delete"
  | "rename"
  | "find"
  | "findAll"
  | "info"
  | "comment"
  | "sfx"
  | "wizard"
  | "virus"
  | "favoriteAdd"
  | "favoriteRemove"
  | "settings"
  | "themeLight"
  | "themeDark"
  | "saveSettings"
  | "resetSettings"
  | "clearRecent"
  | "clearFavorites"
  | "help"
  | "about"
  | "refresh";

export type RowAction =
  | "extract"
  | "view"
  | "openExternal"
  | "copy"
  | "delete"
  | "rename"
  | "properties"
  | "open";

export interface Row {
  key: string;
  kind: "file" | "folder" | "parent";
  name: string;
  path: string;
  entry?: FileEntry;
}

export interface ExtractModalResult {
  output_dir: string;
  overwrite: OverwriteMode;
  selected_only: boolean;
  create_archive_folder: boolean;
}

export interface CreateModalResult {
  paths: string[];
  output: string;
  format: string;
  level: number;
  password: string;
  split_volumes: number;
  append: boolean;
  prefix: string;
}

export interface ContextCommand {
  action: "extract-here" | "extract-to" | "add-to-archive";
  path: string;
}

/** A file path or context command received at startup / from a second instance. */
export type StartupAction = string | ContextCommand;

export type ModalState =
  | { kind: "extract"; defaultDestination?: string }
  | { kind: "create"; initialPaths?: string[]; addToExisting?: boolean }
  | { kind: "password"; reason: string }
  | { kind: "archivePassword"; encrypted: boolean }
  | { kind: "progress" }
  | { kind: "test"; report: TestReport }
  | { kind: "view"; preview: FilePreview; name: string; entry: FileEntry }
  | { kind: "info"; info: ArchiveInfo; mode: "info" | "properties" }
  | { kind: "rename"; from: string }
  | { kind: "comment"; comment: string; path: string }
  | { kind: "findResults"; entries: FileEntry[]; query: string }
  | { kind: "notice"; title: string; message: string }
  | { kind: "about" }
  | { kind: "settings" };
