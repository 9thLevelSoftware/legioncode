#[derive(Clone, Copy)]
pub(super) enum WorkflowStageRole {
    ProductDesignCoach,
    ArchitectPlanner,
    Builder,
    VerifierReviewer,
}

impl WorkflowStageRole {
    pub(super) fn for_stage(stage: &str) -> Option<Self> {
        match stage {
            "spec" => Some(Self::ProductDesignCoach),
            "plan" => Some(Self::ArchitectPlanner),
            "execute" => Some(Self::Builder),
            "review" => Some(Self::VerifierReviewer),
            _ => None,
        }
    }

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::ProductDesignCoach => "productDesignCoach",
            Self::ArchitectPlanner => "architectPlanner",
            Self::Builder => "builder",
            Self::VerifierReviewer => "verifierReviewer",
        }
    }

    pub(super) const fn proposal_kinds(self, requires_delegation: bool) -> &'static [&'static str] {
        match self {
            Self::ProductDesignCoach if requires_delegation => &["explore"],
            Self::ProductDesignCoach => &["spec", "explore", "challenge"],
            Self::ArchitectPlanner => &["plan"],
            Self::Builder => &["execute", "check"],
            Self::VerifierReviewer => &["review"],
        }
    }
}
