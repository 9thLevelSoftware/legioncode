# Workflow board

The project **Workflow board** tracks a change from idea through acceptance across four stages — **Spec → Plan → Execute → Ship** — with durable card state, side-by-side [threads](./thread-sidebar.md), and Git-readable deliverables stored under `.legion/workflows/<card-id>/` in your workspace. Creating or approving deliverables never commits them automatically.

## Open the workflow board

Turn on **Settings → Labs → Workflows** for each machine where you use the board.

Open a project's board from its **Workflow board** button or folder menu in the sidebar, or choose **Open workflow board** in the command palette (`Cmd/Ctrl+K`). When a project has checkouts on multiple connected machines, use the **Checkout** selector in the header to pick which environment to inspect.

If a server is running an older version without workflow board support, **Workflows** is turned off in Labs, the environment is disconnected, or your session lacks read access, the board shows a clear availability notice instead of stale controls. To inspect underlying workflow runs (**Needs you**, **Running**, **All**) and workflow **Definitions**, choose **Open workflows** in the board header or command palette.

## Define the product target

On web or desktop, open **Product** on a server that supports product targets. Record the intended users, outcomes, finish conditions, capabilities, journeys, and requirements. Choose **Save draft**, then **Submit for review** to freeze the candidate. Review the scope and choose **Accept reviewed baseline** when it matches what you intend to deliver. Later drafts keep the existing baseline in effect until you accept a revision. If linked approvals, accepted Design, or current Release work change during review, save and submit the proposal again to review its impact against the new state.

Use **Proposal scope changes** to compare the saved draft with the accepted baseline. Inspect changes to requirements, linked decisions, finish conditions, and exclusions, and identify work cards linked to affected capabilities.

Use **Link work cards** to connect existing cards to accepted capabilities. **Capability coverage** shows which capabilities have linked work and which have no linked card. Add milestones to the target draft to inspect smaller scopes alongside the full target.

Inside a requirement, choose **Link a decision** to select a decision from the same project. Its state appears in **Requirement traceability** in Verification & Release. Restored links remain visible as unavailable until you replace them in a local draft.

In a card's **Spec** view, open **Delegate a recorded recommendation** to give an eligible Spec session permission to apply one displayed recommendation. The panel shows pending and used grants. Revoke an unused grant from the same connection that created it. On a locally bound host, an ACP provider that supports HTTP MCP can become eligible on a follow-up turn in the Spec thread.

Use **Download intent bundle** to save the current target, accepted history, saved Design revisions and reviews, and release evidence history where available. You can review and restore a bundle in a project with no saved target. Restored history retains its original attribution. Inspect **Restored CLI adoption history** for archived source manifests, workflow receipts, CLI title changes, source review decisions, and returns to Spec. Running the work in the new project requires fresh adoption and approvals. Open **Verification & Release** to see restored candidates and evidence fingerprints. The original host holds repository files, logs, and release artifacts.

After restore, **Archived decision provenance** shows recorded links and fingerprints from the source project, including settled decision reviews. You can see which proposals were accepted or withdrawn, who reviewed them, and when. Use **Requirement traceability** to inspect the current links in this checkout. The downloaded bundle contains the full retained archive when the Product preview shows fewer records.

## Review the product design

After accepting a product baseline, open **Design** on web or desktop. Choose a **Design profile** in the editor for prompts about applicable artifacts and evidence. Add artifacts and link them to the requirements they address. Record which design areas apply, why, and where the supporting information came from. A static prototype lets you inspect an idea without running it.

Use **Artifact dependencies** when one artifact relies on another in the same Design revision. For example, link an endpoint design to the shared authorization contract it uses. When a task needs the endpoint design, its execution brief includes the linked contract. Saved dependencies can also be inspected on mobile.

For artifacts grounded in workspace files, enter their paths, choose **Inspect sources**, and use the captured digests in the draft. If a file changes during review, inspect it again and submit the updated design for review. On mobile, **Inspect design** shows the saved artifact names and their captured sources.

Choose **Submit design for review** to freeze the revision, then **Record review** to document what you examined, how you checked it, and any limitations or findings. Structural issues and blocking review findings prevent acceptance. Revise the design to address findings or to bring it up to date after the product baseline changes.

New greenfield work and existing greenfield cards linked to the product target require an accepted design for the current baseline before construction can start. A risk-first probe with a named uncertainty and a bound exit-zero Check can run while design review is pending. When replacing an accepted design, choose **Inspect affected work** before recording your review. Review changed artifacts, their declared dependents, and the work cards and approvals affected by accepting the replacement. If the listed work changes, refresh the impact and record your review again. Acceptance makes affected Plan approvals and their prior evidence stale.

