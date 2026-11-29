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

export function testArchive(path: string, password: string, jobId: string): Promise<TestReport> {
  return invoke<TestReport>("test_archive", { path, password, job_id: jobId });
}

export function viewFile(
  archivePath: string,
  entryPath: string,
  password: string,
): Promise<FilePreview> {
  return invoke<FilePreview>("view_file", {
    archive_path: archivePath,
    entry_path: entryPath,
    password,
  });
}

export function deleteEntries(
  archivePath: string,
  entries: string[],
  password: string,
): Promise<string> {
  return invoke<string>("delete_entries", {
    archive_path: archivePath,
    entries,
    password,
  });
}

export function renameEntry(
  archivePath: string,
  from: string,
  to: string,
  password: string,
): Promise<string> {
  return invoke<string>("rename_entry", {
    archive_path: archivePath,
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
    archive_path: archivePath,
    query,
    password,
  });
}

export function cancelJob(jobId: string): Promise<null> {
  return invoke<null>("cancel_job", { job_id: jobId });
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
