import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface FileEntry {
    name: string;
    path: string;
    size: number;
    compressed_size: number;
    method: string;
    modified?: string;
    crc32?: string;
}

interface ArchiveInfo {
    path: string;
    format: string;
    file_size: number;
    entries: number;
    total_size: number;
    packed_size: number;
    ratio: number;
}

type SortKey = "name" | "size" | "packed" | "type" | "modified" | "crc";

interface Row {
    kind: "folder" | "file" | "parent";
    name: string;
    entry?: FileEntry;
}

const appWindow = getCurrentWindow();

let currentArchive: string | null = null;
let lastArchive: string | null = null;
let archiveEntries: FileEntry[] = [];
let currentPath: string[] = [];
let selectedKey: string | null = null;
let sortKey: SortKey = "name";
let sortAsc = true;
let findQuery = "";
let password = "";
let filesToAdd: string[] = [];

function byId<T extends HTMLElement>(id: string): T {
    return document.getElementById(id) as T;
}

function setStatus(message: string) {
    byId("statusText").textContent = message;
}

function formatBytes(bytes: number): string {
    if (bytes === 0) return "0 B";
    const k = 1024;
    const sizes = ["B", "KB", "MB", "GB", "TB"];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(2)) + " " + sizes[i];
}

function archiveName(path: string): string {
    return path.split(/[\\/]/).pop() ?? path;
}

function updateTitle() {
    const title = currentArchive
        ? `${archiveName(currentArchive)} (evaluation copy)`
        : "InRar";
    byId("windowTitle").textContent = title;
    document.title = title;
}

function updatePathDisplay() {
    const display = byId("pathDisplay");
    if (!currentArchive) {
        display.textContent = "No archive opened";
        byId<HTMLButtonElement>("upBtn").disabled = true;
        return;
    }
    let location = archiveName(currentArchive);
    if (currentPath.length > 0) {
        location += "\\" + currentPath.join("\\");
    }
    display.textContent = location;
    byId<HTMLButtonElement>("upBtn").disabled = currentPath.length === 0;
}

function updateLockState() {
    const btn = byId<HTMLButtonElement>("lockBtn");
    btn.classList.toggle("locked", password.length > 0);
    btn.title = password.length > 0 ? "Password set" : "Set password";
}

function pathParts(path: string): string[] {
    return path.replace(/\\/g, "/").split("/").filter(Boolean);
}

function isDirectoryEntry(entry: FileEntry): boolean {
    return /[\\/]$/.test(entry.path);
}

function typeLabel(row: Row): string {
    if (row.kind === "folder") return "Folder";
    if (row.kind === "parent") return "";
    const name = row.name;
    const dot = name.lastIndexOf(".");
    if (dot <= 0 || dot === name.length - 1) return "File";
    return name.slice(dot + 1).toUpperCase() + " File";
}

function visibleRows(): Row[] {
    const folders = new Map<string, Row>();
    const files: Row[] = [];

    for (const entry of archiveEntries) {
        const parts = pathParts(entry.path);
        if (parts.length <= currentPath.length) continue;

        const prefixMatches = currentPath.every((segment, index) => parts[index] === segment);
        if (!prefixMatches) continue;

        if (parts.length > currentPath.length + 1) {
            const folderName = parts[currentPath.length];
            if (!folders.has(folderName)) {
                folders.set(folderName, { kind: "folder", name: folderName });
            }
        } else if (isDirectoryEntry(entry)) {
            const folderName = parts[parts.length - 1];
            if (!folders.has(folderName)) {
                folders.set(folderName, { kind: "folder", name: folderName });
            }
        } else {
            files.push({ kind: "file", name: parts[parts.length - 1], entry });
        }
    }

    const query = findQuery.trim().toLowerCase();
    const filterRow = (row: Row) => !query || row.name.toLowerCase().includes(query);

    const folderRows = [...folders.values()].filter(filterRow).sort(compareRows);
    const fileRows = files.filter(filterRow).sort(compareRows);

    const rows: Row[] = [];
    if (currentPath.length > 0) {
        rows.push({ kind: "parent", name: ".." });
    }
    rows.push(...folderRows, ...fileRows);
    return rows;
}

