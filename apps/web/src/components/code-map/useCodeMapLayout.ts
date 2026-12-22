import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentConnectionPhase } from "@legioncode/client-runtime/connection";
import type { EnvironmentProject } from "@legioncode/client-runtime/state/shell";
import type { ExecutionEnvironmentCapabilities, ThreadId } from "@legioncode/contracts";
import { Atom } from "effect/reactivity";
import { useEffect, useLayoutEffect, useState } from "react";

import { observeResize } from "~/lib/observeResize";
import { architecture } from "~/state/architecture";
import { environmentSession } from "~/state/session";
import { environmentThreadShells } from "~/state/threads";
import {
  codeMapOffered,
  codeMapPlacement,
  codeMapRoom,
  useCodeMapLayoutStore,
} from "./codeMapLayout";
import type { CodeMapSource } from "./useCodeMap";

/** A listed thread working in a worktree: the server names a worktree by one of its threads. */
const worktreeThreadIdAtom = Atom.family((key: string) => {
  const [environmentId, projectId, worktreePath] = JSON.parse(key) as [
    CodeMapSource["environmentId"],
    CodeMapSource["projectId"],
    string | null,
  ];
  return Atom.make((get): ThreadId | null => {
    if (worktreePath === null) return null;
    const threads = get(
      environmentThreadShells.threadShellsForProjectRefsAtom([{ environmentId, projectId }]),
    );
    return (
      threads
        .flatMap((thread) => (thread.worktreePath === worktreePath ? [thread.id] : []))
        .toSorted()[0] ?? null
    );
  });
});

/** Which folder's map the chat view shows, and where. */
export function useCodeMapLayout(input: {
  readonly enabled: boolean;
  /** False while another page covers the chat view. */
  readonly onScreen: boolean;
  readonly environmentId: CodeMapSource["environmentId"];
  readonly project: EnvironmentProject | null;
  readonly threadKey: string | null;
  /** Null for a draft, which the server does not know yet. */
  readonly serverThreadId: ThreadId | null;
  readonly worktreePath: string | null;
  readonly capabilities: ExecutionEnvironmentCapabilities | undefined;
  readonly connection: EnvironmentConnectionPhase | undefined;
  readonly row: HTMLElement | null;
}) {
  const { environmentId, onScreen, project, row, threadKey, worktreePath } = input;
  const folderKey = JSON.stringify([environmentId, project?.id ?? null, worktreePath]);
  const listedThreadId = useAtomValue(worktreeThreadIdAtom(folderKey));
  const permitted = useAtomValue(architecture.readPermissionAtom(environmentId));
  const sessionKnown = useAtomValue(
    environmentSession.sessionStateAtom(environmentId),
    (result) => result._tag !== "Initial",
  );
  const canRead = sessionKnown ? permitted : null;
  const { capabilities, connection } = input;
  const offeredBefore = useCodeMapLayoutStore((state) => !state.withoutMap.includes(environmentId));
  const offered = codeMapOffered({ capabilities, canRead, connection, offeredBefore });
  const answered = capabilities !== undefined && connection === "connected" && sessionKnown;
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- saves the server's answer for the next load
  useEffect(() => {
    if (answered) useCodeMapLayoutStore.getState().rememberMap(environmentId, offered);
  }, [answered, environmentId, offered]);
  const worktreeThreadId =
    worktreePath === null ? undefined : (listedThreadId ?? input.serverThreadId);
  const source: CodeMapSource | null =
    input.enabled &&
    offered &&
    project !== null &&
    project.isScratch !== true &&
    worktreeThreadId !== null
      ? {
          environmentId,
          projectId: project.id,
          ...(worktreeThreadId === undefined ? {} : { threadId: worktreeThreadId }),
        }
      : null;
  const available = source !== null;

  const [room, setRoom] = useState(() => codeMapRoom(window.innerWidth));
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- measures the row the map, the chat and the right panel share
  useLayoutEffect(() => {
    if (!row) return;
    const measure = () => setRoom(codeMapRoom(row.clientWidth));
    measure();
    return observeResize(row, measure);
  }, [row]);

  const hidden = useCodeMapLayoutStore((state) => state.hidden);
  const openedOver = useCodeMapLayoutStore(
    (state) => threadKey !== null && state.openedOverThreadKey === threadKey,
  );
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- offers the map toggle to the command palette while this chat view can show one
  useEffect(() => {
    if (!available || !onScreen || threadKey === null) return;
    const { setControl } = useCodeMapLayoutStore.getState();
    setControl({ threadKey, room });
    return () => setControl(null);
  }, [available, onScreen, threadKey, room]);

  return {
    source,
    folderKey,
    room,
    placement: codeMapPlacement({ available, room, hidden, openedOver }),
  };
}
