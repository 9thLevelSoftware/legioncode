import type {
  WorkflowBoardCliDecisionAdoptionPreview,
  WorkflowBoardCliDesignComparison,
} from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { WorkflowBoardCliComparisonDetails } from "./WorkflowBoardCliComparisonReview";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";

export function WorkflowBoardCliComparisonChoice({
  comparison,
  selection,
  canChoose,
  pending,
  onChoose,
}: {
  readonly comparison: WorkflowBoardCliDesignComparison;
  readonly selection:
    | NonNullable<WorkflowBoardCliDecisionAdoptionPreview["comparisonSelections"]>[number]
    | undefined;
  readonly canChoose: boolean;
  readonly pending: boolean;
  readonly onChoose: (optionId: string, rationale: string) => void;
}) {
  const gt = useGT();
  const [optionId, setOptionId] = useState("");
  const [rationale, setRationale] = useState("");
  const option = comparison.alternatives.find((alternative) => alternative.id === optionId);

  return (
    <details className="grid min-w-0 gap-2 rounded-md border p-2">
      <summary className="cursor-pointer font-medium wrap-anywhere">
        {comparison.id} · {comparison.stageId}
      </summary>
      <WorkflowBoardCliComparisonDetails comparison={comparison} />
      {selection ? (
        <>
          <p>
            <T>
              Native choice <Var>{selection.optionId}</Var>
            </T>
          </p>
          <p className="whitespace-pre-wrap wrap-anywhere">
            {selection.rationale} · {selection.recordedBy}
          </p>
        </>
      ) : null}
      {canChoose ? (
        <div className="grid gap-2">
          <WorkflowBoardSelectField
            label={gt("Choose a native design option")}
            value={optionId}
            options={["", ...comparison.alternatives.map((alternative) => alternative.id)]}
            labelFor={(id) =>
              comparison.alternatives.find((alternative) => alternative.id === id)?.name ??
              gt("Choose an option…")
            }
            onChange={setOptionId}
          />
          <WorkflowBoardTextField
            label={gt("Native choice rationale")}
            value={rationale}
            onChange={setRationale}
            rows={2}
          />
          <div>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={pending || !option || rationale.trim().length === 0}
              onClick={() => {
                if (option && rationale.trim()) onChoose(option.id, rationale.trim());
              }}
            >
              <T>Record native design choice</T>
            </Button>
          </div>
        </div>
      ) : null}
    </details>
  );
}
