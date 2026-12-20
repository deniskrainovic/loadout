# Using Loadout

[Get started](../README.md) · [Loading rules](loading.md)

## Choose a folder

Use **Global** for your personal, plugin and system configuration. For a project, open the folder where you normally start Claude Code or Codex. You can also drag a folder onto the window or drop it on the app icon in Finder. The folder menu remembers the last six workspaces for this session.

If you started with `--demo`, quit and restart without that flag to open your own folders.

## Find a definition

Choose **Claude Code**, **Codex** or **All harnesses**. The **Inventory** sidebar separates skills, settings, instructions, rules, agents, commands, hooks, MCP servers, plugins, output styles and config files.

Loadout gives each skill a pixel-art icon based on its name. The same icon appears in the list, the **Details** scene and recovery. The Claude Code and Codex logos show which tools found a skill. The invocation label tells you who can run it. Restricted skills have a colored badge, and disabled skills appear dimmed. The sun or moon in the toolbar switches between light and dark for the current session.

- Search by name, description, scope or source path. Skill descriptions appear in **Details** and remain searchable. You can paste a skill name with its leading `/` or `$`. **Filter** narrows the view to a scope, linked sources, invalid files or unavailable entries.
- In **Skills**, choose **User + agent**, **User only** or **Agent only**. In the demo, compare **deploy-preview** with **database-migrate**. Both require explicit invocation. Claude Code records the restriction in the skill itself. Codex uses the adjacent `agents/openai.yaml`, visible in **Metadata**.
- Two logos on one row mean both tools resolve the same skill document. Switch tools in **Details** to compare paths, permissions and actions. **Varies** means the definitions disagree on availability or invocation. The command-line report counts definitions separately.
- **Details** explains where a definition came from and what can override it. **Source** shows the file or selected entry. A Codex skill's **Metadata** tab has separate file actions.
- **Load paths** lists checked locations, including absent files. Select a count to browse entries from a source. Follow a related definition, inspect a nested workspace or browse a plugin's components. The back arrow returns to your previous selection and search.

