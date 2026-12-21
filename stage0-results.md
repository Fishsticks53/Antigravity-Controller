# Stage 0 results: agy headless spike (native Windows)

Run date: 2026-12-21. Machine: Windows 11 Pro 10.0.26300. agy `1.6.1` at `C:\Users\smoni\AppData\Local\agy\bin\agy.exe`.
Test model: `gemini-helium-low`, to keep quota use small. All test prompts ran in `scratch-repo/` (its own git repo, one `init` commit, never modified by agy).
No API keys were used or set. Nothing was installed. agy processes were run strictly one at a time.

## Summary

| # | Check | Result |
|---|-------|--------|
| 1 | Installed and signed in | PASS |
| 2 | Print mode `stream-json`, stdin closed | PASS. #76 did **not** reproduce |
| 3 | `--print-timeout` gives exit 3, no leftover processes | PASS |
| 4a | `CREATE_NO_WINDOW` shows no console | PASS (0 windows seen) |
| 4b | `conhost --headless` wrapper | FAIL (not usable as a wrapper) |
| 5 | Fresh run starts a new conversation | PASS |
| 6 | `--conversation <id>` resumes the same conversation | PASS |

Quota used by the whole spike: about 1% of the five-hour limit (`agy usage`: 100% to 99%). Weekly limit still 100%.

## Plan changes (read these first)

1. **Use `CREATE_NO_WINDOW` directly. Drop the `conhost --headless` wrapper.** In this form it exits 0 in 0.1 s, never runs or relays the child, and emits only terminal escape codes (details in section 4).
2. **Print mode works over plain pipes, so `transcript.jsonl` is a fallback only.** Keep reading it as a safety net for #76, but it is not a primary path. Path: `%USERPROFILE%\.gemini\antigravity-cli\brain\<conversation_id>\.system_generated\logs\transcript.jsonl` (`transcript_full.jsonl` sits next to it).
3. **Default permission mode in print mode is `proceed-in-sandbox`** (shown in the `init` event). `run_command` ran with no prompt, but inside a sandbox. `ping` failed with "Unable to contact IP driver. General failure." (exit 1). Stage 1 must decide on `--mode` / `--dangerously-skip-permissions` and test **file writes**. I did not test writes, so this is unknown.
4. **Startup cost is about 10 to 13 s per run, even for a "pong" prompt.** Each run also launches the MCP servers from the user's own agy config (figcraft-cli, playwright-mcp, figlens via npx). They are all cleaned up on exit. Disabling MCP for controller runs (`agy mcp disable`, or `--settings`) would probably cut startup time. I did not test this.
5. **`--print-timeout` counts from the start of the turn, not from process start.** A 15 s limit ended the process at 23.5 s and 24.6 s wall time. The controller's own hard-kill deadline must be larger than the agy timeout plus about 10 s.
6. **Every print run is saved as a conversation** (151 to 157 after 6 runs). The controller needs a cleanup policy. `agy conversations clean <id...>` deletes specific conversations (verified on the 7 spike ones, with `--dry-run` available), so the controller can remove its own by id without touching the user's other conversations.
7. **A user pre-tool hook rewrote a tool call's arguments** ("A pre-tool hook changed the arguments of this tool call before it ran. Changed: CommandLine."). The user's agy config can alter the agent's commands, so the controller should not assume a command runs verbatim.

## 1. Installed and signed in

```
agy --version   -> 1.6.1                      exit=0
agy models      -> 8 models, exit=0   (gemini-helium-{low,medium,high,xhigh}, gemini-4-hydrogen-{low,medium,high,xhigh})
agy usage       -> Weekly 100%, Five Hour 100% (before testing)
agy server status -> "Status: inactive"
```
`agy models` fetched the list from the account, and print runs executed, so the subscription sign-in works. I did not read the credentials or account files. `(Get-Command agy).Version` reports `0.0.0.0`, so use `agy --version` for the version.

## 2. Print mode with stream-json