function compareRows(a: Row, b: Row): number {
    const direction = sortAsc ? 1 : -1;

    if (a.kind === "folder" && b.kind !== "folder") return -1;
    if (a.kind !== "folder" && b.kind === "folder") return 1;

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
            result = a.name.localeCompare(b.name);
    }

    if (result === 0) {
        result = a.name.localeCompare(b.name);
    }
    return result * direction;
}

function rowKey(row: Row): string {
    if (row.kind === "folder") return `dir:${currentPath.join("/")}/${row.name}`;
    if (row.kind === "parent") return "parent";
    return `file:${row.entry?.path ?? row.name}`;
}

function createIcon(symbolId: string, className: string): SVGSVGElement {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("class", className);
    const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
    use.setAttribute("href", `#${symbolId}`);
    svg.appendChild(use);
    return svg;
}

function renderFileList() {
    const tbody = byId("fileTableBody");
    tbody.innerHTML = "";
    const rows = visibleRows();

    for (const row of rows) {
        const tr = document.createElement("tr");
        const key = rowKey(row);
        if (key === selectedKey) {
            tr.classList.add("selected");
        }

        const nameCell = document.createElement("td");
        const nameWrap = document.createElement("div");
        nameWrap.className = "name-cell";
        if (row.kind !== "parent") {
            nameWrap.appendChild(createIcon(row.kind === "folder" ? "i-folder" : "i-file", "row-icon"));
        }
        const nameText = document.createElement("span");
        nameText.className = "name-text";
        nameText.textContent = row.name;
        nameWrap.appendChild(nameText);
        nameCell.appendChild(nameWrap);
        tr.appendChild(nameCell);

        const size = document.createElement("td");
        size.className = "num";
        size.textContent = row.entry ? formatBytes(row.entry.size) : "";
        tr.appendChild(size);

        const packed = document.createElement("td");
        packed.className = "num";
        packed.textContent = row.entry ? formatBytes(row.entry.compressed_size) : "";
        tr.appendChild(packed);

        const type = document.createElement("td");
        type.textContent = typeLabel(row);
        tr.appendChild(type);

        const modified = document.createElement("td");
        modified.textContent = row.entry?.modified ?? "";
        tr.appendChild(modified);

        const crc = document.createElement("td");
        crc.textContent = row.entry?.crc32 ?? "";
        tr.appendChild(crc);

        tr.addEventListener("click", () => {
            selectedKey = key;
            for (const other of tbody.querySelectorAll("tr.selected")) {
                other.classList.remove("selected");
            }
            tr.classList.add("selected");
        });

        if (row.kind === "parent") {
            tr.addEventListener("dblclick", goUp);
        } else if (row.kind === "folder") {
            tr.addEventListener("dblclick", () => enterFolder(row.name));
        } else {
            tr.addEventListener("dblclick", () => handleAction("view", "View"));
        }

        tbody.appendChild(tr);
    }

    if (rows.length === 0) {
        const tr = document.createElement("tr");
        tr.className = "empty-row";
        const td = document.createElement("td");
        td.colSpan = 6;
        td.textContent = currentArchive
            ? "This archive contains no entries."
            : "Open an archive to see its contents.";
        tr.appendChild(td);
        tbody.appendChild(tr);
    }

    updateTotals(rows);
    updateSortIndicators();
}

function updateTotals(rows: Row[]) {
    const folderCount = rows.filter((row) => row.kind === "folder").length;
    const files = rows.filter((row) => row.kind === "file");
    const bytes = files.reduce((sum, row) => sum + (row.entry?.size ?? 0), 0);
    byId("statusTotals").textContent =
        `Total ${folderCount} folder(s), ${files.length} file(s), ${bytes.toLocaleString("en-US")} bytes`;
}

function updateSortIndicators() {
    const headers = document.querySelectorAll<HTMLTableCellElement>("#fileTable th.sortable");
    for (const header of headers) {
        header.classList.remove("sort-asc", "sort-desc");
        if (header.dataset.sort === sortKey) {
            header.classList.add(sortAsc ? "sort-asc" : "sort-desc");
        }
    }
}

function enterFolder(name: string) {
    currentPath.push(name);
    findQuery = "";
    byId<HTMLInputElement>("findInput").value = "";
    selectedKey = null;
    updatePathDisplay();
    renderFileList();
    setStatus(`Viewing ${currentPath.join("\\")}`);
}

function goUp() {
    if (currentPath.length === 0) return;
    currentPath.pop();
    selectedKey = null;
    updatePathDisplay();
    renderFileList();
    setStatus(currentPath.length === 0 ? "Archive root" : `Viewing ${currentPath.join("\\")}`);
}