**Active** means the local files indicate that a definition applies. See the [status guide](loading.md#reading-the-result) for other labels. Use **Refresh** after an external edit. Changes made in the app trigger a rescan.

## Read skill activity

Choose a time window in **Skills**. It applies to the whole list and the **Usage** tab. Read each map from left to right, then top to bottom. The bottom-right square ends today in your local time zone.

| Window | Each square shows | Color levels in uses |
| --- | --- | --- |
| **7d**, **14d**, **28d** (default) | One day | 0, 1, 2, 3, 4+ |
| **3mo**, **6mo** | One week | 0, 1–2, 3–6, 7–13, 14+ |

The longer windows cover rolling calendar months. On December 20, **3mo** starts September 21 and **6mo** starts June 21. Weeks count back seven days at a time from today. The first week can be shorter. Blank spaces before it fall outside the window.

| Map | What it counts |
| --- | --- |
| Gold folder | Sessions whose recorded working directory was the open folder or a descendant |
| Teal globe | All matching sessions on this machine, including the project and any without a recorded folder |

These are overlapping totals. For example, over 28 days the demo’s **code-review** has 18 uses in Orbit and 45 globally. That leaves 27 outside Orbit. Switching to **Global** hides the project map.

Click a skill’s maps or open **Usage**. Hover over a square to see its dates and count. Click a week to reveal its days, then select a day to narrow the breakdown and activity list further. Both maps highlight the selection. The totals above them still cover the full window.

Click the selected day again to return to its week. Choose **All weeks** or **All days** to clear the date filter. When comparing a shared skill, you can switch harnesses without losing the selected dates.

**By harness** separates Claude Code and Codex. For a shared row, the sidebar lets you inspect one harness at a time. **By trigger** separates an explicit **User request** from an **Agent call** made through a tool. **Unspecified** means the skill was loaded but the record doesn’t identify the trigger. **Sessions** counts distinct recorded sessions, even when a skill ran several times in one session.

The arrows beside **Recent activity** page through matching records. **Project** marks activity in the open folder and its descendants. **Other** covers sessions elsewhere and sessions without a recorded folder.

### How counts are reconstructed

Loadout scans the following local directories at startup and on refresh. It honors `CLAUDE_CONFIG_DIR` and `CODEX_HOME` when set. Press **⌘R** to include newly written sessions.

| Harness | Local records | Evidence |
| --- | --- | --- |
| Claude Code | `~/.claude/projects/`, including subagents | A successful `Skill` dispatch or injected skill instructions. A linked slash command indicates an explicit request. A tool request, its result and the injected instructions count once. |
| Codex | `~/.codex/sessions/` and `~/.codex/archived_sessions/` | A structured skill injection or a successful primary `skills.read` request. When a turn ID is present, repeated loads of the same skill count once per turn. |

Loadout reads JSONL and Zstandard-compressed JSONL. It matches a recorded skill path against the scanned document or its resolved link target. With only a name, it looks for one unambiguous match in the applicable scope. A mention, a skill catalog entry or a failed request alone adds no use. These counts describe skill loads and cannot tell you whether the task succeeded.

**Inferred reads** starts off. Some Codex sessions only show a command opening `SKILL.md`. A clock and a read count mark skills with only that evidence. Toggle **Inferred reads** above the list (**Reads** in narrow windows) or **Include inferred reads** in Usage to add it to all maps for the current app session. Totals containing inferred reads appear in purple in the list. A direct load takes precedence over a read in the same recorded turn.

**No history** means Loadout found no matching records in the last six months. A zero in a shorter range can mean there was activity earlier. Missing or rotated logs, unrecognized formats, ambiguous names, moved documents and sessions that were never saved can all lower counts. The inspector warns when files are unreadable or exceed scan limits.

### Local usage cache

The desktop app indexes session files in the background. On macOS, the disposable index is in `~/Library/Caches/Loadout/Usage`. It stores timestamps, trigger types, file metadata and hashed identifiers for names, paths, sessions and requests. It does not store prompts, arguments, full paths or tool output. Treat the index as private because timing and activity patterns are still visible.

Loadout automatically rebuilds older indexes that covered only 30 days. On refresh it reuses unchanged files, rechecks modified files and drops entries for missing files. If the private cache is unavailable, the scan runs in memory. Quit the app before clearing this cache. It rebuilds from the available sessions. Clearing it leaves **Change history** and the original sessions intact. The terminal `--report` reads the inventory only.

## Manage a skill

Select **Manage** beside Invocation to change an editable skill's availability. The dialog shows the destination before saving. Each tool's own invocation restrictions still apply.

| Tool | Where the change goes |
| --- | --- |
| Claude Code | A named `skillOverrides` preference in personal settings for Global view or local settings for a project. Keep local settings out of version control. |
| Codex | A path-specific rule in the user config. It applies across projects that load the same document. |

## Change and restore

**Delete** shows the exact target and the recovery folder before making a change.

| Item | What Loadout saves |
| --- | --- |
| Skill | The whole skill folder with scripts and assets |
| Symlink | **Remove link** moves the link and leaves its target intact |
| Config file | The entire file |
| Setting, hook or server | The complete original file before writing a version without the selected entry |

**Delete from both** appears when Claude Code and Codex both have editable installations of a skill, even when only one tool is visible. Loadout includes same-name copies in the same workspace or global scope, plus links to the same skill document found in the scan. The confirmation lists every path and flags differing instructions. **Move to history** saves them as one change. **Undo** or **Restore for both harnesses** restores the whole group. See [how matching works](loading.md#removing-a-skill-from-both-harnesses).

Use the Undo notification, the toolbar or **Change history**. History covers all workspaces and persists across launches, except in the demo. Filter it by tool or search by name, setting or path. When a file has several changes, undo them newest first. If a target is occupied or the file has changed, Loadout refuses to overwrite it. **Show recovery folder** reveals the selected backup's location.

### Storage and privacy

- On macOS, new changes go to `~/Library/Application Support/Loadout/History`. Loadout can also restore earlier Agent Atlas backups directly from `~/Library/Application Support/Agent Atlas/History`.
- Each recovery folder is restricted to the current user. Backups are local and unencrypted. They can include secrets and unrelated fields. They stay in place until restored. There is no permanent delete action or automatic cleanup.
- Loadout masks common credentials, headers, environment values and command argument arrays in structured previews. Masking is best effort. Free-form prose, comments and scripts may contain private data. Scan warnings can include local paths. Review content before sharing it.
- The source and recovery folder must be on the same filesystem for atomic moves. Managed, bundled, synced and plugin-owned files are protected. Links in parent directories prevent writes through those paths. Removing a plugin preference leaves the installed cache intact.

## Keyboard shortcuts

| Shortcut on macOS | Action |
| --- | --- |
| ⌘O | Choose a workspace |
| ⌘1 / ⌘2 / ⌘3 | All harnesses / Claude Code / Codex |
| ⌘F | Search the current section |
| ↑ / ↓ | Select the previous or next visible entry |
| ⌘[ | Go back after following a definition or opening a collection |
| ⌘R | Rescan |
| Delete | Review the removal of the selected item |
| ⌘Z | Undo the latest change outside text entry |
| Esc | Close a dialog or clear search |