Harness: a .NET `ProcessStartInfo` with stdin, stdout and stderr redirected, `CreateNoWindow=true`, `WorkingDirectory=scratch-repo`.

```
agy.exe -p "Reply with exactly: pong. Use no tools." --output-format stream-json --model gemini-helium-low
```
- **Stdin closed immediately:** exit=0, 12.6 s, stdout 2318 bytes, stderr 0. Events: `init`, `step_update` (user_input DONE; agent_response ACTIVE then DONE), `result` (`status":"SUCCESS"`, `response":"pong.\n"`).
- **Stdin pipe left open and never written:** exit=0, 10.3 s, stdout 2318 bytes. Same events, no hang.
- Output is NDJSON, one object per line, with a trailing blank line. `init` carries `conversation_id`, `model`, `cwd`, `tools[]` and `permission_mode`. Token usage is in `step_update` and `result`.
- **#76 (empty stdout without a terminal) did not reproduce** in either configuration, over anonymous pipes.
- **`transcript.jsonl` fallback checked:** the file exists for that conversation (811 bytes) and holds the user input (step 0, `USER_INPUT`) and the model reply (step 1, `PLANNER_RESPONSE`, content `pong.`). It also records the model, token counts and timestamps, so it is a usable fallback.
- **Anomaly:** the open-stdin run (pid 19464) left a 0-byte file `...\antigravity-cli\crashes\crash_19464_*.log`, although the process exited 0. It was gone by the end of the spike and I did not see it again. I could not reproduce it, so I treat it as benign.

## 3. Timeouts and process cleanup

First attempt (invalid): a `ping -n 100 127.0.0.1` prompt with `--print-timeout 20s`. The sandbox made `ping` fail at once, the run finished in 17.8 s (exit 0), and the timeout was never reached. This is what exposed the sandbox behaviour in plan change 3.

Valid test:
```
agy.exe -p "Use the run_command tool to run exactly: powershell -NoProfile -Command Start-Sleep -Seconds 120 and wait for it to finish, then reply done." --output-format stream-json --model gemini-helium-low --print-timeout 15s
```
- Run 1: exit=**3**, 23.5 s, stdout 2537 bytes, stderr 348 bytes.
- Run 2 (with 0.7 s process polling): exit=**3**, 24.6 s.
- Final `result` event: `"status":"ERROR"`, `"error":"print timeout after 15s with the turn still in progress; the response is partial"`, `"finished_reason":"print_timeout"`.
- stderr: `[agy] print timeout after 15s ...`, `error: ...`, and `AGY_ERROR: {"short_error":"...","status":"DEADLINE_EXCEEDED","retryable":false,"reason":"print_timeout"}`.
- **Process tree.** During the run, agy's direct children were: conhost.exe, figcraft-cli.exe, node (playwright-mcp), and cmd to npx to node to figlens.exe. Polling also caught the tool child: a `powershell.exe ... Start-Sleep -Seconds 120` (ppid = agy) with a second `powershell.exe` below it. After exit (4 s later): **no leftover** sleep processes, agy, figcraft, figlens or node processes. The earlier full before/after process diff also showed nothing left behind from agy.
- The exit code is 3 and the error is also in the final `result` event, so the controller can detect a timeout from either.

## 4. Console window

Detector: an in-process thread polling `EnumWindows` every 10 ms for visible windows of class `ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS` or `PseudoConsoleWindow`.
- **Positive control:** `cmd.exe /c timeout /t 2 /nobreak` with `UseShellExecute=true` produced 2 windows (`Windows Terminal`, `PseudoConsoleWindow`). The detector works, and the default terminal on this PC is Windows Terminal.
- **4a. `CREATE_NO_WINDOW`** (`CreateNoWindow=true`): exit=0, 27.3 s. The prompt made agy run `powershell -NoProfile -Command Start-Sleep -Seconds 3`. Events `init, step_update x6, result`. **0 visible console or terminal windows** appeared, although agy spawned a tool child and its MCP servers. #2676 did **not** reproduce here.
- **4b. `conhost.exe --headless <agy> ...`**, with and without quotes around the path: exit=0 in 0.1 s. stdout contained only terminal escape codes (`ESC[?9001h ... ESC]0;C:\WINDOWS\System32\conhost.exe`). A control `conhost --headless cmd.exe /c echo hello` printed no "hello". The child is not run or relayed, and the exit code is always 0, which would hide failures. No windows appeared, but it does not work.
- **Caveat:** my harness parent already had a console (hidden). A console-less GUI or Tauri parent was not tested. Re-check that case once the Rust code exists. A flash shorter than 10 ms could also be missed.