## Find a project decision

On a supported server, open **Decisions** on web or desktop. Filter for **Open** or **Accepted** decisions in the selected checkout. Choose **Open decision** to see the question, its recommendation, and the actions available on its card.

For an accepted decision that governs Product work, open **Decision revisions** on its card. Preview the proposed answer and affected work, then record the proposal. Choose **Accept decision revision** after reviewing it, or withdraw the proposal. Review the Product baseline against the new answer before resuming affected work.

## Explore a project by stage

On web and desktop, open a project to see its map. Choose **Spec** for Product, decisions and acceptance criteria, **Plan** for Design, tasks and dependencies, **Execute** for active agents and their work, or **Ship** for checks, review findings and **Verification & Release**.

Select a feature to focus on it across tabs. Select the project name to zoom back out. Changing tabs or moving an item leaves approvals and work status alone. Use the feature’s stage tool to approve work, return it for revision or accept a change. Returning for revision preserves history and can make downstream approvals and evidence stale.

Drag a title bar to move a tool. Pin it to keep its position, resize it from the edges when selected, or collapse it to make room. Use **Outline** to find a tool offscreen. This device remembers your layout for each stage and feature. Open a linked agent, terminal, preview or worktree diff alongside your work where available. Existing thread links still open standalone conversations.

Use **New feature** to start work. In Spec or Plan, select an item’s header to edit it. To add a dependency, drag from the prerequisite task to the dependent task, or connect two design artifacts on a supported server. Double-click a dependency to propose removing it. Review the proposed connection, then choose **Review draft** to inspect your changes in the editor before saving. Save before leaving the project.

On a supported native server, choose **Architecture** to explore folders, files and symbols. Analysis runs on the connected machine. Source links and inferred dependencies help you inspect a change, but unresolved imports and partial results can leave gaps. In a feature with a worktree, compare against its Git base, then choose **Refresh** after external edits. You can start a task from a file in Plan. To ask your linked agent to explain source, review the message draft and send it yourself.

### Ask AI about a tile

On web and desktop, choose **Ask AI** in a tile’s header or right-click the header. Describe what the tile should do and what it should connect to. You can also select a tile and choose **Ask AI** in the command palette.

The connected environment runs the provider. The picker starts with the project’s [text generation model](./text-generation.md). Choosing another model here affects this conversation only. The selected provider receives project context across all four stages, including disconnected items, unsaved board drafts on this device and architecture information. It can request relevant source excerpts. Only use a provider you trust with that information.

Choose **Generate proposal**. Select a proposed change to visit its stage. Green outlines mark additions, amber marks edits, and dashed green or red connections show proposed links or removals. Refine the proposal in place, discard it, or choose **Apply to draft**. For a new feature, review the prefilled form and confirm creation separately. Use **Undo AI changes** before making another edit to undo a draft update.

Review and save the affected drafts in their editors. Save Spec before Plan and reconcile any draft marked stale. Asking about a running agent, source file or release can suggest related work. It cannot run commands, edit files, approve work or change evidence. This feature requires a supported native server with workflow operation and file read access.

### Board view

Choose **Board view** to use the four columns, completed shelf and card history. Drag between columns or use **Alt+ArrowRight** to advance and **Alt+ArrowLeft** to return work for revision. Choose **Map view** to go back.

## Plan a feature from a chat

In a Codex or Claude chat on web or desktop, ask the agent to plan a feature, for example "Plan a feature that exports the table as CSV". The agent creates a card, asks what it needs to know, and drafts the Spec in the same chat. Ordinary questions and requests to change code stay ordinary chat.

A feature panel above the composer shows the draft. Choose **Approve spec**, or **Ask for changes** and describe them in your next message. After approving the Spec, choose **Draft the plan**, then review and choose **Approve plan**. An approval covers only the version you see. If the draft changes first, the panel shows the new version and asks you to check it again. Run, review, and ship the feature from its card on the board.

- The card works in the checkout the chat uses. If the chat has its own worktree, drafts are saved there. No new worktree is created while you plan.
- A chat plans one feature at a time. Once the feature ships or its card is archived, the same chat can start another. To start another sooner, choose **Unlink from this chat**. The card and its drafts stay on the board.
- **Workflows** must be on, and your session needs permission to operate the board. The agent can't create or draft features in a project set to the **Manual** or **Assist** [autonomy mode](#set-autonomy-modes).
- If a draft stops, for example because you reached a usage limit, the panel says why. Choose **Try again** when you are ready. Nothing restarts by itself.
- With another provider, or on mobile, create and approve features on the board.

## Spec

