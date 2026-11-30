import type {
  WorkflowBoardCliImportReconciliation,
  WorkflowBoardCliSourceInputManifest,
} from "@legioncode/contracts";
import { T, Var } from "gt-react";
import { useState } from "react";

export function WorkflowBoardCliSourceFiles({
  manifest,
}: {
  readonly manifest: typeof WorkflowBoardCliSourceInputManifest.Type;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="min-w-0 rounded-lg border p-3 text-xs"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">
        <T>Captured CLI source files</T>
      </summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          <p className="font-mono wrap-anywhere">{manifest.sourceDigest}</p>
          <p className="text-muted-foreground">
            <T>
              Showing <Var>{manifest.files.length}</Var> of <Var>{manifest.fileCount}</Var> captured
              files.
            </T>
          </p>
          <ul className="grid gap-2 font-mono wrap-anywhere">
            {manifest.files.map((file) => (
              <li key={file.path} className="border-t pt-2">
                <p>{file.path}</p>
                <p className="text-muted-foreground">{file.digest}</p>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </details>
  );
}

export function WorkflowBoardCliSourceFileComparison({
  comparison,
}: {
  readonly comparison: NonNullable<WorkflowBoardCliImportReconciliation["sourceFileComparison"]>;
}) {
  return (
    <section className="mt-3 grid gap-2 border-t pt-2">
      <h4 className="font-medium">
        <T>Captured source file changes</T>
      </h4>
      {!comparison.complete ? (
        <p className="text-muted-foreground">
          <T>The file comparison is incomplete.</T>
        </p>
      ) : null}
      {comparison.omittedChangeCount > 0 ? (
        <p className="text-muted-foreground">
          <T>
            Additional known changes omitted: <Var>{comparison.omittedChangeCount}</Var>
          </T>
        </p>
      ) : null}
      {comparison.changes.length > 0 ? (
        <ul className="grid gap-2">
          {comparison.changes.map((change) => (
            <li key={change.path} className="grid gap-1">
              <p className="font-mono wrap-anywhere">{change.path}</p>
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3">
                {change.importedDigest ? (
                  <>
                    <dt>
                      <T>Imported file digest</T>
                    </dt>
                    <dd className="font-mono wrap-anywhere">{change.importedDigest}</dd>
                  </>
                ) : null}
                {change.currentDigest ? (
                  <>
                    <dt>
                      <T>Current file digest</T>
                    </dt>
                    <dd className="font-mono wrap-anywhere">{change.currentDigest}</dd>
                  </>
                ) : null}
              </dl>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-muted-foreground">
          <T>No changes identified in captured files.</T>
        </p>
      )}
    </section>
  );
}
