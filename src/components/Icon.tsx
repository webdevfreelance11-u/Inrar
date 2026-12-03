export type IconName =
  | "add"
  | "extract"
  | "test"
  | "view"
  | "delete"
  | "find"
  | "wizard"
  | "info"
  | "virus"
  | "comment"
  | "sfx"
  | "back"
  | "up"
  | "folder"
  | "file"
  | "archive"
  | "image"
  | "text"
  | "lock"
  | "save"
  | "moon"
  | "sun"
  | "star"
  | "refresh";

interface IconProps {
  name: IconName;
  className?: string;
  title?: string;
}

/** Renders one of the SVG symbols declared in index.html. */
export function Icon({ name, className, title }: IconProps): JSX.Element {
  return (
    <svg className={className} aria-hidden={title ? undefined : true} role={title ? "img" : undefined}>
      {title ? <title>{title}</title> : null}
      <use href={`#i-${name}`} />
    </svg>
  );
}
