import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { DragEvent as ReactDragEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  archiveInfo,
  cancelJob,
  copyEntriesToClipboard,
  createArchive,
  deleteEntries,
  describeError,
  extractArchive,
  extractEntry,
  findEntries,
  isPasswordError,
  listenContextCommand,
  listenOpenFile,
  listenProgress,
  listenStartupActions,
  listArchive,
  openArchiveWindow,
  openEntry,
  openPath,
  renameEntry,
  setArchivePassword,
  takeStartupActions,
  testArchive,
  viewFile,
} from "./api";
import { FileTable } from "./components/FileTable";
import { Icon } from "./components/Icon";
import { MenuBar } from "./components/MenuBar";
import { Modals } from "./components/Modals";
import { StatusBar } from "./components/StatusBar";
import { Toolbar } from "./components/Toolbar";
import type {
  AppAction,
  ArchiveInfo,
  ContextCommand,
  CreateModalResult,
  CreateOptions,
  ExtractModalResult,
  ExtractOptions,
  FileEntry,
  ModalState,
  ProgressPayload,
  Row,
  RowAction,
  SortKey,
  StartupAction,
  Theme,
} from "./types";
import {
  archiveName,
  buildRows,
  entryName,
  formatBytes,
  iconForName,
  joinPath,
  parentDirectory,
  pathParts,
  readStorage,
  resolveRowEntries,
  uniqueEntries,
} from "./utils";

const ARCHIVE_FILTERS = [
  {
    name: "Archives",
    extensions: ["zip", "zipx", "rar", "7z", "tar", "gz", "xz", "bz2", "zst", "tgz", "txz", "tbz2", "tzst"],
  },
  { name: "All Files", extensions: ["*"] },
];

