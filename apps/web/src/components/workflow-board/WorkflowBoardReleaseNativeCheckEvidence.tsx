import type {
  ProductReleaseCandidate,
  ProductReleaseNativeCheck,
  ProductReleaseNativeCheckReceipt,
} from "@legioncode/contracts";
import { T } from "gt-react";

import { Button } from "../ui/button";
import { formatArgvTokens } from "./workflowBoard.logic";

export function latestReleaseNativeCheck(candidate: ProductReleaseCandidate, criterionId: string) {
  return candidate.nativeCheckReceipts?.find((receipt) => receipt.criterionId === criterionId);
}

export function WorkflowBoardReleaseNativeCheckEvidence(props: {
  readonly check: ProductReleaseNativeCheck;
  readonly receipt: ProductReleaseNativeCheckReceipt | undefined;
  readonly status: string;
  readonly canRun: boolean;
  readonly onRun: () => void;
}) {
  const receipt = props.receipt;
  return (
    <div className="grid gap-2 rounded-md border p-3 text-xs">
      <h5 className="font-medium">
        <T>Native release check</T>
      </h5>
      <code className="break-all">{formatArgvTokens(props.check.argv)}</code>
      {receipt ? (
        <>
          <p>
            {props.status} · {receipt.receiptId}
          </p>
          <p className="text-muted-foreground">{receipt.limitations}</p>
          <details>
            <summary className="cursor-pointer">
              <T>Inspect release Check evidence</T>
            </summary>
            <div className="mt-1 grid gap-1 break-all">
              <p>
                {receipt.sourceIdentity} · {receipt.sourceDigest} · {receipt.runnerDigest}
              </p>
              {receipt.stdoutDigest ? <p>{receipt.stdoutDigest}</p> : null}
              {receipt.stdoutExcerpt ? (
                <pre className="whitespace-pre-wrap">{receipt.stdoutExcerpt}</pre>
              ) : null}
              {receipt.stderrExcerpt ? (
                <pre className="whitespace-pre-wrap">{receipt.stderrExcerpt}</pre>
              ) : null}
            </div>
          </details>
        </>
      ) : null}
      <div>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={!props.canRun}
          onClick={props.onRun}
        >
          <T>Run approved release check</T>
        </Button>
      </div>
    </div>
  );
}