Click **New feature** (**New card** in Board view) to start from **Start from idea**, **Import brief file**, or **Investigate codebase**. Choose an **Intake goal**, **Assistance mode**, optional HTML wireframes, and default launch settings. For a bounded fix, choose **Maintenance** and describe the reproduction, expected behavior, and acceptance check. The intake focuses on verification you still need to define.

- **Authoring and edits**: Use **Start Spec thread** / **Resume Spec thread** to work with an agent, or edit spec fields directly and click **Save spec**. Editing the spec after approval marks Spec approval and any downstream Plan approval stale.
- On a supported host, starting Spec with Codex or Claude lets the linked thread save Spec drafts and challenge concerns during its first turn. To let it save again later, choose **Authorize draft proposals** under **Spec draft authorization**. This starts another turn in the thread. Review and approve proposed changes in the board.
- Under **Acceptance criteria applicability**, record when a criterion does not apply. Carry that exact condition into the Plan procedure. Record a real observation of the condition before marking the criterion not applicable.
- **Brownfield context.** Record observed behavior with workspace source paths and limits. Link preservation obligations to those observations, list intended changes separately, and assign an owner and revisit trigger to each uncertainty. If a source changes before approval, investigate it again and use **Refresh source provenance** when saving the spec.
- Under **Observed source files**, use **Check source freshness** to compare the files captured during intake with the registered project folder. The check keeps the original capture and approval history. Paths without a prior capture have unknown earlier contents and presence.
- Use **Set preparation requirements** to assess the eight preparation areas and record supporting references. Inspect each preparation artifact from the card’s checkout before adding it. In Plan, bind downstream artifacts to the exact approved Spec artifacts they consume. Update stale files and bindings before approving or launching the change.
- In an unapproved brownfield, maintenance, or audit draft, its bound Spec thread can add new observations, preservation obligations, intended changes, and open questions. Review those additions alongside your existing context before approving Spec.
- **Guided exploration.** Use **Start exploration** to see the decisions that are ready for your input. **Next decisions** and **Previous decisions** move between batches. Use **Edit** to enter your choice or **Accept recommendation** to record the recommendation shown. **Explain**, **Recommend**, and **Unsure** leave the choice open. Use **Pause** to save progress and **Resume exploration** to continue later.
- Open **Decision prerequisites** to classify decisions, mark which ones are required for approval, and record what must be decided first. After changing a prerequisite, accept the affected decisions again in order. Mobile can inspect the saved prerequisites.
- **Uncertainty and follow-up.** Open a decision's follow-up to record the owner, affected work, and when to revisit it. An investigation can also record the question, method, expected result, and observations. On a supported server, save the investigation, choose **Inspect probe state and receipts**, then choose **Run source freshness probe** to compare the captured intake files with the current project. Review the dated receipt before making the decision.
- **Optional HTML wireframes**: Leave wireframes off for non-UI work (**Skip wireframes (non-UI)**) or choose **Enable wireframes** to inspect a sandboxed preview (**Fullscreen preview**, **View HTML source**).
- **Bounded challenge and approval**: **Start challenge** raises 0–3 grounded concerns. Set each disposition, click **Save challenge responses**, optionally run at most one **Synthesize** pass (your verbatim human answers are preserved), or complete **Manual fallback** (three answers plus `I acknowledge`). Add at least one acceptance criterion and resolve open decisions before choosing **Approve spec**.

## Plan

With an approved spec, configure your launch settings and click **Start Plan** (or **Resume Plan** to reconnect idempotently to the existing Plan thread). Plan-only edits update the plan while keeping Spec approval valid.

