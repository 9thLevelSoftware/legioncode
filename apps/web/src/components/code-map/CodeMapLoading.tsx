import { T } from "gt-react";

import { Spinner } from "../ui/spinner";

export function CodeMapLoading() {
  return (
    <div
      role="status"
      className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-6 text-center text-muted-foreground text-sm"
    >
      <Spinner />
      <T>Mapping this project…</T>
      <span className="text-xs">
        <T>The first scan of a large project can take a moment. You can already use the chat.</T>
      </span>
    </div>
  );
}