export function App(): JSX.Element {
  const [theme, setTheme] = useState<Theme>(() =>
    localStorage.getItem("inrar.theme") === "dark" ? "dark" : "light",
  );
  const [recent, setRecent] = useState<string[]>(() =>
    readStorage<string[]>("inrar.recent", []).filter((path): path is string => typeof path === "string"),
  );
  const [favorites, setFavorites] = useState<string[]>(() =>
    readStorage<string[]>("inrar.favorites", []).filter((path): path is string => typeof path === "string"),
  );

  const [archivePath, setArchivePath] = useState<string | null>(null);
  /** Parent archives opened from inside the current archive (for Back navigation). */
  const [archiveStack, setArchiveStack] = useState<string[]>([]);
  const [info, setInfo] = useState<ArchiveInfo | null>(null);
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const [currentPath, setCurrentPath] = useState<string[]>([]);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());
  const [sortKey, setSortKey] = useState<SortKey>("name");
  const [sortAsc, setSortAsc] = useState(true);
  const [findQuery, setFindQuery] = useState("");
  const [password, setPasswordValue] = useState("");
  const [statusText, setStatusText] = useState("Ready");
  const [modal, setModal] = useState<ModalState | null>(null);
  const [progress, setProgress] = useState<ProgressPayload | null>(null);
  const [dragActive, setDragActive] = useState(false);

  const archivePathRef = useRef<string | null>(null);
  const archiveStackRef = useRef<string[]>([]);
  const passwordRef = useRef("");
  /** Archive this window is currently loading, so a second one gets its own window. */
  const openingRef = useRef<string | null>(null);
  const passwordResolverRef = useRef<((value: string | null) => void) | null>(null);
  const modalRef = useRef<ModalState | null>(null);
  const currentJobIdRef = useRef<string | null>(null);
  const progressStartTimeRef = useRef<number>(0);
  const findInputRef = useRef<HTMLInputElement>(null);
  const openArchiveRef = useRef<(path: string) => Promise<void>>(async () => undefined);
  const runExtractRef = useRef<(result: ExtractModalResult, explicitOutput?: string) => Promise<void>>(
    async () => undefined,
  );
  const contextCommandRef = useRef<(command: ContextCommand) => Promise<void>>(async () => undefined);

  modalRef.current = modal;

  const setStatus = useCallback((message: string): void => {
    setStatusText(message);
  }, []);

  const applyPassword = useCallback((value: string): void => {
    passwordRef.current = value;
    setPasswordValue(value);
  }, []);

  const replaceArchiveStack = useCallback((next: string[]): void => {
    archiveStackRef.current = next;
    setArchiveStack(next);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem("inrar.theme", theme);
  }, [theme]);

  useEffect(() => {
    localStorage.setItem("inrar.recent", JSON.stringify(recent.slice(0, 10)));
  }, [recent]);

  useEffect(() => {
    localStorage.setItem("inrar.favorites", JSON.stringify(favorites.slice(0, 20)));
  }, [favorites]);

  useEffect(() => {
    document.title = archivePath ? `${archiveName(archivePath)} - InRar` : "InRar";
  }, [archivePath]);

  const requestPassword = useCallback(
    (reason: string): Promise<string | null> =>
      new Promise<string | null>((resolve) => {
        passwordResolverRef.current?.(null);
        passwordResolverRef.current = resolve;
        setModal({ kind: "password", reason });
      }),
    [],
  );

  const closeModal = useCallback((): void => {
    const current = modalRef.current;
    if (current?.kind === "password") {
      const resolver = passwordResolverRef.current;
      passwordResolverRef.current = null;
      resolver?.(null);
    }
    if (current?.kind !== "progress") setModal(null);
  }, []);

  const reportError = useCallback(
    (context: string, error: unknown): void => {
      const message = `${context}: ${describeError(error)}`;
      setStatus(`Error: ${message}`);
      setModal({ kind: "notice", title: "Error", message });
    },
    [setStatus],
  );

  /** Retries an operation after the user supplies a password for PASSWORD_REQUIRED errors. */
  const withPasswordRetry = useCallback(
    async <T,>(work: (value: string) => Promise<T>): Promise<T | null> => {
      let tried = passwordRef.current;
      for (let attempt = 0; attempt < 4; attempt += 1) {
        try {
          return await work(tried);
        } catch (error) {
          if (!isPasswordError(error)) throw error;
          const entered = await requestPassword(
            "This archive is password protected. Enter its password to continue.",
          );
          if (entered === null) {
            setStatus("Operation cancelled — password required.");
            return null;
          }
          applyPassword(entered);
          if (currentJobIdRef.current) setModal({ kind: "progress" });
          if (entered === tried) {
            setStatus("That password was not accepted.");
            return null;
          }
          tried = entered;
        }
      }
      setStatus("Too many password attempts.");
      return null;
    },
    [applyPassword, requestPassword, setStatus],
  );

  const loadEntries = useCallback(
    async (target?: string, remember = true): Promise<void> => {
      const path = target ?? archivePathRef.current;
      if (!path) {
        archivePathRef.current = null;
        setArchivePath(null);
        setInfo(null);
        setEntries([]);
        setCurrentPath([]);
        setSelectedKeys(new Set());
        setStatus("Ready");
        return;
      }

      setStatus(`Reading ${archiveName(path)}…`);
      const list = await withPasswordRetry((value) => listArchive(path, value));
      if (!list) return;

      // Reloading the same archive (after delete, add, rename…) keeps the open
      // folder, or its nearest parent if that folder no longer exists.
      const reload = archivePathRef.current === path;
      archivePathRef.current = path;
      setArchivePath(path);
      setEntries(list);
      setCurrentPath((current) => {
        if (!reload) return [];
        const names = list.map((entry) => entry.path.replace(/\\/g, "/"));
        let depth = current.length;
        while (depth > 0) {
          const folder = `${current.slice(0, depth).join("/")}/`;
          if (names.some((name) => name.startsWith(folder))) break;
          depth -= 1;
        }
        return current.slice(0, depth);
      });
      setSelectedKeys(new Set());
      if (!reload) setFindQuery("");

      let details: ArchiveInfo | null = null;
      try {
        details = await archiveInfo(path, passwordRef.current);
      } catch {
        // Metadata is optional; the listing is enough to browse the archive.
      }
      setInfo(details);
      if (remember) {
        setRecent((current) => [path, ...current.filter((item) => item !== path)].slice(0, 10));
      }
      setStatus(`Opened ${archiveName(path)} — ${list.length} entry(ies)`);
    },
    [setStatus, withPasswordRetry],
  );

  const openArchive = useCallback(
    async (path: string): Promise<void> => {
      const current = archivePathRef.current ?? openingRef.current;
      if (current && current !== path) {
        await openArchiveWindow(path).catch((error: unknown) =>
          reportError("Could not open a new window", error),
        );
        return;
      }
      openingRef.current = path;
      replaceArchiveStack([]);
      await loadEntries(path).catch((error: unknown) => reportError("Could not open archive", error));
      openingRef.current = null;
    },
    [loadEntries, replaceArchiveStack, reportError],
  );
  openArchiveRef.current = openArchive;

  /** Browse a nested archive in this window instead of launching another app. */
  const openNestedArchive = useCallback(
    async (path: string): Promise<void> => {
      const current = archivePathRef.current;
      if (current && current !== path) {
        replaceArchiveStack([...archiveStackRef.current, current]);
      }
      await loadEntries(path, false);
    },
    [loadEntries, replaceArchiveStack],
  );

  const navigateBack = useCallback((): void => {
    const stack = archiveStackRef.current;
    if (stack.length === 0) {
      setStatus("Already at the top-level archive.");
      return;
    }
    const previous = stack[stack.length - 1];
    replaceArchiveStack(stack.slice(0, -1));
    void loadEntries(previous, false).catch((error: unknown) =>
      reportError("Could not reopen the parent archive", error),
    );
  }, [loadEntries, replaceArchiveStack, reportError, setStatus]);

  const openArchiveDialog = useCallback((): void => {
    void openDialog({ multiple: false, filters: ARCHIVE_FILTERS })
      .then((picked) => {
        if (typeof picked === "string") void openArchive(picked);
      })
      .catch((error: unknown) => reportError("Could not choose archive", error));
  }, [openArchive, reportError]);

  const windowAction = useCallback(
    (action: "minimize" | "toggleMaximize" | "close"): void => {
      void getCurrentWindow()[action]().catch((error: unknown) =>
        setStatus(`Window action failed: ${describeError(error)}`),
      );
    },
    [setStatus],
  );

  // Tauri drag-drop and file-association events.
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const register = (promise: Promise<() => void>): void => {
      void promise
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch(() => {
          // Running in a plain browser: drag-drop between windows is not available.
        });
    };

    register(
      getCurrentWindow().onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "drop" && payload.paths.length > 0) {
          void openArchiveRef.current(payload.paths[0]);
        }
      }),
    );
    register(
      listenProgress((payload) => {
        if (disposed || payload.job_id !== currentJobIdRef.current) return;
        setProgress(payload);
        if (payload.job_id === currentJobIdRef.current) {
          // Update status for all phases, not just non-running
          const statusMessage = payload.message || payload.status || "Working…";
          setStatus(statusMessage);
          // Also update progress modal current text if available
          if (payload.current) {
            // Current is already reflected in the modal via the progress component
          }
        }
      }),
    );
    register(listenOpenFile((path) => void openArchiveRef.current(path)));
    register(
      listenContextCommand((command) => {
        void contextCommandRef.current(command);
      }),
    );

    const applyStartupAction = (action: StartupAction): void => {
      if (typeof action === "string") void openArchiveRef.current(action);
      else void contextCommandRef.current(action);
    };
    const drainStartupActions = (): void => {
      void takeStartupActions()
        .then((actions) => {
          if (disposed) return;
          actions.forEach(applyStartupAction);
        })
        .catch(() => {
          // Not running under Tauri (plain browser preview).
        });
    };

    register(listenStartupActions(drainStartupActions));
    // A double-clicked archive may have been queued before the listeners above
    // were installed, so always drain the queue on mount as well.
    drainStartupActions();

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [setStatus]);

  const rows = useMemo(
    () => buildRows(entries, currentPath, findQuery, sortKey, sortAsc),
    [entries, currentPath, findQuery, sortKey, sortAsc],
  );
  const selectedRows = useMemo(
    () => rows.filter((row) => selectedKeys.has(row.key) && row.kind !== "parent"),
    [rows, selectedKeys],
  );
  const selectedEntries = useMemo(
    () => uniqueEntries(selectedRows.flatMap((row) => resolveRowEntries(row, entries))),
    [selectedRows, entries],
  );
  const selectedSize = selectedEntries.reduce((sum, entry) => sum + entry.size, 0);
  const fileCount = rows.filter((row) => row.kind === "file").length;
  const folderCount = rows.filter((row) => row.kind === "folder").length;

  const beginJob = useCallback(
    (label: string): string => {
      const jobId = crypto.randomUUID();
      currentJobIdRef.current = jobId;
      setProgress(null);
      setModal({ kind: "progress" });
      setStatus(label);
      // Record start time for progress tracking
      progressStartTimeRef.current = Date.now();
      return jobId;
    },
    [setStatus, progressStartTimeRef],
  );

  const finishJob = useCallback(
    (message: string): void => {
      currentJobIdRef.current = null;
      setModal((current) => (current?.kind === "progress" ? null : current));
      setStatus(message);
      // Log operation duration
      if (progressStartTimeRef.current) {
        const duration = Date.now() - progressStartTimeRef.current;
        // Status could include duration for debugging, but we keep it simple
        progressStartTimeRef.current = 0;
      }
    },
    [setStatus, progressStartTimeRef],
  );

  const handleProgressCancel = useCallback((): void => {
    const jobId = currentJobIdRef.current;
    if (!jobId) {
      setModal(null);
      return;
    }
    setStatus("Cancelling…");
    void cancelJob(jobId).catch((error: unknown) => reportError("Could not cancel job", error));
  }, [reportError, setStatus]);

  const handlePasswordConfirm = useCallback(
    (value: string): void => {
      const resolver = passwordResolverRef.current;
      passwordResolverRef.current = null;
      applyPassword(value);
      resolver?.(value);
      setModal((current) =>
        current?.kind === "password" ? (currentJobIdRef.current ? { kind: "progress" } : null) : current,
      );
      setStatus(value ? "Password set." : "Password cleared.");
    },
    [applyPassword, setStatus],
  );

  const handlePasswordCancel = useCallback((): void => {
    const resolver = passwordResolverRef.current;
    passwordResolverRef.current = null;
    resolver?.(null);
    setModal(null);
    setStatus("Password entry cancelled.");
  }, [setStatus]);

  const handlePasswordClear = useCallback((): void => {
    const resolver = passwordResolverRef.current;
    passwordResolverRef.current = null;
    applyPassword("");
    resolver?.(null);
    setModal(null);
    setStatus("Password cleared.");
  }, [applyPassword, setStatus]);

  const runExtract = useCallback(
    async (result: ExtractModalResult, explicitOutput?: string): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) {
        setStatus("No archive opened.");
        return;
      }
      const output = explicitOutput ?? result.output_dir;
      const entryPaths = result.selected_only ? selectedEntries.map((entry) => entry.path) : [];
      const jobId = beginJob("Extracting…");
      const optionsFor = (value: string): ExtractOptions => ({
        archive_path: archive,
        output_dir: output,
        password: value,
        entries: entryPaths,
        overwrite: result.overwrite,
        create_archive_folder: result.create_archive_folder,
        job_id: jobId,
      });
      try {
        const message = await withPasswordRetry((value) => extractArchive(optionsFor(value)));
        finishJob(message || `Extracted to ${output}`);
      } catch (error) {
        currentJobIdRef.current = null;
        setModal(null);
        reportError("Extraction failed", error);
      }
    },
    [beginJob, finishJob, reportError, selectedEntries, setStatus, withPasswordRetry],
  );
  runExtractRef.current = runExtract;

  const handleContextCommand = useCallback(
    async (command: ContextCommand): Promise<void> => {
      const { action, path } = command;
      if (!path) {
        setStatus("Context command is missing a path.");
        return;
      }
      if (action === "add-to-archive") {
        setModal({ kind: "create", initialPaths: [path] });
        return;
      }

      const current = archivePathRef.current ?? openingRef.current;
      if (current && current !== path) {
        await openArchiveWindow(path, action).catch((error: unknown) =>
          reportError("Could not open a new window", error),
        );
        return;
      }
      await openArchive(path);
      if (archivePathRef.current !== path) return;

      const destination = parentDirectory(path);
      if (!destination) {
        setStatus("Cannot determine the destination folder for this context command.");
        return;
      }
      await runExtractRef.current(
        {
          output_dir: destination,
          overwrite: "ask",
          selected_only: false,
          create_archive_folder: action === "extract-to",
        },
        destination,
      );
    },
    [openArchive, reportError, setStatus],
  );
  contextCommandRef.current = handleContextCommand;

  const runCreate = useCallback(
    async (result: CreateModalResult): Promise<void> => {
      if (result.paths.length === 0) {
        setStatus("Select files or folders to add.");
        return;
      }
      let output = result.output.trim();
      const parent = parentDirectory(result.paths[0]);
      if (!/[\\/]/.test(output) && parent) output = joinPath([parent, output]);
      const jobId = beginJob("Creating archive…");
      const optionsFor = (value: string): CreateOptions => ({
        paths: result.paths,
        output,
        format: result.format,
        compression_level: result.level,
        password: value || result.password,
        split_volumes: result.split_volumes,
        append: result.append,
        prefix: result.prefix,
        job_id: jobId,
      });
      try {
        const message = await withPasswordRetry((value) => createArchive(optionsFor(value)));
        if (message === null) {
          finishJob("Archive creation cancelled.");
          return;
        }
        finishJob(message || `Created ${archiveName(output)}`);
        const sameWindow = !archivePathRef.current || archivePathRef.current === output;
        await openArchive(output);
        if (sameWindow && result.prefix) setCurrentPath(pathParts(result.prefix));
      } catch (error) {
        currentJobIdRef.current = null;
        setModal(null);
        reportError("Archive creation failed", error);
      }
    },
    [applyPassword, beginJob, finishJob, openArchive, reportError, setStatus, withPasswordRetry],
  );

  const runTest = useCallback(async (): Promise<void> => {
    const archive = archivePathRef.current;
    if (!archive) {
      setStatus("No archive opened.");
      return;
    }
    const jobId = beginJob("Testing archive…");
    try {
      const report = await withPasswordRetry((value) => testArchive(archive, value, jobId));
      finishJob(report ? (report.ok ? "Test completed successfully." : "Test found errors.") : "Test cancelled.");
      if (report) setModal({ kind: "test", report });
    } catch (error) {
      currentJobIdRef.current = null;
      setModal(null);
      reportError("Test failed", error);
    }
  }, [beginJob, finishJob, reportError, setStatus, withPasswordRetry]);

  const runArchivePassword = useCallback(
    async (newPassword: string): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) {
        setStatus("No archive opened.");
        return;
      }
      setModal(null);
      const jobId = beginJob("Protecting archive…");
      try {
        const message = await withPasswordRetry((oldPassword) =>
          setArchivePassword(archive, oldPassword, newPassword, jobId),
        );
        if (message === null) {
          finishJob("Archive password change cancelled.");
          return;
        }
        applyPassword(newPassword);
        finishJob(message);
        await loadEntries(archive);
      } catch (error) {
        currentJobIdRef.current = null;
        setModal(null);
        reportError("Could not update archive password", error);
      }
    },
    [applyPassword, beginJob, finishJob, loadEntries, reportError, setStatus, withPasswordRetry],
  );

  const runViewEntry = useCallback(
    async (entry: FileEntry): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) return;
      setStatus(`Opening ${entryName(entry)}…`);
      try {
        const preview = await withPasswordRetry((value) => viewFile(archive, entry.path, value));
        if (preview) setModal({ kind: "view", preview, name: entryName(entry), entry });
      } catch (error) {
        reportError("Could not view file", error);
      }
    },
    [reportError, setStatus, withPasswordRetry],
  );

  const runOpenExternal = useCallback(
    async (entry: FileEntry): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) return;
      setStatus(`Opening ${entryName(entry)} with the default app…`);
      try {
        const opened = await withPasswordRetry((value) => openEntry(archive, entry.path, value));
        if (opened) setStatus(`Opened ${entryName(entry)} with default app.`);
      } catch (error) {
        reportError("Could not open file", error);
      }
    },
    [reportError, setStatus, withPasswordRetry],
  );

  const runOpenEntry = useCallback(
    async (entry: FileEntry): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) return;

      // Nested archives stay inside InRar instead of launching another window.
      if (iconForName(entryName(entry)) === "archive") {
        setStatus(`Opening ${entryName(entry)} inside InRar…`);
        try {
          const extracted = await withPasswordRetry((value) =>
            extractEntry(archive, entry.path, value),
          );
          if (!extracted) return;
          await openNestedArchive(extracted);
          setStatus(`Opened nested archive ${entryName(entry)}.`);
        } catch (error) {
          reportError("Could not open nested archive", error);
        }
        return;
      }

      // Text and images use the built-in viewer; everything else keeps the
      // normal default-app behaviour instead of spawning a new InRar window.
      await runViewEntry(entry);
    },
    [openNestedArchive, reportError, runViewEntry, setStatus, withPasswordRetry],
  );

  const runCopy = useCallback(async (): Promise<void> => {
    const archive = archivePathRef.current;
    if (!archive) return;
    if (selectedEntries.length === 0) {
      setStatus("Select entries to copy.");
      return;
    }
    const paths = selectedEntries.map((entry) => entry.path);
    const jobId = beginJob("Preparing files to copy…");
    try {
      const message = await withPasswordRetry((value) =>
        copyEntriesToClipboard(archive, paths, value, jobId),
      );
      finishJob(message || `Copied ${paths.length} entry(ies) to the clipboard.`);
    } catch (error) {
      currentJobIdRef.current = null;
      setModal(null);
      reportError("Copy failed", error);
    }
  }, [beginJob, finishJob, reportError, selectedEntries, setStatus, withPasswordRetry]);


  const runDelete = useCallback(async (): Promise<void> => {
    const archive = archivePathRef.current;
    if (!archive) return;
    if (selectedEntries.length === 0) {
      setStatus("Select entries to delete.");
      return;
    }
    const paths = selectedEntries.map((entry) => entry.path);
    const jobId = beginJob("Deleting…");
    try {
      const message = await withPasswordRetry((value) => deleteEntries(archive, paths, value, jobId));
      if (message === null) {
        finishJob("Delete cancelled.");
        return;
      }
      finishJob(message);
      await loadEntries(archive);
      setStatus(`Deleted ${paths.length} entry(ies).`);
    } catch (error) {
      currentJobIdRef.current = null;
      setModal(null);
      reportError("Delete failed", error);
    }
  }, [beginJob, finishJob, loadEntries, reportError, selectedEntries, setStatus, withPasswordRetry]);

  const runRename = useCallback(
    async (name: string): Promise<void> => {
      const archive = archivePathRef.current;
      const row = selectedRows[0];
      if (!archive || !row || row.kind === "parent") return;
      const from = row.kind === "folder" ? row.path : row.entry?.path ?? row.path;
      const parts = pathParts(from);
      if (parts.length === 0) return;
      parts[parts.length - 1] = name;
      const to = joinPath(parts) + (row.kind === "folder" ? "/" : "");
      const jobId = beginJob("Renaming…");
      try {
        const message = await withPasswordRetry((value) => renameEntry(archive, from, to, value, jobId));
        if (message === null) {
          finishJob("Rename cancelled.");
          return;
        }
        finishJob(message);
        await loadEntries(archive);
        setStatus(`Renamed to ${name}.`);
      } catch (error) {
        currentJobIdRef.current = null;
        setModal(null);
        reportError("Rename failed", error);
      }
    },
    [beginJob, finishJob, loadEntries, reportError, selectedRows, setStatus, withPasswordRetry],
  );

  const runFindAll = useCallback(async (): Promise<void> => {
    const archive = archivePathRef.current;
    const query = findQuery.trim();
    if (!archive || !query) {
      setStatus("Type a name to search for.");
      return;
    }
    try {
      const found = await withPasswordRetry((value) => findEntries(archive, query, value));
      if (found) setModal({ kind: "findResults", entries: found, query });
    } catch (error) {
      reportError("Find failed", error);
    }
  }, [findQuery, reportError, withPasswordRetry]);

  const showInfo = useCallback(
    async (mode: "info" | "properties"): Promise<void> => {
      const archive = archivePathRef.current;
      if (!archive) return;
      setStatus("Reading archive information…");
      try {
        const details = await withPasswordRetry((value) => archiveInfo(archive, value));
        if (details) {
          setInfo(details);
          setModal({ kind: "info", info: details, mode });
        }
      } catch (error) {
        reportError("Could not read archive information", error);
      }
    },
    [reportError, setStatus, withPasswordRetry],
  );

  const focusFind = useCallback((): void => {
    findInputRef.current?.focus();
    findInputRef.current?.select();
  }, []);

  const handleOpenRow = useCallback(
    (row: Row): void => {
      if (row.kind === "parent") {
        if (currentPath.length === 0) {
          navigateBack();
          return;
        }
        setCurrentPath((current) => current.slice(0, -1));
        setSelectedKeys(new Set());
        setFindQuery("");
        setStatus("Archive root");
      } else if (row.kind === "folder") {
        setCurrentPath((current) => [...current, row.name]);
        setSelectedKeys(new Set());
        setFindQuery("");
        setStatus(`Viewing ${joinPath([...currentPath, row.name])}`);
      } else if (row.entry) {
        void runOpenEntry(row.entry);
      }
    },
    [currentPath, navigateBack, runOpenEntry, setStatus],
  );

  const handleContextAction = useCallback(
    (action: RowAction, row: Row): void => {
      if (row.kind === "parent") return;
      if (!selectedKeys.has(row.key)) setSelectedKeys(new Set([row.key]));
      switch (action) {
        case "extract":
          setModal({ kind: "extract" });
          break;
        case "view":
          if (row.entry) {
            if (iconForName(entryName(row.entry)) === "archive") void runOpenEntry(row.entry);
            else void runViewEntry(row.entry);
          }
          break;
        case "openExternal":
          if (row.entry) void runOpenExternal(row.entry);
          break;
        case "copy":
          void runCopy();
          break;
        case "delete":
          void runDelete();
          break;
        case "rename":
          setModal({
            kind: "rename",
            from: row.kind === "folder" ? row.path : row.entry?.path ?? row.path,
          });
          break;
        case "properties":
          void showInfo("properties");
          break;
        case "open": {
          const archive = archivePathRef.current;
          if (archive) {
            void openPath(parentDirectory(archive) || archive).catch((error: unknown) =>
              reportError("Could not open folder", error),
            );
          }
          break;
        }
      }
    },
    [reportError, runCopy, runDelete, runOpenEntry, runOpenExternal, runViewEntry, selectedKeys, showInfo],
  );

  const handleAction = useCallback(
    (action: AppAction, path?: string): void => {
      const archive = archivePathRef.current;
      switch (action) {
        case "open":
          if (path) void openArchive(path);
          else openArchiveDialog();
          break;
        case "openContaining":
          if (archive) {
            void openPath(parentDirectory(archive) || archive).catch((error: unknown) =>
              reportError("Could not open folder", error),
            );
          }
          break;
        case "create":
          setModal({ kind: "create" });
          break;
        case "add":
          setModal({ kind: "create", addToExisting: true });
          break;
        case "extract":
          setModal({ kind: "extract" });
          break;
        case "extractHere":
          if (archive) {
            void runExtract(
              {
                output_dir: parentDirectory(archive),
                overwrite: "ask",
                selected_only: selectedEntries.length > 0,
                create_archive_folder: false,
              },
              parentDirectory(archive),
            );
          }
          break;
        case "extractSelected":
          if (selectedEntries.length > 0) setModal({ kind: "extract" });
          break;
        case "test":
          void runTest();
          break;
        case "properties":
          void showInfo("properties");
          break;
        case "info":
          void showInfo("info");
          break;
        case "password":
          setModal({
            kind: "password",
            reason: "Set the password used to open, extract and create archives.",
          });
          break;
        case "archivePassword":
          setModal({ kind: "archivePassword", encrypted: !!info?.encrypted });
          break;
        case "clearPassword":
          applyPassword("");
          setStatus("Password cleared.");
          break;
        case "exit":
          windowAction("close");
          break;
        case "view":
          if (selectedRows.length === 1 && selectedRows[0].entry) {
            const entry = selectedRows[0].entry;
            if (iconForName(entryName(entry)) === "archive") void runOpenEntry(entry);
            else void runViewEntry(entry);
          }
          break;
        case "openExternal":
          if (selectedRows.length === 1 && selectedRows[0].entry) void runOpenExternal(selectedRows[0].entry);
          break;
        case "copy":
          void runCopy();
          break;
        case "delete":
          void runDelete();
          break;
        case "rename":
          if (selectedRows[0]) {
            setModal({
              kind: "rename",
              from:
                selectedRows[0].kind === "folder"
                  ? selectedRows[0].path
                  : selectedRows[0].entry?.path ?? selectedRows[0].path,
            });
          }
          break;
        case "find":
          focusFind();
          break;
        case "findAll":
          void runFindAll();
          break;
        case "comment":
          if (info) setModal({ kind: "comment", comment: info.comment, path: info.path });
          else {
            void archiveInfo(archive ?? "", passwordRef.current)
              .then((details) => {
                setInfo(details);
                setModal({ kind: "comment", comment: details.comment, path: details.path });
              })
              .catch((error: unknown) => reportError("Could not read comment", error));
          }
          break;
        case "sfx":
          setModal({
            kind: "notice",
            title: "Create SFX",
            message:
              "SFX creation is not provided by the current backend. Create a normal archive with Add, then use an SFX-capable tool if you need a self-extracting executable.",
          });
          break;
        case "virus":
          setModal({
            kind: "notice",
            title: "Virus Scan",
            message:
              "No virus-scan engine is connected to this build. Extract the archive to a temporary folder and scan it with your antivirus software.",
          });
          break;
        case "wizard":
          setModal({ kind: "create" });
          break;
        case "favoriteAdd":
          if (archive) {
            setFavorites((current) =>
              current.includes(archive) ? current : [archive, ...current].slice(0, 20),
            );
            setStatus("Added to favorites.");
          }
          break;
        case "favoriteRemove":
          if (archive) {
            setFavorites((current) => current.filter((item) => item !== archive));
            setStatus("Removed from favorites.");
          }
          break;
        case "settings":
          setModal({ kind: "settings" });
          break;
        case "themeLight":
          setTheme("light");
          break;
        case "themeDark":
          setTheme("dark");
          break;
        case "saveSettings":
          setStatus("Settings saved on this device.");
          break;
        case "resetSettings":
          setTheme("light");
          setRecent([]);
          setFavorites([]);
          setStatus("Preferences reset.");
          break;
        case "clearRecent":
          setRecent([]);
          setStatus("Recent list cleared.");
          break;
        case "clearFavorites":
          setFavorites([]);
          setStatus("Favorites cleared.");
          break;
        case "help":
          setModal({
            kind: "notice",
            title: "InRar Help",
            message:
              "Open an archive with Ctrl+O or drag it onto the window. Double-click folders to browse them, nested archives to open them inside InRar, and files to view them. Use Ctrl+C to copy selected files so you can paste them into any folder, Ctrl+E to extract, F5 to refresh and Delete to remove selected entries.",
          });
          break;
        case "about":
          setModal({ kind: "about" });
          break;
        case "refresh":
          if (archive) void loadEntries().catch((error: unknown) => reportError("Could not refresh", error));
          break;
      }
    },
    [
      applyPassword,
      focusFind,
      info,
      loadEntries,
      openArchive,
      openArchiveDialog,
      reportError,
      runCopy,
      runDelete,
      runExtract,
      runFindAll,
      runOpenEntry,
      runOpenExternal,
      runTest,
      runViewEntry,
      selectedEntries,
      selectedRows,
      setStatus,
      showInfo,
      windowAction,
    ],
  );

  // Global shortcuts; input fields keep their own editing shortcuts.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      const target = event.target as HTMLElement | null;
      const typing =
        !!target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      if (event.key === "Escape") {
        if (modalRef.current?.kind === "password") handlePasswordCancel();
        else if (modalRef.current?.kind === "progress") handleProgressCancel();
        else if (modalRef.current) closeModal();
        else if (findQuery) setFindQuery("");
        return;
      }
      if (typing) return;

      if (event.key === "F5") {
        event.preventDefault();
        if (archivePathRef.current) {
          void loadEntries().catch((error: unknown) => reportError("Could not refresh", error));
        }
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "o") {
        event.preventDefault();
        openArchiveDialog();
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "e") {
        event.preventDefault();
        if (archivePathRef.current) setModal({ kind: "extract" });
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        focusFind();
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "c") {
        event.preventDefault();
        if (selectedEntries.length > 0) void runCopy();
      } else if (event.key === "Delete" && selectedEntries.length > 0) {
        event.preventDefault();
        void runDelete();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    closeModal,
    findQuery,
    focusFind,
    handlePasswordCancel,
    handleProgressCancel,
    loadEntries,
    openArchiveDialog,
    reportError,
    runCopy,
    runDelete,
    selectedEntries.length,
  ]);

  const handleDragOver = (event: ReactDragEvent<HTMLDivElement>): void => {
    if (!event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    setDragActive(true);
  };

  const handleDragLeave = (event: ReactDragEvent<HTMLDivElement>): void => {
    if (event.currentTarget === event.target) setDragActive(false);
  };

  const handleDrop = (event: ReactDragEvent<HTMLDivElement>): void => {
    event.preventDefault();
    setDragActive(false);
    const file = Array.from(event.dataTransfer.files)[0] as (File & { path?: string }) | undefined;
    if (file?.path) void openArchive(file.path);
    else setStatus("Drop an archive file to open it.");
  };

  const pathDisplay = archivePath
    ? `${archiveName(archivePath)}${currentPath.length > 0 ? `\\${currentPath.join("\\")}` : ""}`
    : "No archive opened";

  return (
    <div className="app-root" onDragOver={handleDragOver} onDragLeave={handleDragLeave} onDrop={handleDrop}>
      <header
        className="titlebar"
        data-tauri-drag-region=""
        onDoubleClick={(event) => {
          if (!(event.target as HTMLElement).closest(".titlebar-controls")) windowAction("toggleMaximize");
        }}
      >
        <div className="titlebar-left" data-tauri-drag-region="">
          <div className="app-icon-badge" aria-hidden="true" />
          <span className="titlebar-title" data-tauri-drag-region="">
            {archivePath ? `${archiveName(archivePath)} - InRar` : "InRar"}
          </span>
        </div>
        <div className="titlebar-controls">
          <button type="button" title="Minimize" aria-label="Minimize" onClick={() => windowAction("minimize")}>
            <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10"/></svg>
          </button>
          <button
            type="button"
            title="Maximize"
            aria-label="Maximize"
            onClick={() => windowAction("toggleMaximize")}
          >
            <svg viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9"/></svg>
          </button>
          <button
            type="button"
            className="close"
            title="Close"
            aria-label="Close"
            onClick={() => windowAction("close")}
          >
            <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10"/></svg>
          </button>
        </div>
      </header>

      <MenuBar
        hasArchive={!!archivePath}
        hasSelection={selectedRows.length > 0}
        hasSingleFile={selectedRows.length === 1 && selectedRows[0].kind === "file"}
        isFavorite={!!archivePath && favorites.includes(archivePath)}
        theme={theme}
        recent={recent}
        favorites={favorites}
        onAction={handleAction}
      />

      <Toolbar
        hasArchive={!!archivePath}
        hasSelection={selectedRows.length > 0}
        hasSingleFile={selectedRows.length === 1 && selectedRows[0].kind === "file"}
        onAction={handleAction}
      />

      <div className="pathbar">
        <button
          className="up-btn"
          type="button"
          title="Back to parent archive"
          aria-label="Back to parent archive"
          disabled={archiveStack.length === 0}
          onClick={navigateBack}
        >
          <Icon name="back" className="up-icon" />
        </button>
        <button
          className="up-btn"
          type="button"
          title="Up one level"
          aria-label="Up one level"
          disabled={currentPath.length === 0 && archiveStack.length === 0}
          onClick={() => handleOpenRow({ key: "parent", kind: "parent", name: "..", path: ".." })}
        >
          <Icon name="up" className="up-icon" />
        </button>
        <input
          className="path-display"
          type="text"
          value={pathDisplay}
          readOnly
          title={pathDisplay}
          aria-label="Current archive path"
        />
        <Icon name="find" className="find-icon" />
        <input
          ref={findInputRef}
          className="find-input"
          type="search"
          value={findQuery}
          placeholder="Find in folder"
          aria-label="Find in current folder"
          onChange={(event) => setFindQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void runFindAll();
          }}
        />
      </div>

      <FileTable
        rows={rows}
        selectedKeys={selectedKeys}
        sortKey={sortKey}
        sortAsc={sortAsc}
        hasArchive={!!archivePath}
        onSort={(key) => {
          if (key === sortKey) setSortAsc((current) => !current);
          else {
            setSortKey(key);
            setSortAsc(true);
          }
        }}
        onSelect={setSelectedKeys}
        onOpenRow={handleOpenRow}
        onContextAction={handleContextAction}
      />

      <StatusBar
        message={statusText}
        selectedCount={selectedEntries.length}
        selectedSize={selectedSize}
        fileCount={fileCount}
        folderCount={folderCount}
        archiveSize={info?.file_size ?? 0}
        hasPassword={password.length > 0}
        onPasswordClick={() => setModal({ kind: "password", reason: "Set or change the archive password." })}
      />

      <Modals
        modal={modal}
        progress={progress}
        archivePath={archivePath}
        currentFolder={joinPath(currentPath)}
        hasSelection={selectedRows.length > 0}
        theme={theme}
        onClose={closeModal}
        onError={setStatus}
        onExtractConfirm={(result) => void runExtract(result)}
        onCreateConfirm={(result) => void runCreate(result)}
        onPasswordConfirm={handlePasswordConfirm}
        onPasswordCancel={handlePasswordCancel}
        onPasswordClear={handlePasswordClear}
        onArchivePasswordConfirm={(value) => void runArchivePassword(value)}
        onOpenExternal={() => {
          const current = modalRef.current;
          setModal(null);
          if (current?.kind === "view") void runOpenExternal(current.entry);
        }}
        onProgressCancel={handleProgressCancel}
        onFindResultOpen={(entry) => {
          setModal(null);
          setCurrentPath(pathParts(entry.path).slice(0, -1));
          setSelectedKeys(new Set([`file:${entry.path}`]));
          setFindQuery("");
          setStatus(`Found ${entryName(entry)}`);
        }}
        onRenameConfirm={(name) => void runRename(name)}
        onAction={handleAction}
      />

      {dragActive ? <div className="drop-overlay">Drop an archive to open it</div> : null}
      <span className="sr-only" aria-live="polite">
        {statusText}
      </span>
      <span className="sr-only">{formatBytes(selectedSize)}</span>
    </div>
  );
}
