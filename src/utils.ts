import type { FileEntry, Row, SortKey } from "./types";

export const COLUMN_LABELS = ["Name", "Size", "Packed", "Type", "Modified", "CRC32"] as const;

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, index);
  return `${parseFloat(value.toFixed(2))} ${units[index]}`;
}

export function formatSpeed(bytesPerSecond: number): string {
  if (bytesPerSecond <= 0) return "0 B/s";
  return `${formatBytes(bytesPerSecond)}/s`;
}

export function formatDuration(milliseconds: number): string {
  const totalSeconds = Math.max(0, Math.floor(milliseconds / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  return `${minutes}:${String(totalSeconds % 60).padStart(2, "0")}`;
}

export function archiveName(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export function parentDirectory(path: string): string {
  const match = path.replace(/\\/g, "/").match(/^(.*)\/[^/]+$/);
  return match ? match[1] : "";
}

export function pathParts(path: string): string[] {
  return path.replace(/\\/g, "/").split("/").filter(Boolean);
}

export function joinPath(parts: string[]): string {
  return parts.filter(Boolean).join("/");
}

export function isDirectoryEntry(entry: FileEntry): boolean {
  return entry.is_dir || /[\\/]$/.test(entry.path);
}

export function entryName(entry: FileEntry): string {
  const parts = pathParts(entry.path);
  return parts[parts.length - 1] ?? entry.name;
}

export function typeLabel(row: Row): string {
  if (row.kind === "folder") return "Folder";
  if (row.kind === "parent") return "";
  const name = row.name;
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "File";
  return `${name.slice(dot + 1).toUpperCase()} File`;
}

export type FileIconName = "archive" | "image" | "text" | "file";

const ARCHIVE_EXTENSIONS = new Set([
  "zip", "zipx", "jar", "war", "rar", "7z", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz",
  "zst", "tzst", "iso", "cab",
]);
const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico"]);
const TEXT_EXTENSIONS = new Set([
  "txt", "log", "md", "csv", "ini", "xml", "json", "yaml", "yml", "html", "htm", "css",
  "rs", "ts", "tsx", "js", "jsx", "c", "cpp", "h", "hpp", "py", "java", "sh", "bat",
]);

/** Pick a recognisable icon for a file entry based on its extension. */
export function iconForName(path: string): FileIconName {
  const name = path.replace(/\\/g, "/").split("/").pop() ?? path;
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "file";
  const extension = name.slice(dot + 1).toLowerCase();
  if (ARCHIVE_EXTENSIONS.has(extension)) return "archive";
  if (IMAGE_EXTENSIONS.has(extension)) return "image";
  if (TEXT_EXTENSIONS.has(extension)) return "text";
  return "file";
}

function underPrefix(parts: string[], prefix: string[]): boolean {
  return prefix.every((segment, index) => parts[index] === segment);
}

/** Build WinRAR-style folder rows from flat archive entry paths. */
export function buildRows(
  entries: FileEntry[],
  currentPath: string[],
  query: string,
  sortKey: SortKey,
  sortAsc: boolean,
): Row[] {
  const folders = new Map<string, { row: Row; prefix: string[] }>();
  const files: Row[] = [];

  for (const entry of entries) {
    const parts = pathParts(entry.path);
    if (parts.length <= currentPath.length || !underPrefix(parts, currentPath)) continue;

    if (parts.length > currentPath.length + 1) {
      const name = parts[currentPath.length];
      const key = `dir:${joinPath([...currentPath, name])}`;
      if (!folders.has(key)) {
        const prefix = [...currentPath, name];
        folders.set(key, {
          prefix,
          row: {
            key,
            kind: "folder",
            name,
            path: `${joinPath(prefix)}/`,
          },
        });
      }
      continue;
    }

    const name = parts[parts.length - 1] ?? entry.name;
    if (isDirectoryEntry(entry)) {
      const key = `dir:${joinPath(parts)}`;
      if (!folders.has(key)) {
        folders.set(key, {
          prefix: parts,
          row: { key, kind: "folder", name, path: `${joinPath(parts)}/` },
        });
      }
    } else {
      files.push({
        key: `file:${entry.path}`,
        kind: "file",
        name,
        path: entry.path,
        entry,
      });
    }
  }

  // Folder rows show aggregated sizes calculated from every descendant entry.
  for (const folder of folders.values()) {
    const descendants = entries.filter((entry) => underPrefix(pathParts(entry.path), folder.prefix));
    folder.row.entry = {
      name: folder.row.name,
      path: folder.row.path,
      size: descendants.reduce((sum, entry) => sum + entry.size, 0),
      compressed_size: descendants.reduce((sum, entry) => sum + entry.compressed_size, 0),
      method: "",
      modified: "",
      crc32: "",
      is_dir: true,
    };
  }

  const needle = query.trim().toLowerCase();
  const matches = (row: Row): boolean => !needle || row.name.toLowerCase().includes(needle);
  const folderRows = [...folders.values()].map((folder) => folder.row).filter(matches);
  const fileRows = files.filter(matches);

  const compare = (a: Row, b: Row): number => {
    let result = 0;
    switch (sortKey) {
      case "size":
        result = (a.entry?.size ?? 0) - (b.entry?.size ?? 0);
        break;
      case "packed":
        result = (a.entry?.compressed_size ?? 0) - (b.entry?.compressed_size ?? 0);
        break;
      case "type":
        result = typeLabel(a).localeCompare(typeLabel(b));
        break;
      case "modified":
        result = (a.entry?.modified ?? "").localeCompare(b.entry?.modified ?? "");
        break;
      case "crc":
        result = (a.entry?.crc32 ?? "").localeCompare(b.entry?.crc32 ?? "");
        break;
      default:
        result = a.name.localeCompare(b.name, undefined, { numeric: true });
    }
    if (result === 0) result = a.name.localeCompare(b.name, undefined, { numeric: true });
    return sortAsc ? result : -result;
  };

  folderRows.sort(compare);
  fileRows.sort(compare);

  const rows: Row[] = [];
  if (currentPath.length > 0) rows.push({ key: "parent", kind: "parent", name: "..", path: ".." });
  rows.push(...folderRows, ...fileRows);
  return rows;
}

export function resolveRowEntries(row: Row, entries: FileEntry[]): FileEntry[] {
  if (row.kind === "parent") return [];
  if (row.kind === "file") return row.entry ? [row.entry] : [];
  const prefix = pathParts(row.path);
  return entries.filter((entry) => underPrefix(pathParts(entry.path), prefix));
}

export function uniqueEntries(entries: FileEntry[]): FileEntry[] {
  const seen = new Set<string>();
  return entries.filter((entry) => {
    if (seen.has(entry.path)) return false;
    seen.add(entry.path);
    return true;
  });
}

export function readStorage<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw === null ? fallback : (JSON.parse(raw) as T);
  } catch {
    return fallback;
  }
}