async function loadArchive() {
    if (!currentArchive) {
        updatePathDisplay();
        renderFileList();
        updateTitle();
        return;
    }

    setStatus("Reading archive...");
    try {
        const entries = await invoke<FileEntry[]>("list_archive", {
            path: currentArchive,
            password,
        });
        archiveEntries = entries;
        lastArchive = currentArchive;
        renderFileList();
        updatePathDisplay();
        updateTitle();
        setStatus(`Opened ${archiveName(currentArchive)} (${entries.length} entries)`);
    } catch (e) {
        archiveEntries = [];
        renderFileList();
        updatePathDisplay();
        updateTitle();
        const message = String(e);
        setStatus(`Error: ${message}`);
        if (/password|encrypt/i.test(message)) {
            setStatus("This archive is password protected. Use Options > Set Password.");
            openPasswordModal();
        }
    }
}

async function openArchiveDialog() {
    const selected = await open({
        multiple: false,
        filters: [
            {
                name: "Archives",
                extensions: ["zip", "zipx", "rar", "7z", "tar", "gz", "xz", "bz2", "zst", "tgz", "txz", "tbz2", "tzst"],
            },
            { name: "All Files", extensions: ["*"] },
        ],
    });

    if (!selected || Array.isArray(selected)) return;

    currentArchive = selected;
    currentPath = [];
    selectedKey = null;
    findQuery = "";
    byId<HTMLInputElement>("findInput").value = "";
    await loadArchive();
}

async function extractArchive() {
    if (!currentArchive) {
        setStatus("No archive opened");
        return;
    }

    const selected = await open({ directory: true, multiple: false });
    if (!selected || Array.isArray(selected)) return;

    setStatus("Extracting...");
    try {
        await invoke("extract_archive", {
            archivePath: currentArchive,
            outputDir: selected,
            password,
        });
        setStatus(`Extracted to ${selected}`);
    } catch (e) {
        setStatus(`Error: ${e}`);
    }
}

async function extractHere() {
    if (!currentArchive) {
        setStatus("No archive opened");
        return;
    }

    const match = currentArchive.match(/^(.*)[\\/][^\\/]+$/);
    if (!match) {
        setStatus("Cannot determine the destination folder");
        return;
    }

    const outputDir = match[1];
    setStatus("Extracting...");
    try {
        await invoke("extract_archive", {
            archivePath: currentArchive,
            outputDir,
            password,
        });
        setStatus(`Extracted to ${outputDir}`);
    } catch (e) {
        setStatus(`Error: ${e}`);
    }
}

async function testArchive() {
    if (!currentArchive) {
        setStatus("No archive opened");
        return;
    }

    setStatus("Testing archive...");
    try {
        const info = await invoke<ArchiveInfo>("archive_info", {
            path: currentArchive,
            password,
        });
        setStatus(`Test OK: ${info.entries} entries, ${formatBytes(info.total_size)}`);
    } catch (e) {
        setStatus(`Test failed: ${e}`);
    }
}

async function showProperties() {
    if (!currentArchive) {
        setStatus("No archive opened");
        return;
    }

    setStatus("Reading archive properties...");
    try {
        const info = await invoke<ArchiveInfo>("archive_info", {
            path: currentArchive,
            password,
        });
        byId("propName").textContent = archiveName(info.path);
        byId("propFormat").textContent = info.format;
        byId("propFileSize").textContent = formatBytes(info.file_size);
        byId("propEntries").textContent = String(info.entries);
        byId("propTotalSize").textContent = formatBytes(info.total_size);
        byId("propPackedSize").textContent = formatBytes(info.packed_size);
        byId("propRatio").textContent = `${info.ratio.toFixed(1)}%`;
        byId("propPath").textContent = info.path;

        byId("propsModal").hidden = false;
        setStatus("Ready");
    } catch (e) {
        setStatus(`Error: ${e}`);
    }
}

const createExtensions: Record<string, string[]> = {
    zip: ["zip"],
    "7z": ["7z"],
    tar: ["tar"],
    "tar.gz": ["tar.gz", "tgz"],
    "tar.xz": ["tar.xz", "txz"],
    "tar.bz2": ["tar.bz2", "tbz2"],
    "tar.zst": ["tar.zst", "tzst"],
};