## 5. No auto-resume of old conversations

- Before and after: `agy conversations list` went from 151 to 157 saved conversations after 6 print runs, matching my 6 runs exactly.
- Each run's `init` carried a **different** new `conversation_id`. All runs used the same working directory (`scratch-repo`), so the cwd does not cause a resume (#1884 did not reproduce).
- No run used `--continue` or `--conversation`. Each fresh run started at `step_index` 0 with `num_turns: 1`.
- The newest existing conversation ("S3 Agent Instructions Execution", modified 2026-12-20) was not touched.
- **Unexplained, minor:** three old conversations show a slightly larger size in `agy conversations list` after my runs (24.6 to 24.7 MB, 18.2 to 18.3 MB, 17.7 to 17.8 MB), with unchanged modified times. This may be display rounding or a background process. I did not investigate.

## 6. `--conversation <id>`

```
run A: agy.exe -p "Remember this code word: PLUM. Reply with only: ok. Use no tools." --output-format stream-json --model gemini-helium-low
       -> exit=0, 14.6 s, conversation_id=05b3f1b7-8b5a-41c1-82c6-5aaa0a5b7f5e
run B: agy.exe -p "What was the code word I asked you to remember? Reply with only the word. Use no tools." --conversation 05b3f1b7-8b5a-41c1-82c6-5aaa0a5b7f5e --output-format stream-json --model gemini-helium-low
       -> exit=0, 14.7 s, same conversation_id, "response":"PLUM\n", "num_turns":2, cache_read_tokens 15449
```
Resume works. The `init` event on resume omits the `tools` list in its summary but carries the same id, model and cwd.

## Not tested

- File writes and edits in print mode, and permission prompts in non-sandbox modes (`--mode`, `--dangerously-skip-permissions`).
- `--input-format stream-json` multi-turn over stdin.
- `--json-schema`, `--no-server`, `--server`, and MCP disabling.
- Bulk `agy conversations clean` (`--older-than`, `--min-size`, `--keep-recent`). Only deletion by id and `--dry-run` were used. `clean` accepts ids, so the controller can delete its own conversations by id.
- A console-less parent process for item 4.
- Two concurrent agy runs (deliberately never started).

## Housekeeping

Done after the spike, as decided by Monish (1A, 2A):

- `scratch-repo/` was added to a new `.gitignore` in this project. The folder is kept on disk. `git status` no longer lists it.
- The 7 spike conversations were deleted by id: 5e5bf2f4, 9b860085, aec08d31, d2d32a4b, 2f7053bb, 3b34e881 and 05b3f1b7 (the resume test's two runs share the last one). Command: `agy conversations clean --yes <the 7 ids>`, exit 0, "Deleted 7 conversation(s), reclaimed 3.6 MB". A `--dry-run` with the same ids first matched exactly these 7 and nothing else. Saved conversations are back to 151, and none of the 7 ids remain in `agy conversations list`.
- No bulk clean (`--older-than`, `--min-size`) was run, so none of the user's own conversations were touched.
- Harness scripts and raw outputs (`t*.stdout.txt`, `t*.stderr.txt`) are in the session scratchpad, which may be cleared by a reboot: `C:\Users\smoni\AppData\Local\Temp\claude\de666b050ee5b562\6f585f11-cc37-5463-bbee-525690337129\scratchpad\`.
