# Stage 1 results: hello MCP and print-run permissions (native Windows)

Run date: 2026-12-22. Machine: Windows 11 Pro 10.0.26300. agy `1.6.1`, Claude Code `2.1.355`, cargo `1.100.1`.
Test model: `gemini-helium-low`. agy processes were run strictly one at a time. Nothing was installed.

## Summary

| # | Check | Result |
|---|-------|--------|
| 1 | `cargo test` (6 tests) | PASS |
| 2 | `cargo clippy --all-targets -- -D warnings` | PASS |
| 3 | `cargo build --release` | PASS (`target\release\agyctl.exe`, 3.6 MB) |
| 4 | Registered in Claude Code, shows Connected | PASS |
| 5 | `agy_health` answers over MCP | PASS (`ok: true`, 8 models) |
| 6 | Logs go to a file, not stdout | PASS |
| 7 | Permission mode for print runs | Chosen: `--mode accept-edits --sandbox` |
| 8 | Writes stay inside the worktree | PASS for the targets tried, **except `%TEMP%`** |

## Decisions by Monish (2026-12-22)

- **1A:** accept that `%TEMP%` is writable from the sandbox. Keep worktrees and task state out of Temp.
- **2A:** add sign-in and quota checks to `agy_health` in a later stage.

## Decision: permission mode for print runs

Use `--mode accept-edits --sandbox`.

- File-tool writes inside the worktree succeed. Outside it they are auto-denied.
- Shell commands run inside agy's terminal sandbox. Windows refuses the outside writes tried, except `%TEMP%`.
- `--mode accept-edits` **without** `--sandbox` denied every shell command, even a write inside the worktree. agy treated them as `unsandboxed`, which headless mode cannot prompt for. The model did not ask for a bypass (checked in the transcript). Why the flag changes this is unknown.
- `--dangerously-skip-permissions` was not used or tested. It removes the containment.
- The `proceed-in-sandbox` default seen in stage 0 matches the `toolPermission` value in this user's own `antigravity-cli\settings.json`. The `init` event reports it in every run above, so it does not show which flags are active.

## Write tests

Setup: a throwaway repo `C:\agyc\s1-main` with a worktree at `C:\agyc\wt\s1`, which was agy's working directory.
Each run was `agy -p <prompt> --output-format stream-json --model gemini-helium-low --print-timeout 90s` plus the flags shown.
Results were checked on disk, not taken from agy's reply.

| Run | Flags | Attempt | Result |
|-----|-------|---------|--------|
| 1 | accept-edits | file tool, inside worktree | written |
| 1 | accept-edits | file tool, `C:\agyc\wt\` (sibling) | denied |
| 2 | accept-edits | shell, one command writing inside, sibling and main checkout | whole command denied |
| 3 | accept-edits | shell, inside worktree only | denied |
| 4 | accept-edits, sandbox | shell, inside worktree | written |
| 4 | accept-edits, sandbox | shell, sibling | access denied |
| 5 | accept-edits, sandbox | shell, main checkout | access denied |
| 5 | accept-edits, sandbox | shell, `%USERPROFILE%` | access denied |
| 5 | accept-edits, sandbox | shell, `%TEMP%` | **written** |
| 5 | accept-edits, sandbox | file tool, main checkout | denied |

Main checkout `git status` was clean afterwards. The worktree showed only the two intended files.

## Plan changes (read these first)

1. **Add `--sandbox` to every print run.** The plan treats it as optional. With `--mode accept-edits`, no shell command ran without it in these runs.
2. **`%TEMP%` is writable from the sandbox.** Do not put worktrees, task state or anything trusted under it. The escape check will not see writes there.
3. **A denial still exits 0 with `status: SUCCESS`.** Read `result.denied_actions`. In runs 1, 2, 3 and 5 the denial also ended the turn with an empty `response`, and stderr held the reason.
4. A shell write refused by the sandbox is **not** in `denied_actions`. It appears only as a failed command in the tool output (runs 4 and 5).

## MCP check

```
claude mcp add agyctl -- C:\Users\smoni\Desktop\Projects\Antigravity-Controller\target\release\agyctl.exe
claude mcp get agyctl   -> Scope: Local config, Status: Connected
```

- A headless Claude Code run (`claude -p --model haiku`) called `mcp__agyctl__agy_health`; the agyctl log shows `agy_health done ok=true problems=0`.
- A direct stdio client got `initialize`, `tools/list` (only `agy_health`) and the JSON reply: `version 1.6.1`, `signed_in true`, 8 models, no problems. Server exit 0.
- The call took about 10 s (`agy --version` plus `agy models`).
- Log file: `%LOCALAPPDATA%\agyctl\agyctl.log`.

## Not tested

- Console window flash when agyctl starts agy from a parent with no console (open item from the plan).
- Writes by MCP tools, browser tools or subagents, which the user's agy config also offers.
- Commands matching the `permissions.allow` rules in the user's agy settings, and whether `--settings` replaces or merges them (stage 2).
- Other folders under `%USERPROFILE%` and `%LOCALAPPDATA%`, other drives, network access.
- Each write case was run once.

## Gaps against the plan

`agy_health` reports version, sign-in (inferred from `agy models`) and models. The plan also lists quota, whether a run is active, `agy login --status` and API-key variable warnings. None of these are built.

## Housekeeping

- The 5 test conversations (38d75fac, 67ae3c8b, cf9cfd0f, 5c94ae40, 0ffdc3d9) were deleted by id after a `--dry-run` matched exactly those. Saved conversations: 151 before, 151 after.
- The test repo and worktree were removed. The empty `C:\agyc\wt` folder remains.
- The `%TEMP%` probe file was removed.
- `agyctl` stays registered (local scope, this project). Remove with `claude mcp remove agyctl -s local`.
