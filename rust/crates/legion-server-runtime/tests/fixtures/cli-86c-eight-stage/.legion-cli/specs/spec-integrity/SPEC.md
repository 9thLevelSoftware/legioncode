---
schemaVersion: legion-cli-spec/v1
workflowPolicyVersion: 2
id: spec-integrity
title: Input integrity
problem: Preserve exact preparation inputs
status: draft
mustBeTrue:
  - Preparation inputs keep their exact identity
mustNotChange: []
outOfScope: []
acceptance:
  - id: AC-01
    statement: Preserve input identity
    kind: behavior
    priority: P0
personas:
  - Operator
happyPath: The operator adopts the prepared change without losing input identity.
decisions: []
---

Context.
