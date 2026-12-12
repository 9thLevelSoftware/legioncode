import { useEffect, useRef, useState } from "react";
import { WorkflowCardId } from "@legioncode/contracts";

function loadFileSystem() {
  return import("expo-file-system");
}

export function useMobileFeatureFocus(scopeKey: string) {
  const [focus, setFocus] = useState<WorkflowCardId | null>(null);
  const changed = useRef(false);
  const writes = useRef(Promise.resolve());
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- restores this device's saved project focus from local storage
  useEffect(() => {
    let disposed = false;
    void loadFileSystem()
      .then(async ({ File, Directory, Paths }) => {
        const file = new File(
          new Directory(Paths.document, "stage-workspaces"),
          `${encodeURIComponent(scopeKey)}.json`,
        );
        if (!file.exists) return;
        const data: unknown = JSON.parse(await file.text());
        if (
          !disposed &&
          !changed.current &&
          typeof data === "object" &&
          data !== null &&
          "focus" in data &&
          typeof data.focus === "string" &&
          data.focus.trim()
        ) {
          setFocus(WorkflowCardId.make(data.focus));
        }
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, [scopeKey]);
  return [
    focus,
    (next: WorkflowCardId | null) => {
      changed.current = true;
      setFocus(next);
      writes.current = writes.current
        .then(async () => {
          const { File, Directory, Paths } = await loadFileSystem();
          const directory = new Directory(Paths.document, "stage-workspaces");
          directory.create({ idempotent: true, intermediates: true });
          const file = new File(directory, `${encodeURIComponent(scopeKey)}.json`);
          file.create({ overwrite: true });
          file.write(JSON.stringify({ version: 1, focus: next }));
        })
        .catch(() => undefined);
    },
  ] as const;
}
