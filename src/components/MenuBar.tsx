import { useEffect, useRef, useState } from "react";
import type { AppAction, Theme } from "../types";

type MenuEntry =
  | {
      type?: "item";
      label: string;
      action: AppAction;
      path?: string;
      shortcut?: string;
      disabled?: boolean;
      checked?: boolean;
    }
  | { type: "separator" }
  | { type: "submenu"; label: string; items: MenuEntry[]; disabled?: boolean };

interface MenuBarProps {
  hasArchive: boolean;
  hasSelection: boolean;
  hasSingleFile: boolean;
  isFavorite: boolean;
  theme: Theme;
  recent: string[];
  favorites: string[];
  onAction: (action: AppAction, path?: string) => void;
}

function item(
  label: string,
  action: AppAction,
  options: { path?: string; shortcut?: string; disabled?: boolean; checked?: boolean } = {},
): MenuEntry {
  return { label, action, ...options };
}

const separator: MenuEntry = { type: "separator" };

export function MenuBar({
  hasArchive,
  hasSelection,
  hasSingleFile,
  isFavorite,
  theme,
  recent,
  favorites,
  onAction,
}: MenuBarProps): JSX.Element {
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const barRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") setOpenMenu(null);
    };
    const onMouseDown = (event: MouseEvent): void => {
      if (!barRef.current?.contains(event.target as Node)) setOpenMenu(null);
    };
    window.addEventListener("keydown", onKeyDown);
    document.addEventListener("mousedown", onMouseDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("mousedown", onMouseDown);
    };
  }, []);

  const menus: Record<string, MenuEntry[]> = {
    File: [
      item("Open Archive…", "open", { shortcut: "Ctrl+O" }),
      {
        type: "submenu",
        label: "Recent",
        disabled: recent.length === 0,
        items: recent.map((path) => item(path, "open", { path })),
      },
      separator,
      item("Create Archive…", "create"),
      item("Add Files to Archive…", "add", { disabled: !hasArchive }),
      separator,
      item("Extract To…", "extract", { shortcut: "Ctrl+E", disabled: !hasArchive }),
      item("Extract Here", "extractHere", { disabled: !hasArchive }),
      item("Extract Selected…", "extractSelected", { disabled: !hasSelection }),
      item("Test Archive", "test", { disabled: !hasArchive }),
      separator,
      item("Properties", "properties", { disabled: !hasArchive }),
      item("Open Containing Folder", "openContaining", { disabled: !hasArchive }),
      item("Protect Archive with Password…", "archivePassword", { disabled: !hasArchive }),
      item("Set Session Password…", "password"),
      item("Clear Session Password", "clearPassword"),
      separator,
      item("Refresh", "refresh", { shortcut: "F5", disabled: !hasArchive }),
      item("Exit", "exit", { shortcut: "Alt+F4" }),
    ],
    Commands: [
      item("View", "view", { disabled: !hasSingleFile }),
      item("Open with Default App", "openExternal", { disabled: !hasSingleFile }),
      item("Copy", "copy", { shortcut: "Ctrl+C", disabled: !hasSelection }),
      item("View As…", "view", { disabled: !hasSingleFile }),
      separator,
      item("Delete", "delete", { shortcut: "Del", disabled: !hasSelection }),
      item("Rename…", "rename", { disabled: !hasSelection }),
      item("Find…", "find", { shortcut: "Ctrl+F", disabled: !hasArchive }),
      item("Find in All Files…", "findAll", { disabled: !hasArchive }),
      separator,
      item("Archive Information", "info", { disabled: !hasArchive }),
      item("Comment", "comment", { disabled: !hasArchive }),
      item("Create SFX Archive", "sfx", { disabled: !hasArchive }),
      separator,
      item("Add to Favorites", "favoriteAdd", { disabled: !hasArchive || isFavorite }),
      item("Remove from Favorites", "favoriteRemove", { disabled: !isFavorite }),
    ],
    Tools: [
      item("Wizard…", "wizard"),
      item("Archive Information", "info", { disabled: !hasArchive }),
      item("Test Archive", "test", { disabled: !hasArchive }),
      item("Virus Scan", "virus", { disabled: !hasArchive }),
      separator,
      item("Settings…", "settings"),
      item("Light Theme", "themeLight", { checked: theme === "light" }),
      item("Dark Theme", "themeDark", { checked: theme === "dark" }),
    ],
    Favorites: [
      item("Add Current Archive", "favoriteAdd", { disabled: !hasArchive || isFavorite }),
      item("Remove Current Archive", "favoriteRemove", { disabled: !isFavorite }),
      separator,
      ...favorites.map((path) => item(path, "open", { path })),
      ...(favorites.length === 0 ? [{ type: "item" as const, label: "No favorites yet", action: "about" as AppAction, disabled: true }] : []),
    ],
    Options: [
      item("Protect Archive with Password…", "archivePassword", { disabled: !hasArchive }),
      item("Set Session Password…", "password"),
      item("Clear Session Password", "clearPassword"),
      separator,
      item("Light Theme", "themeLight", { checked: theme === "light" }),
      item("Dark Theme", "themeDark", { checked: theme === "dark" }),
      item("Settings…", "settings"),
      separator,
      item("Save Settings", "saveSettings"),
      item("Reset Preferences", "resetSettings"),
    ],
    Help: [
      item("Help Contents", "help"),
      item("About InRar", "about"),
    ],
  };

  const run = (entry: Extract<MenuEntry, { type?: "item" }>): void => {
    setOpenMenu(null);
    onAction(entry.action, entry.path);
  };

  const renderEntries = (entries: MenuEntry[], nested = false): JSX.Element => (
    <div className={nested ? "menu-submenu-items" : "menu-dropdown"} role={nested ? undefined : "menu"}>
      {entries.map((entry, index) => {
        if (entry.type === "separator") {
          return <div className="menu-sep" key={`sep-${index}`} role="separator" />;
        }
        if (entry.type === "submenu") {
          return (
            <div className="menu-submenu" key={`${entry.label}-${index}`}>
              <button className="menu-item menu-parent" type="button" disabled={entry.disabled}>
                <span className="menu-label">{entry.label}</span>
                <span className="menu-arrow">›</span>
              </button>
              {renderEntries(entry.items, true)}
            </div>
          );
        }
        return (
          <button
            className="menu-item"
            key={`${entry.label}-${index}`}
            type="button"
            role="menuitem"
            disabled={entry.disabled}
            onClick={() => run(entry)}
          >
            <span className="menu-check">{entry.checked ? "✓" : ""}</span>
            <span className="menu-label">{entry.label}</span>
            {entry.shortcut ? <span className="menu-shortcut">{entry.shortcut}</span> : null}
          </button>
        );
      })}
    </div>
  );

  return (
    <nav className="menubar" ref={barRef} aria-label="Main menu">
      {Object.keys(menus).map((label) => (
        <div
          className={`menu${openMenu === label ? " open" : ""}`}
          key={label}
          onMouseEnter={() => {
            if (openMenu !== null) setOpenMenu(label);
          }}
        >
          <button
            className="menu-title"
            type="button"
            aria-haspopup="menu"
            aria-expanded={openMenu === label}
            onClick={() => setOpenMenu((current) => (current === label ? null : label))}
          >
            {label}
          </button>
          {renderEntries(menus[label])}
        </div>
      ))}
    </nav>
  );
}