- **Design lenses and alternatives**: Mark each of the six design lenses (**UX**, **Functional**, **Architecture**, **Quality**, **Infrastructure**, **Delivery**) as **Applicable** or **Not applicable**, compare two materially distinct approaches, and record your **Selection rationale** (with at most one **Revise alternatives feedback** pass).
- **Strategy, granularity, and task dependencies.** Pick a **Planning strategy** (**Outcomes**, **Risk-first**, **Expand-contract**, **Custom**) and **Task granularity** (**Coarse**, **Balanced**, **Fine**). Set **Allowed files** and **Forbidden files** per task. If two tasks need the same file, put them in dependency order.
- Use **Parent task ID** to group related tasks in the same Plan. Set dependencies separately to control which tasks must finish first.
- Starting Plan with Codex or Claude lets the linked thread save Plan drafts for the current approved Spec during its first turn. Use **Plan draft authorization** to start another turn that can save drafts. Review the proposal and approve any Plan changes in the board. If the Spec approval changes, inspect the new scope before authorizing again.
- For an **Outcomes** strategy, choose **Declare planned outcomes** to record what each outcome means and link it to acceptance criteria and tasks. The declarations must cover every current criterion and task before you approve the Plan.
- **Required task outputs.** List files that must be present when a task finishes, using paths relative to its worktree. A missing output blocks completion and identifies the file to fix before you retry. Use planned checks to verify the result's behavior.
- Under **Declared testing intent**, specify the behavior to test, the interface to exercise, and any testing limitations. The approved task packet carries those instructions into Execute. Use check receipts to see what ran and what it observed.
- **Planned checks and criterion mapping**: Add **Argv-only planned checks** (direct executable arguments without shell operators such as `&&`, `|`, `$()`, `sh -c`, or `cmd /c`) and map 100% of acceptance criteria to **Automated**, **Manual**, or **External** evidence. Use **Add acceptance procedure** to record what to do, what to observe, and the phase and conditions for the observation. After plan approval, a supported check or a recorded observation of the current procedure and source supplies evidence. Simulated and later observations stay pending for change acceptance. Click **Save plan**, satisfy any remaining gates, and choose **Approve plan**.
- Choose **Use method catalog** when a criterion has alternative verification methods. Give each method its own procedure and expected observation. Approve the alternatives together with the Plan, then select one under **Acceptance method choices** in Execute or Ship. Changing the selection requires fresh evidence for that criterion.
- For an automated criterion with approved planned checks, choose **Exact stdout** to require exit code zero and matching output from every linked check. Spaces and the final newline are significant. This observation runs before delivery on the real checkout without additional fixtures.
- Choose **Check and human observation** when the result needs judgment after a check. Run the linked checks, then record what you observed in Ship. Rerunning a linked check requires a fresh observation. For **Not applicable**, enter a current linked check receipt ID and describe what established the approved applicability condition.
- For a test-first or regression-first task, give the task and a planned check the same command, then choose **Require ordered native check evidence**. Select the test and implementation files. For each attempt, record a failing native run before editing the implementation and a passing run afterward with the same test files. The receipts establish the observed order and results.
- In a risk-first Plan, bind a **Probe exit check** to the probe task’s exact command and select the dependent tasks. Run this check during or after the probe attempt. The dependent tasks require a current passing receipt and a completed probe.
- In an expand-contract Plan, choose **Require retirement evidence**. Assign compatibility, transition, and retirement tasks, bind a separate check to each prerequisite task, and inspect any required files. Retirement waits for the completed tasks, current passing receipts, and matching prerequisite bytes.
- To require a task verification command before completion, add its exact arguments to **Planned checks**. The task can finish after the runner records a passing receipt on its current source and approved Plan.
- Under **New or changed outputs**, list allowed file paths that must be created or changed during a task. Use the nonempty field when the result also needs content. Prepare the checkout before starting these tasks. The runner compares file bytes with the captured task start. Use checks or acceptance procedures to verify behavior.
- Use **Exclusive resources** when tasks share a schema, port, database, generated output, or deployment target. Assign the same kind and key to each competing task. For ports, use a key such as `tcp:43127`. Reservations apply across cards and worktrees in the same environment. A blocked task can start once the owning Execute attempt settles.

## Execute

Execute runs one mutating task at a time per card in the card's worktree as upstream dependencies finish. A checkout with an active task or an uncertain task outcome stays reserved for that card until the attempt settles. Cards in separate worktrees can run concurrently.

On web or desktop, open **Execution objective** in **Overview** to continue through several approved Execute cards. Sign in with a saved connection, select cards with prepared checkouts and saved launch settings, and set the maximum number of starts. LegionCode resumes the saved scope after an interruption if the approval, checkout, and session are still current. **Pause continuation** and **Cancel continuation** stop future starts. On mobile, choose **Inspect objective** to see blockers and receipts, pause future starts, or resume the saved scope.

To require verification before the objective completes, select one approved check on a card in its scope. Run it in **Execute** after the tasks settle, then resume the objective. You can also authorize the host to run that check once after execution settles. Completion requires the exact passing receipt for the current source and check executable. An interrupted automatic check stays blocked until its receipt can be reconciled. Inspect what ran before cancelling and authorizing remaining work again.

To run **Independent review** as part of the objective, select the cards to review and set their order. Each fresh review uses its card’s saved launch settings and one start from the objective’s limit. Completion requires a current passing receipt for every selected review. Use **Ship** on the card to accept a change after reviewing its evidence.

Select **Wait for change acceptance in Ship** to keep the objective open until every selected card has a current acceptance receipt. Accept the changes in **Ship**, then resume continuation so LegionCode can check the receipts against the current source. Release delivery uses the separate **Verification & Release** workspace.

Create a current release candidate with those same accepted changes and a full Git commit. In the objective, choose **Verify Git inclusion for this candidate** to check that it contains the accepted commits and record successful inclusion. Check integrated behavior and authorize delivery in **Verification & Release**.

