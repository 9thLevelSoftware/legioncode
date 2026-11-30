---
schemaVersion: legion-cli-task/v1
id: task
title: Input task
status: todo
type: feature
priority: P1
specId: spec-integrity
blockedBy: []
blocks: []
contract:
  filesAllowed:
    - src/input.rs
  filesForbidden: []
  expectedArtifacts: []
  verificationCommands:
    - git diff --exit-code
  maxFilesTouched: 20
assignee: agent
notes: ""
---
