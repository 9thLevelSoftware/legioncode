import type { ProductDesignArtifactImpact } from "@legioncode/contracts";
import { msg, T, useMessages } from "gt-react";

export function WorkflowBoardDesignArtifactImpact({
  impact,
}: {
  readonly impact: ProductDesignArtifactImpact;
}) {
  const messages = useMessages();
  const dispositions = { added: msg("Added"), modified: msg("Modified"), removed: msg("Removed") };
  return (
    <div className="grid gap-2 rounded border p-3">
      <h5 className="font-semibold">
        <T>Declared artifact impact</T>
      </h5>
      <p>
        <T>
          Review these declared relationships alongside the affected cards. Includes relationships
          from the accepted and proposed designs.
        </T>
      </p>
      {!impact.complete ? (
        <p role="alert">
          <T>Declared artifact impact is incomplete.</T>
        </p>
      ) : null}
      {impact.diagnostic ? (
        <p className="whitespace-pre-wrap break-words">{impact.diagnostic}</p>
      ) : null}
      {impact.changes.length > 0 ? (
        <>
          <h6 className="font-medium">
            <T>Changed artifacts</T>
          </h6>
          <ul className="space-y-1">
            {impact.changes.map((change) => (
              <li className="break-words" key={change.artifactId}>
                {change.artifactId}: {messages(dispositions[change.change])}
              </li>
            ))}
          </ul>
        </>
      ) : impact.complete ? (
        <p>
          <T>No declared artifact changes.</T>
        </p>
      ) : null}
      {impact.affectedArtifactIds.length > 0 ? (
        <>
          <h6 className="font-medium">
            <T>Unchanged artifacts reached by declared dependencies</T>
          </h6>
          <ul className="space-y-1">
            {impact.affectedArtifactIds.map((id) => (
              <li className="break-words" key={id}>
                {id}
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {impact.affectedRequirementIds.length > 0 ? (
        <>
          <h6 className="font-medium">
            <T>Affected requirement IDs</T>
          </h6>
          <ul className="space-y-1">
            {impact.affectedRequirementIds.map((id) => (
              <li className="break-words" key={id}>
                {id}
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {impact.nonArtifactContentChanged ? (
        <p>
          <T>Other Design content changed.</T>
        </p>
      ) : null}
    </div>
  );
}