If the objective blocks on findings or an uncertain Review launch, open its Review card to inspect the existing attempt. Resolve the findings or reconcile the attempt before authorizing remaining work.

- **Threads and contract diffs**: Open task threads and inspect **Worktree diff**. Any unexpected edits outside a task's allowed files are preserved in the worktree for review so you can choose **Return to Plan** or **Propose plan amendment**.
- **Blocked and unchanged tasks**: A task stays open, and its dependent tasks stay locked, when the agent reports that it is blocked or when it changes no allowed file. Read the reason on the task, then choose **Retry task**. If the task needs no edits, choose **Complete without changes** to record that decision yourself. If a task is only waiting for a planned check, run that check. The task finishes by itself once its checks pass on the current files.
- If the governing plan becomes stale while a task runs, completion stays blocked and the edits stay in the worktree. Review the plan before retrying.
- **Controls and recovery**: Use **Pause card**, **Resume card**, **Reconcile & resume** (when external workspace edits or interrupted actions must be reconciled), **Retry stage** / **Retry task**, and **Propose plan amendment** (which marks affected approvals and evidence stale). If a pending journal entry reports a conflicting file edit, save the external edit separately and restore the file to its pre-edit state before reconciling. If Execute startup was interrupted, LegionCode reconnects the saved attempt when it can identify the thread. If the outcome is unknown, the card stays blocked for reconciliation.

If the card's worktree is missing, you can still inspect its saved task history, checks and approvals. Put the worktree back at its original path, then refresh the card before resuming work.

- If the host cannot confirm that an interrupted Check stopped, the original checkout stays blocked. Keep it isolated while investigating. You can continue from trusted source in an independently verified checkout and collect fresh evidence there.
- Use **Record defect** after an attempt settles to requeue an affected task or rerun an approved check while keeping existing intent approvals. Choose **Implementation refinement** to revise the Plan. Changes to linked product intent go through a new **Product** baseline review.
- **Planned checks and independent review.** Use **Run check** or **Re-run check** for snapshot-bound receipts and **Start independent review** for a fresh review thread. Resolve findings with **Fix in code**, **Accept risk**, **Dismiss**, or **Defer**. Checks and review compare captured source before and after the run. The capture covers tracked and nonignored files in Git workspaces. If capture fails or the source changes, rerun the affected check or review against the intended checkout. When you record acceptance, LegionCode rechecks captured evidence against current source. If it finds a change, refresh the card and verify the current checkout before recording another observation. Each planned check has a 15-minute runtime limit and a 1 MiB limit per output stream.
- Planned check receipts also capture the direct executable and launch environment. Rerun a check after replacing its executable or changing its launch environment.
- On a Linux host with Bubblewrap, use **Read-only Check inputs** in Plan to bind a single inspected Python file. Run the check manually. The receipt identifies the copied file and sandbox. The sandbox cannot read the workspace or use the network, and it uses the host Python toolchain. An unavailable sandbox or unresolved run leaves the check unverified.
- Use **Required network denial** in Plan to require network isolation for a specific Check, Execute, or Review. A Check meets this requirement only through the isolated Linux route above. Provider Execute and Review stay blocked while the requirement applies. Approve a new Plan after adding or removing a requirement.
- **Effective execution assurance.** Open the Execute disclosure to see which controls the selected route enforces, which detect changes after a run, and which are advisory or unknown. An adopted `sandbox.requireHardened` policy blocks Execute, Review, and planned checks when the route has no verified hardened sandbox. Acknowledgement records the limitation.
- **Provider token usage.** Open **History** to see reported input and output counts for the main agent’s initial provider attempt. Missing or incomplete counts appear as unknown or partial.

## Ship

Review **Acceptance readiness** alongside **Worktree diff**. When checks are failed or stale, findings remain unresolved, or acceptance criteria lack current evidence, select **Go to fix** to jump directly to the blocking item.

Open **Native Review remediation** to inspect findings carried over from earlier Reviews. After making a fix, run the applicable Checks and a fresh independent Review, then record the current evidence for the original finding. For a dismissal or risk acceptance, record the exact scope and reason. A deferral needs an owner and keeps the finding open.

Record per-criterion verdicts (**Pass**, **Fail**, **Not applicable**) with **Record observation**, then choose **Accept change** to record a **Change acceptance receipt** for the tested source snapshot. Use the separate **Commit**, **Push**, and **Create PR** actions through [source control](./source-control.md). Committing exactly the accepted files in one commit keeps the change accepted. A commit that adds, leaves out, or rewrites files needs a new acceptance.

## Verify a release candidate

