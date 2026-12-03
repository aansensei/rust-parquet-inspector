import { useEffect, useRef } from "react";

export interface UseKeyboardShortcutsParams {
  onOpenFile: () => void;
  onRunSql: () => void;
  onEscape: () => void;
}

export function useKeyboardShortcuts({
  onOpenFile,
  onRunSql,
  onEscape,
}: UseKeyboardShortcutsParams): void {
  const handlersRef = useRef({ onOpenFile, onRunSql, onEscape });
  handlersRef.current = { onOpenFile, onRunSql, onEscape };

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      const mod = event.ctrlKey || event.metaKey;

      if (mod && event.key.toLowerCase() === "o") {
        event.preventDefault();
        handlersRef.current.onOpenFile();
        return;
      }

      if (mod && event.key === "Enter") {
        event.preventDefault();
        handlersRef.current.onRunSql();
        return;
      }

      if (event.key === "Escape") {
        event.preventDefault();
        handlersRef.current.onEscape();
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);
}
