# Workflows and workbench

The **Harness & Loop Workbench** combines project delivery cards (**Spec → Plan → Execute → Ship**), durable workflow runs, workspace guardrails, and reviewable improvement proposals in one place. Artifacts and run state live under `.legion/workflows/` in your workspace and survive server restarts. Approving a gate or finishing a run never commits or merges changes automatically.

## Open the workbench

Turn on **Settings → Labs → Workflows** on each machine where you want to run workflows or use the board.

- **Workspace-wide runs and definitions**: Choose **Workflows** in the sidebar or **Open workflows** in the command palette (`Cmd/Ctrl+K`) to view runs across connected environments (**Needs you**, **Running**, **All**) and manage workflow definitions.
- **Project workbench**: Select a project's **Workflow board** action in the sidebar or choose **Open workflow board** in the command palette. When a project has checkouts on multiple connected machines, pick the target machine from the **Checkout** selector in the header.

Inside a project, switch between **Overview & Control**, **Loop DAG & Runs**, **Harness & Context**, and **Codify & Archive**. If a server is disconnected, **Workflows** is turned off in Labs, your session lacks read permission, or the server predates workbench support, LegionCode shows an availability notice instead of stale controls.

## Set autonomy modes

Each project has an **Autonomy mode** that governs what agent threads may do without asking:

- **Manual**: Disables autonomous MCP tool execution so agents advise while you run edits and checks yourself.
- **Assist**: Restricts agents to read-only workspace, card brief, and context-pack inspection.
- **Delegate**: Allows scoped task edits, worktree diffs, and verification checks within the active contract, pausing at stage approvals and human gates.
- **Automate**: Runs bounded goal and repair loops end to end once runtime qualification passes, still pausing whenever a blast-radius human gate is reached.

Only an authenticated client session can change the autonomy mode; agents cannot escalate their own mode.

## Author control contracts and import CLI projects

Create a card in **Overview & Control** to define a compact **Control Contract** before delegating implementation:

- **Spec and scope**: State the goal, non-goals, constraints, and numbered acceptance criteria, then choose **Approve spec**. Editing a spec after approval marks downstream approvals stale until reviewed again.
- **Plan, file ownership, and argv checks**: Break work into an acyclic task list with disjoint **Allowed files** and **Forbidden files** per task, map every acceptance criterion to **Automated**, **Manual**, or **External** evidence, and declare **Argv-only checks** (direct executable and argument lists without shell operators such as `&&`, `|`, `$()`, `sh -c`, or `cmd /c`). Choose **Approve plan** when all plan gates are satisfied.
- **Import `.legion-cli` projects**: Choose **Import CLI project** to bring an existing `.legion-cli` directory into the workbench. **Preview import** checks tasks, provenance, decisions, and policies before **Apply import** creates or re-syncs the card. Active CLI runs must be stopped before takeover, imported receipts remain marked **Historical** until re-run natively, and unsupported policies require explicit acknowledgement on web or desktop before execution starts.

## Inspect context packs and harness health

Open **Harness & Context** to verify what agents see and what guardrails enforce before starting a loop:

- **Context packs**: Reports root `AGENTS.md` / `CLAUDE.md` line counts against the ~150-line repo-map budget, flags broken relative documentation links, lists loaded skills and scoped MCP tool counts for the current autonomy mode, and warns on stale sources or oversized excerpts. Refresh the pack after editing project instructions.
- **`.harness/` policy and `aegis` canary**: Reads `.harness/policy.json`, `.harness/metrics.jsonl`, `.harness/memory/bugs/`, and `.harness/hook_tests/`. When the `aegis` CLI (`ah`) is installed on the server's `PATH`, LegionCode runs `ah doctor` and `ah stats` canary checks; when `ah` is not installed, native PreToolUse command and path guards enforce parity (blocking destructive root deletes, `--no-verify`, lint or test config tampering, and direct `.harness/` edits). Only you can update `.harness/policy.json` overrides (`allow`, `ask`, `deny`, `off`) from the client.
- **Runtime qualification and protected inputs**: Probes each provider executable, version, SHA-256 digest, and sandbox backend (`bwrap`, `seatbelt`, `docker`, or `copy`) before admitting **Automate** runs. Declared verification inputs (such as test files and lint or TypeScript configs) are checksummed before execution so candidate tampering fails verification.
- **Computational and inferential sensors**: Deterministic **Computational** sensors (typecheck, lint, hook fixtures, and argv checks) run first and report separately from **Inferential** sensors (fresh-thread independent code review and model evals), ensuring a clean review summary never hides a failing check.
- **Blast-radius human gates**: Changes or contracts touching **Auth**, **Payments**, **Permissions**, **Destructive migrations** (such as `DROP TABLE` or `TRUNCATE`), **Delivery ship**, or **Codify promote** pause autonomous progress and wait for your explicit confirmation.