On web or desktop, open **Verification & Release** after accepting a product baseline and at least one change. Create a candidate with the selected capabilities, accepted changes, integrated source, artifact, and destination. Define the expected result and verification procedure for each applicable journey and requirement. Mark procedures that need the delivered artifact as **After delivery** and confirm when you have the access they require.

For a **Before delivery** procedure, choose **Add native release check** to bind a direct command, expected exit code, and optional exact standard output to the candidate. Use a full Git commit and its matching clean checkout. Run the approved check, inspect the receipt, and record the verification observation. LegionCode checks the source and runner at both ends of the run. If the host observed the process end without a usable result, a fresh authorized user can run the check again. An unobserved outcome keeps the affected checkout reserved until it can be reconciled.

For a result that needs an observation period, choose **Ongoing observation window** and enter its duration in seconds. The window starts when the candidate’s managed delivery is recorded. After it ends, record what you observed over that exact period. Mobile displays the declared duration and the delivery and timestamps recorded with the observation.

Record **Procedure error** when the procedure could not run as approved, or **Inconclusive** when the observations do not establish the expected result. Either leaves the criterion unverified and records what needs another observation.

For a criterion that needs an account, tenant, or other external dependency, use **Add setup handoff** to name the capability, affected environment, owner, setup action, and how to validate access. Use **Record access validation** after performing the approved procedure in the real environment. On mobile, you can record that validation from the procedure's handoff in **Verification & Release** when your connection has permission. Record fresh criterion verification after revalidating access.

Record which accepted changes you confirmed in the integrated build, then collect procedure observations against the source, artifact, and destination you actually verified. When pre-delivery evidence is ready, choose **Authorize manual delivery** and enter the exact operation and procedure. Choose **Begin manual delivery** from the same connection, carry out the operation in your delivery tool, then **Record delivery outcome**. If the outcome is unknown, inspect the destination and reconcile it before attempting another delivery. After delivery, record the remaining observations.

If your project has a configured local artifact target, use **Authorize local artifact delivery** and review the host's installation procedure. Choose **Run local artifact delivery** from the authorizing connection. After an interruption, choose **Reconcile local artifact delivery** to verify the installed file. Continue with the candidate's required post-delivery observations after the host records delivery.

For a Git-backed candidate, enter the integrated source as `commit:` followed by the full commit ID. In a real, passing integration observation, choose **Verify the accepted changes in Git** to check that the candidate contains each selected change’s accepted commit. Each acceptance receipt needs a verified clean checkout bound to its commit. Open **Observation history** to inspect the verified commits.

After recording the native check of the combined candidate, open **Native integration ref** and inspect the current and desired commit. Advance the ref on web or desktop to record the verified candidate in the environment's LegionCode-owned Git ref. If the commits diverge, combine both histories in your checkout, keeping the accepted commits in the new candidate's history. Create and verify a new candidate for the combined commit before advancing.

Open **Integration ref recovery** to inspect an interrupted advance even if its candidate has changed. On web or desktop, check the stored attempt against the current Git ref. LegionCode can confirm an exact commit match while preserving that the original writer is unknown. A different, missing, or unreadable ref leaves the attempt reserved.

After restoring an intent bundle with integration receipts, open **Restored integration ref history** in the same workspace to inspect the original records.

After an execution objective records Git inclusion, open **Objective release Checks** in the objective. Select the approved native Checks in run order and authorize them for the current candidate. The queue shows each Check receipt and observation. If the host can confirm an interrupted Check ended, it offers reauthorization when safe. Manual delivery needs its own authorization.

If the accepted requirement allows a delivery exception, open **Delivery exceptions** to authorize one for its exact criterion, candidate, and manual operation. Record the reason, consequences, owner, and revisit condition. Delivery under that authorization appears as **Delivered with exceptions**. The requirement still needs current verification before it can count toward target completion.

**Target completion** tracks the entire accepted baseline. Compatible deliveries can contribute scope when they share the approved baseline, source, artifact, destination, and access setup. Full completion requires combined verification of the target and its finish conditions. Open **Completion details** to see which candidates contributed evidence.

Open **Requirement traceability** under **Target completion** to inspect accepted Design references, linked work, and exact release observations. For a current approved Plan, the trace groups the criteria and tasks carried by each declared outcome and flags missing or stale links. Release evidence has its own status and recorded observation. Use **Next requirements** to continue through larger targets.

Open **Historical release candidates** to inspect a replaced candidate's baseline, source, artifact, destination, and approval details.

## Import an existing CLI project

Choose **Import CLI project** to bring an existing `.legion-cli` workspace into the board. **Preview import** inspects the workspace-relative directory (`.legion-cli` by default). If the project contains multiple specs, choose the one to import and preview it. **Apply import** creates or re-syncs the card from the previewed source. If the source changes, preview it again.

