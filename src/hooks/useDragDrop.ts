import { useEffect, useRef, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { isSupportedDatasetPath } from "../utils/format";

export interface UseDragDropParams {
  onFileDropped: (path: string) => void;
  onMultiFileNotice: (message: string) => void;
}

export interface UseDragDropResult {
  isDraggingOver: boolean;
}

export function useDragDrop({
  onFileDropped,
  onMultiFileNotice,
}: UseDragDropParams): UseDragDropResult {
  const [isDraggingOver, setIsDraggingOver] = useState(false);

  const onFileDroppedRef = useRef(onFileDropped);
  const onMultiFileNoticeRef = useRef(onMultiFileNotice);
  onFileDroppedRef.current = onFileDropped;
  onMultiFileNoticeRef.current = onMultiFileNotice;

  useEffect(() => {
    let active = true;
    let unlistenFn: (() => void) | null = null;

    const webviewWindow = getCurrentWebviewWindow();
    void webviewWindow
      .onDragDropEvent((event) => {
        if (!active) {
          return;
        }
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setIsDraggingOver(true);
          return;
        }
        if (payload.type === "leave") {
          setIsDraggingOver(false);
          return;
        }
        if (payload.type === "drop") {
          setIsDraggingOver(false);
          const paths = payload.paths;
          if (paths.length === 0) {
            return;
          }
          const supported = paths.filter((p) => isSupportedDatasetPath(p));
          const chosen = supported[0] ?? paths[0];
          if (chosen === undefined) {
            return;
          }
          if (paths.length > 1) {
            const fileName = chosen.split(/[\\/]/).pop() ?? chosen;
            onMultiFileNoticeRef.current(
              `Multiple files dropped (${paths.length}). Opening first dataset: ${fileName}`,
            );
          }
          onFileDroppedRef.current(chosen);
        }
      })
      .then((unlisten) => {
        if (!active) {
          unlisten();
          return;
        }
        unlistenFn = unlisten;
      })
      .catch(() => {
        // Non-Tauri browser preview environments do not expose native drag-drop listeners.
      });

    return () => {
      active = false;
      if (unlistenFn) {
        unlistenFn();
      }
    };
  }, []);

  return { isDraggingOver };
}