function updateSelectedFiles() {
    const list = byId("selectedFiles");
    list.textContent = filesToAdd.length === 0 ? "No files selected" : filesToAdd.join("\n");
}

function openCreateModal() {
    updateSelectedFiles();
    byId<HTMLInputElement>("createPassword").value = password;
    byId("createModal").hidden = false;
}

async function pickFiles() {
    const selected = await open({ multiple: true, directory: false });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    for (const path of paths) {
        if (!filesToAdd.includes(path)) filesToAdd.push(path);
    }
    updateSelectedFiles();
}

async function pickFolder() {
    const selected = await open({ multiple: true, directory: true });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    for (const path of paths) {
        if (!filesToAdd.includes(path)) filesToAdd.push(path);
    }
    updateSelectedFiles();
}

async function createArchive() {
    if (filesToAdd.length === 0) {
        setStatus("No files selected to add");
        return;
    }

    const format = byId<HTMLSelectElement>("formatSelect").value;
    const level = parseInt(byId<HTMLSelectElement>("compressionLevel").value, 10);
    const createPassword = byId<HTMLInputElement>("createPassword").value;
    const extensions = createExtensions[format] ?? ["zip"];

    let filePath = await save({
        filters: [{ name: "Archive", extensions }],
    });
    if (!filePath) return;

    const extension = extensions[0];
    if (!filePath.toLowerCase().endsWith(`.${extension}`)) {
        filePath += `.${extension}`;
    }

    if (createPassword) {
        password = createPassword;
        updateLockState();
    }

    if (format.startsWith("tar") && createPassword) {
        setStatus("TAR formats do not support passwords; creating without encryption...");
    } else {
        setStatus("Creating archive...");
    }

    try {
        await invoke("create_archive", {
            paths: filesToAdd,
            output: filePath,
            format,
            compressionLevel: level,
            password: createPassword,
        });

        byId("createModal").hidden = true;
        filesToAdd = [];
        currentArchive = filePath;
        currentPath = [];
        selectedKey = null;
        findQuery = "";
        byId<HTMLInputElement>("findInput").value = "";
        await loadArchive();
        setStatus(`Created ${filePath}`);
    } catch (e) {
        setStatus(`Error: ${e}`);
    }
}

function openPasswordModal() {
    byId<HTMLInputElement>("passwordInput").value = password;
    byId("passwordModal").hidden = false;
    byId<HTMLInputElement>("passwordInput").focus();
}

function savePassword() {
    password = byId<HTMLInputElement>("passwordInput").value;
    updateLockState();
    byId("passwordModal").hidden = true;
    setStatus(password ? "Password set" : "Password cleared");

    if (currentArchive) {
        void loadArchive();
    }
}

function closeVisibleModals(): boolean {
    const modals = ["passwordModal", "createModal", "aboutModal", "propsModal"];
    for (const id of modals) {
        const modal = byId(id);
        if (!modal.hidden) {
            modal.hidden = true;
            return true;
        }
    }
    return false;
}

function toggleFind() {
    const input = byId<HTMLInputElement>("findInput");
    if (input.hidden) {
        input.hidden = false;
        input.focus();
    } else {
        input.hidden = true;
        findQuery = "";
        input.value = "";
        renderFileList();
    }
}

function handleAction(action: string, label?: string) {
    const name = (label ?? action.charAt(0).toUpperCase() + action.slice(1)).replace(/…$/, "");
    switch (action) {
        case "open":
            void openArchiveDialog();
            break;
        case "recent":
            if (!lastArchive) {
                setStatus("No recent archive");
                break;
            }
            currentArchive = lastArchive;
            currentPath = [];
            selectedKey = null;
            findQuery = "";
            byId<HTMLInputElement>("findInput").value = "";
            void loadArchive();
            break;
        case "create":
        case "add":
            openCreateModal();
            break;
        case "extract":
            void extractArchive();
            break;
        case "extract-here":
            void extractHere();
            break;
        case "test":
            void testArchive();
            break;
        case "props":
        case "info":
            void showProperties();
            break;
        case "find":
            toggleFind();
            break;
        case "password":
            openPasswordModal();
            break;
        case "exit":
            void appWindow.close();
            break;
        case "about":
            byId("aboutModal").hidden = false;
            break;
        default:
            setStatus(`${name} is not implemented yet`);
            break;
    }
}