Once a card has native edits, open **CLI source reconciliation** to compare the imported and current source digests and card revisions. For a supported policy-2 card in its original checkout, open the native card and choose **Reconcile CLI title** in Spec. Compare the last imported, current native, and current CLI titles before accepting the change. An independently edited native title needs manual review.

After reconciling a supported title change, open **CLI source review** and choose **Prepare source review**. Compare the source digests, resolve any blockers, and record your reason before choosing **Accept source revision** or **Reject source revision**. An accepted source revision still needs a fresh native Spec approval. Confirm and approve the Plan separately.

To bring a reviewed card back from Plan, Execute, or Ship, open **Reviewed CLI source returns** under **CLI source review** in Spec. Compare the current CLI source and give a reason to reopen it. The original checkout must be available and idle. The return preserves the earlier review and requires fresh source mappings and separate Spec and Plan approvals. You can inspect the recorded reason in History.

To reinstate the original title after accepting a CLI title revision, restore the exact original CLI source in its checkout using Git or your editor. In Spec, open **Original CLI source restorations** under **CLI source review**, compare the original and current titles, and confirm the restoration with a reason. The card returns to Spec and needs fresh mappings and separate Spec and Plan approvals. The previous review and the restoration are available in History.

If an imported card uses the original checkout and an active CLI marker is reported, stop or recover that CLI run before starting native work or checks again.

For imports with captured source files, changes to CLI source also block checks and execution in the original checkout. Preview the CLI source again and open **CLI source reconciliation** to inspect the captured differences. Use a verified isolated worktree to continue native work while reconciling the source changes.

For a policy-2 source, **Declared testing methods** shows the intended behavior, test interface, and recorded limitations. Review any diagnostics before using the declarations to plan native verification. Evidence of test order comes from the actual executions.

Under **Historical CLI receipts**, open the recorded integration execution to inspect the original commands, recorded outcomes, and log availability. The same history is available from restored CLI adoption history. Run a current native Check when the Plan requires fresh evidence.

On an active adopted card in **Execute** or **Ship**, open **Adopted verification output** and inspect a task-owned Check with one declared output. Choose **Run to observe output** to record the file's before and after identity. The receipt contains file metadata. Passing Checks are recorded separately. Open **Recorded output observations** to inspect earlier receipts, including observations for a Check removed from the current Plan.

Open **Source design comparisons** to review the alternatives, the recorded choice and its rationale, and any earlier comparison files. Treat the recorded choices as historical when preparing native approvals.

Open **CLI assistance history** to inspect the original guidance mode, source cursor, and decision references. Use the current native card controls to continue your work.

