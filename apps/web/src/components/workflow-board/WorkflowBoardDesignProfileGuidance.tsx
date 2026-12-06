import { useGT } from "gt-react";
import { useState } from "react";

import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";

const DESIGN_PROFILES = ["generic", "web", "app", "library", "existing"] as const;
type DesignProfile = (typeof DESIGN_PROFILES)[number];

export function WorkflowBoardDesignProfileGuidance() {
  const gt = useGT();
  const [profile, setProfile] = useState<DesignProfile>("generic");
  const profiles = {
    generic: {
      label: gt("Generic project"),
      guidance: gt(
        "Describe who uses the system, how its main flows work, and what should happen when an operation fails. Record the evidence needed to confirm those outcomes.",
      ),
    },
    web: {
      label: gt("Web application"),
      guidance: gt(
        "Map the main browser journeys, including loading, empty, error and permission states. Verify accessibility and behavior against the services those journeys rely on.",
      ),
    },
    app: {
      label: gt("Desktop or mobile application"),
      guidance: gt(
        "Show how the app behaves offline, after interruption, and when a permission is denied. Verify recovery and shared workflows on each supported platform.",
      ),
    },
    library: {
      label: gt("Library or CLI"),
      guidance: gt(
        "Give API or command examples with error behavior and compatibility guarantees. Explain whether interactive UX applies, and verify integrations from a caller's point of view.",
      ),
    },
    existing: {
      label: gt("Existing system change"),
      guidance: gt(
        "Record observed behavior and separate what must be preserved from what changes. Link source and regression evidence for both paths.",
      ),
    },
  } satisfies Record<DesignProfile, { label: string; guidance: string }>;

  return (
    <div className="grid gap-2">
      <WorkflowBoardSelectField
        label={gt("Design profile")}
        value={profile}
        options={DESIGN_PROFILES}
        labelFor={(value) => profiles[value].label}
        onChange={setProfile}
      />
      <p className="text-sm text-muted-foreground">{profiles[profile].guidance}</p>
    </div>
  );
}
