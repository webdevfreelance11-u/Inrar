import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ArchiveInfo,
  ContextCommand,
  CreateOptions,
  ExtractOptions,
  FileEntry,
  FilePreview,
  ProgressPayload,
  StartupAction,
  TestReport,
} from "./types";

// Thin typed wrappers around the locked Tauri command contract.

export function listArchive(path: string, password: string): Promise<FileEntry[]> {
  return invoke<FileEntry[]>("list_archive", { path, password });
}

export function archiveInfo(path: string, password: string): Promise<ArchiveInfo> {
  return invoke<ArchiveInfo>("archive_info", { path, password });
}

export function extractArchive(options: ExtractOptions): Promise<string> {
  return invoke<string>("extract_archive", { options });
}

export function createArchive(options: CreateOptions): Promise<string> {
  return invoke<string>("create_archive", { options });
}

export function setArchivePassword(
  archivePath: string,
  oldPassword: string,
  newPassword: string,
  jobId: string,
): Promise<string> {
  return invoke<string>("set_archive_password", {
    jobId,
    archivePath,
    oldPassword,
    newPassword,
  });
}

// Tauri converts Rust command arguments from snake_case to camelCase for the
// JavaScript side. Only top-level command arguments use camelCase here; fields
// inside `options` structs keep their snake_case serde names.
export function testArchive(path: string, password: string, jobId: string): Promise<TestReport> {
  return invoke<TestReport>("test_archive", { path, password, jobId });
}

export function viewFile(
  archivePath: string,
  entryPath: string,
  password: string,
): Promise<FilePreview> {
  return invoke<FilePreview>("view_file", {
    archivePath,
    entryPath,
    password,
  });
}

export function deleteEntries(
  archivePath: string,
  entries: string[],
  password: string,
  jobId: string,
): Promise<string> {
  return invoke<string>("delete_entries", {
    jobId,
    archivePath,
    entries,
    password,
  });
}

export function renameEntry(
  archivePath: string,
  from: string,
  to: string,
  password: string,
  jobId: string,
): Promise<string> {
  return invoke<string>("rename_entry", {
    jobId,
    archivePath,
    from,
    to,
    password,
  });
}

export function findEntries(
  archivePath: string,
  query: string,
  password: string,
): Promise<FileEntry[]> {
  return invoke<FileEntry[]>("find_entries", {
    archivePath,
    query,
    password,
  });
}

export function openArchiveWindow(path: string, action?: string): Promise<null> {
  return invoke<null>("open_archive_window", { path, action });
}

export function cancelJob(jobId: string): Promise<null> {
  return invoke<null>("cancel_job", { jobId });
}

export function openEntry(
  archivePath: string,
  entryPath: string,
  password: string,
): Promise<string> {
  return invoke<string>("open_entry", {
    archivePath,
    entryPath,
    password,
  });
}

/** Extract one entry to a temp folder without opening it in an external app. */
export function extractEntry(
  archivePath: string,
  entryPath: string,
  password: string,
): Promise<string> {
  return invoke<string>("extract_entry", {
    archivePath,
    entryPath,
    password,
  });
}

/** Stage the selected entries and put them on the OS clipboard as files. */
export function copyEntriesToClipboard(
  archivePath: string,
  entries: string[],
  password: string,
  jobId: string,
): Promise<string> {
  return invoke<string>("copy_entries_to_clipboard", {
    archivePath,
    entries,
    password,
    jobId,
  });
}

export function openPath(path: string): Promise<string> {
  return invoke<string>("open_path", { path });
}

export function listenProgress(handler: (payload: ProgressPayload) => void): Promise<() => void> {
  return listen<ProgressPayload>("progress", (event) => handler(event.payload));
}

/** Drains archives/commands passed on the command line or by a second instance. */
export function takeStartupActions(): Promise<StartupAction[]> {
  return invoke<StartupAction[]>("take_startup_actions");
}

export function listenStartupActions(handler: () => void): Promise<() => void> {
  return listen("startup-actions", () => handler());
}

export function listenOpenFile(handler: (path: string) => void): Promise<() => void> {
  return listen<string>("open-file", (event) => handler(event.payload));
}

export function listenContextCommand(
  handler: (command: ContextCommand) => void,
): Promise<() => void> {
  return listen<ContextCommand>("context-command", (event) => handler(event.payload));
}

/** Rust throws plain strings; normalise every error shape for display. */
export function describeError(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

export function isPasswordError(error: unknown): boolean {
  return describeError(error).toUpperCase().includes("PASSWORD_REQUIRED");
}