- Imports preserve source IDs, provenance, tasks, decisions, assumptions, acceptance criteria, and blocked task states — even if gitignored check log files are missing.
- Active CLI runs are refused for takeover until stopped.
- Imported CLI receipts remain marked **Historical** until revalidated natively.
- Unsupported adopted policies name the blocked control. Acknowledgement records the limitation. Required controls still need a supported route or an authorized policy change.
- For a policy-2 specification, expand **Preparation source review** to inspect its stage decisions, unresolved decisions, and source artifacts. Open **Declared knowledge sources** in the preparation proposal or saved Spec to see the paths and digests of declared files. **Native adoption compatibility** shows whether the selected source can become a native draft and names any blocked obligations. Preview again after repairing missing or stale source inputs.
- **Source component assurance set** shows the original ordered validators when each has its own acceptance criterion and declared JSON contract method. On web or desktop, select each configured validator asset, preview the whole set, and bind it after review. Confirm the mapped Plan and run every member against its approved inputs. An unavailable, stale, or failing member keeps the assurance incomplete.
- In Product, choose **Inspect archived validator evidence** to see the original order, criterion, binding, and available outcome for a set carried in portable history. The records are read-only. Run the current approved validators to collect current evidence.
- Choose **Adopt native draft** when the preview is compatible. Review and confirm the saved Spec mapping, then approve the Spec. In Plan, use **Load mapped Plan fields** when available, finish the native design fields, and save. Confirm the saved Plan mapping, then approve the Plan before starting Execute.
- If the Spec has imported decision prerequisites, review and adopt them. Resolve the required decisions in the order shown before confirming the Spec. The original answers stay in history.
- When an imported Design decision contains a supported comparison, expand it under **Review imported decisions**. Inspect the source recommendation and historical selection, then record your own option and rationale for each required comparison. On mobile, open **Inspect source comparisons** after the decision prerequisites have been adopted.
- When compatibility asks for local acceptance method details, open **Prepare imported acceptance methods** in Plan. Review each source procedure, identify its local observation and fixtures, then load the methods and save the Plan. Confirm the local methods before confirming the Plan mapping. If several methods were approved, choose one in the native acceptance flow before recording evidence.
- A criterion can offer a task Check and human procedures as alternatives. Give the task Check a local procedure while keeping its assigned task and source command. After choosing a method, record the evidence that method requires.
- For an imported integration Check, confirm its exact source command and expected observation under **Prepare imported acceptance methods**. Supply the local procedure, pre-delivery boundary, and fixtures, then confirm the saved local method. An observation that requires judgment still needs a separate recorded result after the command runs.
- For a supported component validator, open **Component assurance** on the adopted Spec. Enter the asset ID from your environment operator, inspect the original criterion and validator, and bind the asset before confirming the Spec mapping. If the criterion offers both a Task Check and Assurance, choose **Inspect bound validator** while preparing the imported methods in Plan and confirm the local details for the Task Check. After Plan approval, choose one method in Execute or Ship and collect its evidence. When you choose Assurance, a current trusted pass is required for change acceptance. Selecting Assurance again requires a fresh run.
- If compatibility asks for ordered testing evidence, load the mapped Plan fields and edit the affected tasks. Choose the exact planned Check, then identify the test and implementation paths. Confirm the saved Plan mapping after adding those details.
- A mapped Plan leaves task granularity unset when the source omitted it.
- When a source strategy needs local Plan details, load the mapped fields and finish the missing controls. A risk-first Plan can need an exact exit Check for its probe. An expand-contract Plan can need compatibility and transition assignments with their exact Checks. Keep the source prerequisite identities when adding those controls.
- **Proposed native checks** shows arguments for supported commands whose original criterion and scope could be validated. Review the expected observation and mapping diagnostics before relying on a proposal.
- **Historical acceptance receipt** shows the original CLI observation and recorded method selection. When the source has no evidence boundary, it appears as unrecorded. Revalidate historical evidence before relying on it for native acceptance.
- **Source planning strategy** shows the original outcomes, investigation or migration references, and inspected prerequisite digests. Resolve missing references and changed prerequisites before relying on the strategy.

## Use the workbench

Inside a project, the board header also switches between **Overview & Control** (the board described above), **Loop DAG & Runs**, **Harness & Context**, and **Codify & Archive**. The extra layers appear when the server supports the workbench.

## Set autonomy modes

Each project has an **Autonomy mode** that governs what agent threads may do without asking:

- **Manual**: Disables autonomous MCP tool execution so agents advise while you run edits and checks yourself.
- **Assist**: Restricts agents to read-only workspace, card brief, and context-pack inspection.
- **Delegate**: Allows scoped task edits, worktree diffs, and verification checks within the active contract, pausing at stage approvals and human gates.
- **Automate**: Runs bounded goal and repair loops end to end once runtime qualification passes, still pausing whenever a blast-radius human gate is reached.

Only an authenticated client session can change the autonomy mode; agents cannot escalate their own mode.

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

Enable **Settings → Labs → Workflows** for the machine, then open **Workflow board** from the thread list filter bar or menu, a project's overview in **Settings → Projects**, or the command palette (`Cmd+K` on iPad).

Drag the touch map to explore a stage. Tap a feature and choose **Open focused tools** to inspect it. Your selection carries across stages on this device. Choose **Project map** to clear it. **Explore architecture** opens the project’s source map on supported machines.

On mobile you can switch between **Spec**, **Plan**, **Execute**, **Ship**, and **Completed**, inspect artifacts, **Worktree diff**, and **History**, open **Linked threads**, confirm a saved CLI Spec or Plan mapping, run **Approve spec**, **Approve plan**, **Resolve finding**, **Save observation**, and **Accept change**, **Pause** / **Resume** / **Reconcile & resume**, retry failed or stale steps, and **Return for revision**. On a supported environment, you can bind and run a trusted component validator on an adopted card. Card creation, Spec and Plan authoring, HTML wireframe previews, CLI project import, and acknowledging blocking imported CLI policies remain on desktop and web.

The board shows the selected project's accepted target and capabilities without linked cards. On supported servers, **Verification & Release** shows the current release candidate and how many accepted capabilities have been delivered, verified, or remain open. Open **Inspect objective** to authorize and inspect post-inclusion release Checks. Use **Native integration ref** and **Integration ref recovery** to inspect ref receipts and interrupted attempts.

On mobile you can also inspect read-only **Autonomy mode**, **Qualification**, **Computational** and **Inferential** sensor readiness, **Context pack** budget summaries, and active **Blast-radius human gates**. Editing workflow YAML or DAG definitions and updating `.harness/policy.json` remain on web and desktop.
