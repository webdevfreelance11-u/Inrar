import { useEffect, useRef, useState } from "react";
import type { MouseEvent as ReactMouseEvent, PointerEvent as ReactPointerEvent } from "react";
import { COLUMN_LABELS, formatBytes, iconForName, typeLabel } from "../utils";
import type { Row, RowAction, SortKey } from "../types";
import { Icon } from "./Icon";

interface FileTableProps {
  rows: Row[];
  selectedKeys: Set<string>;
  sortKey: SortKey;
  sortAsc: boolean;
  hasArchive: boolean;
  onSort: (key: SortKey) => void;
  onSelect: (keys: Set<string>) => void;
  onOpenRow: (row: Row) => void;
  onContextAction: (action: RowAction, row: Row) => void;
}

interface ContextState {
  x: number;
  y: number;
  row: Row;
}

const SORT_KEYS: SortKey[] = ["name", "size", "packed", "type", "modified", "crc"];
const INITIAL_WIDTHS = [260, 100, 100, 120, 160, 110];

export function FileTable({
  rows,
  selectedKeys,
  sortKey,
  sortAsc,
  hasArchive,
  onSort,
  onSelect,
  onOpenRow,
  onContextAction,
}: FileTableProps): JSX.Element {
  const [widths, setWidths] = useState<number[]>(INITIAL_WIDTHS);
  const [context, setContext] = useState<ContextState | null>(null);
  const anchorRef = useRef<number | null>(null);
  const resizeRef = useRef<{ index: number; startX: number; startWidth: number } | null>(null);
  const contextRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const closeOnOutside = (event: MouseEvent): void => {
      if (!contextRef.current?.contains(event.target as Node)) setContext(null);
    };
    const closeOnEscape = (event: KeyboardEvent): void => {
      if (event.key === "Escape") setContext(null);
    };
    document.addEventListener("mousedown", closeOnOutside);
    window.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("mousedown", closeOnOutside);
      window.removeEventListener("keydown", closeOnEscape);
    };
  }, []);

  const selectableKeys = rows.filter((row) => row.kind !== "parent").map((row) => row.key);

  const handleRowClick = (event: ReactMouseEvent<HTMLTableRowElement>, row: Row): void => {
    if (row.kind === "parent") {
      anchorRef.current = null;
      onSelect(new Set());
      return;
    }
    const index = selectableKeys.indexOf(row.key);
    const next = new Set(selectedKeys);
    if (event.ctrlKey || event.metaKey) {
      if (next.has(row.key)) next.delete(row.key);
      else next.add(row.key);
    } else if (event.shiftKey && anchorRef.current !== null) {
      const [start, end] = [anchorRef.current, index].sort((a, b) => a - b);
      next.clear();
      selectableKeys.slice(start, end + 1).forEach((key) => next.add(key));
    } else {
      next.clear();
      next.add(row.key);
    }
    anchorRef.current = index < 0 ? null : index;
    onSelect(next);
  };

  const handleContextMenu = (event: ReactMouseEvent<HTMLTableRowElement>, row: Row): void => {
    event.preventDefault();
    if (!selectedKeys.has(row.key)) {
      anchorRef.current = selectableKeys.indexOf(row.key);
      onSelect(new Set([row.key]));
    }
    setContext({ x: event.clientX, y: event.clientY, row });
  };

  const beginResize = (event: ReactPointerEvent<HTMLSpanElement>, index: number): void => {
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    resizeRef.current = { index, startX: event.clientX, startWidth: widths[index] };
  };

  const moveResize = (event: ReactPointerEvent<HTMLSpanElement>): void => {
    const resize = resizeRef.current;
    if (!resize) return;
    const delta = event.clientX - resize.startX;
    setWidths((current) =>
      current.map((width, index) =>
        index === resize.index ? Math.max(64, Math.min(560, resize.startWidth + delta)) : width,
      ),
    );
  };

  const endResize = (event: ReactPointerEvent<HTMLSpanElement>): void => {
    if (!resizeRef.current) return;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    resizeRef.current = null;
  };

  const contextItems: Array<{ label: string; action: RowAction; disabled: boolean }> = [
    { label: "Extract", action: "extract", disabled: context?.row.kind === "parent" },
    { label: "View", action: "view", disabled: context?.row.kind !== "file" },
    { label: "Open with default app", action: "openExternal", disabled: context?.row.kind !== "file" },
    { label: "Copy", action: "copy", disabled: context?.row.kind === "parent" },
    { label: "Delete", action: "delete", disabled: context?.row.kind === "parent" },
    { label: "Rename", action: "rename", disabled: context?.row.kind === "parent" },
    { label: "Properties", action: "properties", disabled: context?.row.kind === "parent" },
    { label: "Open Archive Folder", action: "open", disabled: !context?.row.entry },
  ];

  return (
    <main className="file-list-container">
      <table
        id="fileTable"
        style={{ minWidth: widths.reduce((sum, width) => sum + width, 0) }}
        aria-label="Archive contents"
      >
        <colgroup>
          {widths.map((width, index) => (
            <col key={index} style={{ width: `${width}px` }} />
          ))}
        </colgroup>
        <thead>
          <tr>
            {COLUMN_LABELS.map((label, index) => {
              const key = SORT_KEYS[index];
              const className = [
                "sortable",
                index === 1 || index === 2 ? "num" : "",
                sortKey === key ? (sortAsc ? "sort-asc" : "sort-desc") : "",
              ]
                .filter(Boolean)
                .join(" ");
              return (
                <th className={className} key={key} onClick={() => onSort(key)} scope="col">
                  <span className="header-label">{label}</span>
                  <span
                    className="col-resizer"
                    role="separator"
                    aria-label={`Resize ${label} column`}
                    aria-orientation="vertical"
                    onPointerDown={(event) => beginResize(event, index)}
                    onPointerMove={moveResize}
                    onPointerUp={endResize}
                    onPointerCancel={endResize}
                    onClick={(event) => event.stopPropagation()}
                  />
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {rows.length === 0 ? (
            <tr className="empty-row">
              <td colSpan={6}>
                {hasArchive ? "This folder contains no matching entries." : "Open an archive to see its contents."}
              </td>
            </tr>
          ) : (
            rows.map((row) => (
              <tr
                key={row.key}
                className={selectedKeys.has(row.key) ? "selected" : ""}
                aria-selected={selectedKeys.has(row.key)}
                tabIndex={0}
                onClick={(event) => handleRowClick(event, row)}
                onDoubleClick={() => onOpenRow(row)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") onOpenRow(row);
                }}
                onContextMenu={(event) => handleContextMenu(event, row)}
              >
                <td>
                  <div className="name-cell">
                    <Icon
                      name={
                        row.kind === "folder"
                          ? "folder"
                          : row.kind === "parent"
                            ? "up"
                            : iconForName(row.name)
                      }
                      className="row-icon"
                    />
                    <span className="name-text">{row.name}</span>
                  </div>
                </td>
                <td className="num">{row.entry ? formatBytes(row.entry.size) : ""}</td>
                <td className="num">{row.entry ? formatBytes(row.entry.compressed_size) : ""}</td>
                <td>{typeLabel(row)}</td>
                <td>{row.entry?.modified ?? ""}</td>
                <td>{row.entry?.crc32 ?? ""}</td>
              </tr>
            ))
          )}
        </tbody>
      </table>

      {context ? (
        <div
          className="context-menu"
          ref={contextRef}
          role="menu"
          style={{
            left: Math.min(context.x, window.innerWidth - 190),
            top: Math.min(context.y, window.innerHeight - 190),
          }}
        >
          {contextItems.map((entry) => (
            <button
              className="menu-item"
              type="button"
              role="menuitem"
              key={entry.action}
              disabled={entry.disabled}
              onClick={() => {
                const row = context.row;
                setContext(null);
                onContextAction(entry.action, row);
              }}
            >
              <span className="menu-label">{entry.label}</span>
            </button>
          ))}
        </div>
      ) : null}
    </main>
  );
}
