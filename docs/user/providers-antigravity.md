# Antigravity

LegionCode runs the Antigravity command-line tool, `agy`, on your selected environment, with
the Google account that is signed in to that tool. LegionCode does not install the tool or sign
you in.

## Set up Antigravity

1. Install the [Antigravity CLI](https://antigravity.google/docs/getting-started) on the
   environment that runs your project.
2. In a terminal on that environment, run `agy login` and finish the browser sign-in.
3. On web or desktop, open **Settings > Providers**, choose the environment, and enable
   Antigravity. If you signed in after enabling it, use **Refresh provider status**.

If LegionCode cannot find the tool, set **Binary path** to its `agy` executable. Update the tool
yourself; LegionCode uses whichever version is installed.

The provider's status tells you whether the tool is installed and, separately, whether it is
signed in. LegionCode learns this by asking the tool for your models and never reads your
credentials. If the tool cannot answer, for example while offline, the status says that sign-in was
not checked.

## Models and threads

The model list comes from your Antigravity account, and each thinking level is its own entry, such
as **Gemini Carbon (Low)**. A new thread starts on the first model that the tool lists. Before each
message, LegionCode asks Antigravity to confirm the model you picked. If your account cannot use
it, the message stops and asks you to choose another model.

If the list cannot be loaded, the picker shows only **Antigravity default**, which leaves the
choice to the tool.

Antigravity creates empty `.gemini/skills` and `.agents/skills` folders in the
workspace when a session starts. Git does not track empty folders, so they never
appear in commits.

Use Antigravity's native `/plan` command for planning. Tool approvals follow [Permission modes](./permission-modes.md).
Questions with fixed choices still need one of the offered answers, even in
**Full access**.

On web and desktop, [Edit from here](./composer.md#edit-an-earlier-prompt) works with
Antigravity. Antigravity cannot rewind its own conversation, so the next turn
starts a fresh Antigravity session and LegionCode sends it the kept conversation,
without the turns you removed.

Use `/compact` to summarize a long conversation when your Antigravity runtime
offers that command. If it is unavailable, update the Antigravity tool
or send `/clear` when you need a fresh context.

### Skills and attachments

Put project skills in `.agents/skills`. LegionCode also reads `.gemini/skills` and the
legacy `.agent/skills` directory. Among these project locations, the first copy
wins in this order: `.gemini/skills`, `.agents/skills`, `.agent/skills`. See
[commands and skills](./composer.md#commands-and-skills) for invoking them.

Skills for every project go in `~/.gemini/config/skills` or
`~/.gemini/antigravity-cli/skills`. Antigravity does not read `~/.agents/skills`,
so a skill there only appears when the project itself is your home directory.

Antigravity receives images and audio directly, and reads PDFs and text files as
documents. On macOS and Linux, an MP4 video up to 20 MiB
is sent as video to Gemini models. Other attachments, and videos for other models, are passed as a
saved file path for the agent to inspect with its tools.

### Subagents

Antigravity groups subagent activity into batches. Open a batch and select
**Subagent work** (**Work** on mobile) to read each child's role, prompt, and recent steps. This view
is read only: you cannot message or control individual subagents, and an idle
batch does not confirm that every child succeeded. If Antigravity did not record
which children a batch started, the view says so. See
[agent work](./thread-sidebar.md#inspect-agent-work) for where to inspect
activity.

## Accounts and removal

Antigravity keeps one Google account per computer. If you add several Antigravity entries, they all
use that account. Sign-in methods, API keys, and Google Cloud settings that you saved in an earlier
version are kept but not used.

To switch accounts, run `agy logout` and then `agy login` in a terminal on the environment, and
refresh provider status. This also changes the account that Antigravity uses outside LegionCode.

Disabling the provider keeps your sign-in, thread history, and workspace files. To remove
Antigravity itself, uninstall the tool.

## Run a native goal

When your Antigravity runtime offers `/goal`, send `/goal` followed by a verifiable
objective. Antigravity keeps working until it completes the goal or you cancel it.
If the command is missing, update the Antigravity tool, then refresh provider status.

Use Stop to interrupt a running goal, then ask Antigravity to stop pursuing it
before starting more work. Ordinary follow-ups wait until the running turn ends.
LegionCode does not support Antigravity goal status, pause, resume, or clear commands.

## Check access and troubleshoot

Open **Usage > Limits** to see the remaining Gemini and shared Claude/GPT allowances
for Google sign-ins. Each group has separate five-hour and weekly limits and reset
times. Limits refresh with provider status and include usage outside LegionCode.

To check access and reload models, use **Refresh provider status** in web or desktop
provider settings, or **Refresh models** in mobile thread settings. If asked to
sign in again, run `agy login` in a terminal on the environment.

If Google reports `SUBSCRIPTION_REQUIRED`, an account restriction, or a usage limit,
follow the provider's message and any retry time. See [Google's account plans][plans]
for eligibility.

[plans]: https://antigravity.google/docs/plans
