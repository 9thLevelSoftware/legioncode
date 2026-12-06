/* oxlint-disable react/no-array-index-key -- Preserve repeated historical receipt entries in original source order. */
import type { WorkflowBoardCliAcceptanceReceiptPreview } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

export function WorkflowBoardCliAcceptanceReceipt(props: {
  readonly preview: WorkflowBoardCliAcceptanceReceiptPreview;
}) {
  const gt = useGT();
  const preview = props.preview;
  return (
    <details className="w-full min-w-0 space-y-2 text-xs">
      <summary className="cursor-pointer">
        <T>Historical acceptance receipt</T>
      </summary>
      <p className="text-muted-foreground">
        <T>Historical source observations require native revalidation.</T>
      </p>
      <p className="break-all font-mono">
        {preview.sourcePath} · {preview.sourceDigest}
      </p>
      {preview.receipt ? (
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 break-all">
          {[
            [gt("Specification"), preview.receipt.specId],
            [gt("Approval identity"), preview.receipt.approvalId],
            [gt("Plan fingerprint"), preview.receipt.planFingerprint],
            [gt("Product fingerprint"), preview.receipt.productFingerprint],
            [gt("Recorded by"), preview.receipt.recordedBy],
            [gt("Recorded at"), preview.receipt.recordedAt],
          ].map(([label, value]) => (
            <div key={label} className="contents">
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
      {preview.truncated ? (
        <p>
          <T>Additional receipt entries remain in the original source.</T>
        </p>
      ) : null}
      {preview.diagnostics.length ? (
        <ul className="list-disc break-words ps-4 text-muted-foreground">
          {preview.diagnostics.map((diagnostic, index) => (
            <li key={index}>{diagnostic}</li>
          ))}
        </ul>
      ) : null}
      <ul className="grid gap-3">
        {preview.entries.map((entry, index) => (
          <li key={index} className="grid gap-1 rounded border p-2">
            <p className="font-mono">
              {entry.criterionId} · {entry.sourceStatus}
            </p>
            <p>
              <T>Boundary not recorded by source</T>
            </p>
            <p>
              <T>Recorded method ID</T>: {entry.methodId ?? gt("Unresolved")}
            </p>
            {entry.note ? (
              <p className="whitespace-pre-wrap break-words">
                <T>Recorded observation</T>: {entry.note}
              </p>
            ) : null}
            {entry.selectedMethod ? (
              <div className="grid gap-1 rounded bg-muted/50 p-2">
                <p>
                  <T>Inspected method definition</T>: {entry.selectedMethod.id} ·{" "}
                  {entry.selectedMethod.kind}
                </p>
                <p className="whitespace-pre-wrap break-words">
                  <T>Expected observation</T>: {entry.selectedMethod.expectedObservation}
                </p>
                {entry.selectedMethod.procedure ? (
                  <p className="whitespace-pre-wrap break-words">
                    <T>Procedure</T>: {entry.selectedMethod.procedure}
                  </p>
                ) : null}
                {entry.selectedMethod.command ? (
                  <p className="break-words font-mono">
                    <T>Command</T>: {entry.selectedMethod.command}
                  </p>
                ) : null}
              </div>
            ) : null}
            {entry.notApplicableWhen ? (
              <p className="break-words">
                <T>Not applicable when</T>: {entry.notApplicableWhen}
              </p>
            ) : null}
            {entry.evidenceRef ? (
              <p className="break-all">
                <T>Evidence reference</T>: {entry.evidenceRef}
              </p>
            ) : null}
            {entry.evidenceDigest ? (
              <p className="break-all">
                <T>Evidence digest</T>: {entry.evidenceDigest}
              </p>
            ) : null}
          </li>
        ))}
      </ul>
      <details>
        <summary className="cursor-pointer">
          <T>Original acceptance receipt</T>
        </summary>
        <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all p-2">
          {JSON.stringify(preview.sourceDocument, null, 2)}
        </pre>
      </details>
    </details>
  );
}
