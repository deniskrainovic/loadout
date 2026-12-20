# Using Loadout

[Get started](../README.md) · [Loading rules](loading.md)

## Choose a folder

Use **Global** for your personal, plugin and system configuration. For a project, open the folder where you normally start Claude Code or Codex. You can also drag a folder onto the window or drop it on the app icon in Finder. The folder menu remembers the last six workspaces for this session.

If you started with `--demo`, quit and restart without that flag to open your own folders.

## Find a definition

Choose **Claude Code**, **Codex** or **All harnesses**. The **Inventory** sidebar separates skills, settings, instructions, rules, agents, commands, hooks, MCP servers, plugins, output styles and config files.

Loadout gives each skill a pixel-art icon based on its name. The same icon appears in the list, the **Details** scene and recovery. Read the Claude Code and Codex logos to see which tools found a skill, and its invocation badge to see who can run it. The sun or moon in the toolbar switches between light and dark for the current session.

- Search by name, description, scope or source path. You can paste a skill name with its leading `/` or `$`. **Filter** narrows the view to a scope, linked sources, invalid files or unavailable entries.
- In **Skills**, choose **User + agent**, **User only** or **Agent only**. In the demo, compare **deploy-preview** with **database-migrate**. Both require explicit invocation. Claude Code records the restriction in the skill itself. Codex uses the adjacent `agents/openai.yaml`, visible in **Metadata**.
- Two logos on one row mean both tools resolve the same skill document. Switch tools in **Details** to compare paths, permissions and actions. **Varies** means the definitions disagree on availability or invocation. The command-line report counts definitions separately.
- **Details** explains where a definition came from and what can override it. **Source** shows the file or selected entry. A Codex skill's **Metadata** tab has separate file actions.
- **Load paths** lists checked locations, including absent files. Select a count to browse entries from a source. Follow a related definition, inspect a nested workspace or browse a plugin's components. The back arrow returns to your previous selection and search.

**Active** means the local files indicate that a definition applies. See the [status guide](loading.md#reading-the-result) for other labels. Use **Refresh** after an external edit. Changes made in the app trigger a rescan.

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
