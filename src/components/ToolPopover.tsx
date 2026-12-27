import { useEffect, useRef, type ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

type Props = {
  icon: LucideIcon;
  label: string;
  children: ReactNode;
  closeOnAction?: boolean;
  active?: boolean;
};

// Keep the disclosure in the keyboard sequence even when the panel is narrow.
export function ToolPopover({
  icon: Icon,
  label,
  children,
  closeOnAction,
  active,
}: Props) {
  const ref = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const el = ref.current!;
    const dismiss = (event: Event) => {
      if (el.open && !el.contains(event.target as Node)) el.open = false;
    };
    // WebKit can leave focus on the document after a click on a toolbar button.
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        !el.open ||
        event.key !== "Escape" ||
        event.isComposing ||
        event.defaultPrevented
      )
        return;
      event.preventDefault();
      event.stopPropagation();
      el.open = false;
      el.querySelector("summary")?.focus();
    };
    const detach = () => {
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("focusin", dismiss);
    };
    // A connection library may contain hundreds of closed folder menus.
    const toggle = () => {
      if (!el.open) return detach();
      document.addEventListener("keydown", onKeyDown, true);
      document.addEventListener("pointerdown", dismiss);
      document.addEventListener("focusin", dismiss);
      el.querySelector<HTMLElement>(".tool-options")?.scrollIntoView?.({
        block: "nearest",
        inline: "nearest",
      });
    };
    el.addEventListener("toggle", toggle);
    return () => {
      el.removeEventListener("toggle", toggle);
      detach();
    };
  }, []);
  return (
    <details ref={ref} className="tool-popover">
      <summary
        title={label}
        aria-label={label}
        className={active ? "is-active" : ""}
      >
        <Icon size={17} strokeWidth={1.8} />
      </summary>
      <div
        className="tool-options"
        onClick={(event) => {
          if (
            closeOnAction &&
            (event.target as Element).closest("button") &&
            ref.current
          )
            ref.current.open = false;
        }}
      >
        {children}
      </div>
    </details>
  );
}
