import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  WorkflowBoardCliMixedCatalogDraft,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import { T } from "gt-react";
import { useState, type ComponentProps } from "react";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardCliMethodAuthoring } from "./WorkflowBoardCliMethodCatalog";
import { boundCliAssuranceOption } from "./workflowBoardCliBoundMethod.logic";

type Props = Omit<
  ComponentProps<typeof WorkflowBoardCliMethodAuthoring>,
  "source" | "boundAssurance"
> & {
  readonly source: WorkflowBoardCliMixedCatalogDraft;
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
};
export function WorkflowBoardCliBoundMethodAuthoring(props: Props) {
  const canRead = useAtomValue(
    workflowBoard.cliComponentAssuranceReadPermissionAtom(props.environmentId),
  );
  return (
    <Reader
      key={JSON.stringify([
        props.environmentId,
        props.card.projectId,
        props.card.cardId,
        props.card.revision,
        props.source,
        props.card.cliAdoptionReview?.componentAssurance,
        canRead,
      ])}
      {...props}
      canRead={canRead}
    />
  );
}
function Reader({ card, environmentId, canRead, ...props }: Props & { readonly canRead: boolean }) {
  const [requested, setRequested] = useState(false);
  const saved = card.cliAdoptionReview?.componentAssurance;
  const preview = useEnvironmentQuery(
    requested && canRead && saved
      ? workflowBoard.cliComponentAssurance({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId, source: saved.source },
        })
      : null,
  );
  const option =
    preview.isSuccess && !preview.isPending && !preview.error && preview.data && canRead
      ? boundCliAssuranceOption(card, props.source, preview.data)
      : null;
  return (
    <div className="space-y-2">
      <Button
        variant="outline"
        size="sm"
        disabled={!canRead || !saved || preview.isPending || props.disabled}
        onClick={() => {
          if (requested) preview.refresh();
          else setRequested(true);
        }}
      >
        <T>Inspect bound validator</T>
      </Button>
      {preview.error ? (
        <p role="alert">{preview.error}</p>
      ) : requested && preview.isSuccess && !preview.isPending && !option ? (
        <p role="alert">
          <T>The bound validator does not match this source and Plan revision.</T>
        </p>
      ) : null}
      <WorkflowBoardCliMethodAuthoring {...props} boundAssurance={option ?? undefined} />
    </div>
  );
}