function closeMenus() {
    for (const menu of document.querySelectorAll(".menu.open")) {
        menu.classList.remove("open");
    }
}

function setupMenus() {
    const menubar = byId("menubar");

    menubar.addEventListener("click", (event) => {
        const target = event.target as HTMLElement;
        const actionButton = target.closest<HTMLButtonElement>("[data-action]");
        if (actionButton) {
            closeMenus();
            handleAction(actionButton.dataset.action ?? "", actionButton.textContent?.trim());
            return;
        }

        const title = target.closest<HTMLButtonElement>(".menu-title");
        if (title) {
            const menu = title.parentElement as HTMLElement;
            const wasOpen = menu.classList.contains("open");
            closeMenus();
            if (!wasOpen) menu.classList.add("open");
        }
    });

    document.addEventListener("click", (event) => {
        const target = event.target as HTMLElement;
        if (!target.closest(".menu")) {
            closeMenus();
        }
    });
}

function setupTitlebar() {
    byId("minimizeBtn").addEventListener("click", () => void appWindow.minimize());
    byId("maximizeBtn").addEventListener("click", () => void appWindow.toggleMaximize());
    byId("closeBtn").addEventListener("click", () => void appWindow.close());

    const titlebar = document.querySelector<HTMLElement>(".titlebar");
    titlebar?.addEventListener("dblclick", (event) => {
        const target = event.target as HTMLElement;
        if (!target.closest(".titlebar-controls")) {
            void appWindow.toggleMaximize();
        }
    });
}

function setupToolbar() {
    for (const button of document.querySelectorAll<HTMLButtonElement>(".tool-btn[data-action]")) {
        button.addEventListener("click", () => {
            handleAction(button.dataset.action ?? "", button.textContent?.trim());
        });
    }
}

function setupTable() {
    for (const header of document.querySelectorAll<HTMLTableCellElement>("#fileTable th.sortable")) {
        header.addEventListener("click", () => {
            const key = header.dataset.sort as SortKey;
            if (sortKey === key) {
                sortAsc = !sortAsc;
            } else {
                sortKey = key;
                sortAsc = true;
            }
            renderFileList();
        });
    }

    byId("upBtn").addEventListener("click", goUp);

    const findInput = byId<HTMLInputElement>("findInput");
    findInput.addEventListener("input", () => {
        findQuery = findInput.value;
        renderFileList();
    });
}

function setupModals() {
    byId("pickFilesBtn").addEventListener("click", () => void pickFiles());
    byId("pickFolderBtn").addEventListener("click", () => void pickFolder());
    byId("clearFilesBtn").addEventListener("click", () => {
        filesToAdd = [];
        updateSelectedFiles();
    });
    byId("createCancelBtn").addEventListener("click", () => {
        byId("createModal").hidden = true;
    });
    byId("createConfirmBtn").addEventListener("click", () => void createArchive());

    byId("propsCloseBtn").addEventListener("click", () => {
        byId("propsModal").hidden = true;
    });

    byId("lockBtn").addEventListener("click", openPasswordModal);
    byId("passwordCancelBtn").addEventListener("click", () => {
        byId("passwordModal").hidden = true;
    });
    byId("passwordSaveBtn").addEventListener("click", savePassword);
    byId("passwordClearBtn").addEventListener("click", () => {
        password = "";
        byId<HTMLInputElement>("passwordInput").value = "";
        updateLockState();
        byId("passwordModal").hidden = true;
        setStatus("Password cleared");
    });

    byId("aboutCloseBtn").addEventListener("click", () => {
        byId("aboutModal").hidden = true;
    });

    for (const id of ["createModal", "propsModal", "passwordModal", "aboutModal"]) {
        const modal = byId(id);
        modal.addEventListener("click", (event) => {
            if (event.target === modal) {
                modal.hidden = true;
            }
        });
    }

    document.addEventListener("keydown", (event) => {
        if (event.key !== "Escape") return;
        if (closeVisibleModals()) return;
        closeMenus();
        const input = byId<HTMLInputElement>("findInput");
        if (!input.hidden) {
            toggleFind();
        }
    });
}

function init() {
    setupTitlebar();
    setupMenus();
    setupToolbar();
    setupTable();
    setupModals();
    updateTitle();
    updatePathDisplay();
    updateLockState();
    renderFileList();
    setStatus("Ready");
}

init();