## Run loops, import YAML, and replay checkpoints

In **Loop DAG & Runs**, launch stage tasks, custom `.legion/workflows/` definitions, or bounded **Planner → Generator → Evaluator** goal loops:

- **Bounded repair limits**: When computational sensors or the independent evaluator report failures, the loop feeds structured file, rule, and `"Do instead:"` fix guidance into bounded repair attempts. Once a run hits its repair budget, it halts in **Repair limit reached**; pausing, resuming, or rewinding does not reset used repair attempts.
- **Import `hermes-workflows` YAML**: Choose **Import YAML workflow** to validate and save `hermes-workflows` `.yaml` / `.yml` DAG definitions (`pass`, `switch`, `agent_task`, `wait`, `parallel`, `join`, `subworkflow`, `fail`, triggers, `result_contract`, and `goal_mode`) alongside TypeScript workflow files.
- **Checkpoint replay and delivery**: Every loop phase and sensor pass links its journal step to a Git [snapshot](./snap-shot.md) so you can inspect the exact worktree diff at that turn or retry from an earlier clean checkpoint. When checks, independent review findings, and acceptance observations are satisfied in **Ship**, choose **Approve delivery** to record a snapshot-bound **Delivery receipt**. Use [source control](./source-control.md) to commit, push, or create a pull request when ready.

## Review Codify lessons, entropy cleanup, and archives

Open **Codify & Archive** to turn repeated failures into durable guardrails and seal finished work:

- **Codify proposals**: Recurring PreToolUse denials, repeated check failures, and review findings synthesize **Lesson proposals** with unified diffs targeting `AGENTS.md`, custom lint rules, `.harness/policy.json`, hook test fixtures, skills, or eval cases. Agents can also propose lessons, but proposals never write files on their own; review the diff and choose **Approve**, **Apply**, or **Dismiss**.
- **Scheduled `entropy-cleanup`**: Enable the built-in `entropy-cleanup` scheduled workflow to scan for dead code, lint drift, and stale documentation links on a recurring cadence. Detected drift opens a reviewable worktree patch in the workbench and never auto-commits or auto-merges.
- **Archive vault**: Choose **Archive run** on a completed card or workflow run to seal its contract, context pack, check receipts, review report, patch, and delivery receipt into an immutable SHA-256 manifest bundle under `.legion/archives/<archive-id>/`, moving it out of the active queue while keeping full provenance queryable.

## On mobile

Turn on **Settings → Labs → Workflows** for the host environment, then open **Workflows** to triage active runs (**Needs you**, **Running**, **All**) or open **Workflow board** from the thread filter bar, **Settings → Projects**, or the command palette (`Cmd+K` on iPad).

From mobile you can inspect read-only **Autonomy mode**, **Qualification**, **Computational** and **Inferential** sensor readiness, **Context pack** budget summaries, active **Blast-radius human gates**, card artifacts, **Worktree diff**, and **History**, jump to [linked threads](./thread-sidebar.md), answer waiting workflow questions, approve **Spec**, **Plan**, and **Delivery** gates, resolve review findings, record manual acceptance observations, **Pause** / **Resume** / **Reconcile & resume**, retry failed or stale steps, and **Return for revision**. Creating cards, authoring Control Contracts, editing workflow YAML or DAG definitions, updating `.harness/policy.json`, and importing `.legion-cli` projects remain on web and desktop.
