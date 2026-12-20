# How Loadout finds definitions

The selected directory is the **launch folder**. Selecting a package in a monorepo can produce a different result from selecting the repository root. Global view omits project discovery. Folder view retains the personal and system layers so you can see which definitions the project inherits.

The scanner models file-based behavior for Claude Code 2.1.353 and Codex CLI 0.179.0. Use **Load paths** to see the locations checked on your machine, and **How it loads** in Details for the reason behind an individual row.

## Reading the result

| Label | Meaning |
| --- | --- |
| Active | This source applies according to the scanned files. |
| Conditional | A path, profile, approval, event or other condition affects use. |
| On demand | The tool can load the source later, such as when it works inside a subfolder. |
| Unverified | The files exist, but activation depends on information the scanner lacks. A cached plugin alone is insufficient evidence. |
| Disabled | A setting, policy or invocation restriction blocks the definition. |
| Overridden | A higher-priority definition wins. Both remain visible. |
| Duplicate | Another path already supplies the same canonical document to this harness. |
| Inactive | The file is outside the applicable launch chain or trust scope. |
| Invalid | A file, link or required field could not be used. |

An invocation badge describes **who can request** a skill. It does not grant tool permissions, authorize commands or ensure the model will select it. Only available definitions appear under the three invocation filters. Use **All** and the status filter to find disabled, invalid and unverified definitions.

## Claude Code

### Settings and policy

For ordinary single-value keys, the highest applicable file wins. The [settings guide](https://code.claude.com/docs/en/settings) explains the complete precedence stack, including flags and special cases.

| Priority | Files inspected |
| --- | --- |
| Managed | `managed-settings.json` then non-hidden JSON files under `managed-settings.d/` in name order, in the managed settings directory |
| Project local | `.claude/settings.local.json` at the Git root or main checkout, with a legacy copy at the launch folder read first |
| Project shared | `.claude/settings.json` in the launch folder |
| Personal | `~/.claude/settings.json` or the root specified by `CLAUDE_CONFIG_DIR` |

Shared settings in an ancestor directory are shown as inactive when the session starts below it. Local settings stay in the launch folder outside Git, on Windows, when the repository root is home or when the root or its `.git` or `.claude` entry belongs to another user. Loadout checks these conditions for both discovery and **Manage**. Most lists combine across applicable files. Loadout splits permission rules and individual hook entries out for inspection. It also reads personal keybindings. See the [settings reference](https://code.claude.com/docs/en/settings-reference) for special merge and security rules.

On macOS the managed directory is `/Library/Application Support/ClaudeCode`. On Linux it is `/etc/claude-code`. The app reads available policy files and models selected restrictions such as managed-only permissions, hooks and plugin-only customization. Runtime flags, MDM and [server-managed policy](https://code.claude.com/docs/en/managed-settings) can take precedence over local evidence.

### Skills, commands and agents

The [Claude Code skills guide](https://code.claude.com/docs/en/skills) documents the following distinctions.

- Managed skills live under `.claude/skills` inside the managed directory. Personal skills use `~/.claude/skills`. Project skills use `.claude/skills` along the Git-root-to-launch-folder chain. Each direct skill directory supplies a `SKILL.md`. A linked directory can supply the same document from several locations.
- For a plain name, managed skills outrank personal skills, which outrank project skills. A skill wins over a legacy command of the same name. Nested skills can keep a folder-qualified command. Subfolder skills discovered below the launch directory are marked on demand. A sandbox can prevent that lazy discovery.
- Personal and project command files under `.claude/commands` can still be selected automatically. A file such as `commands/ci/build.md` creates `/ci:build`. The skill directory alias and the frontmatter name are shown when they differ.
- By default a user can type the slash command and Claude can select the skill. `disable-model-invocation` restricts automatic use. A false `user-invocable` hides the slash command. Loadout checks both flags, applicable `skillOverrides` entries and common `Skill(...)` deny rules. If both routes are blocked the skill is disabled. A `paths` filter makes availability conditional.
- **Manage** writes one local or personal `skillOverrides` value. On follows the skill's own restrictions. Name only drops the description from the model's listing. User only restricts model selection. Off disables both routes. Installed marketplace skills are controlled through the plugin.
- [Subagents](https://code.claude.com/docs/en/sub-agents) use their own priority. Managed definitions outrank project agents. The closest project definition beats an ancestor or personal one. Markdown files in `.claude/output-styles` are available for selection. [Hooks](https://code.claude.com/docs/en/hooks) embedded in skill, command and agent frontmatter appear as scoped, read-only entries.

### Instructions and memory

Claude combines managed and personal instructions with project files from ancestors down to the launch folder. Loadout looks for `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md` and Markdown under `.claude/rules`. It distinguishes path-scoped rules and instructions that load on demand. It models the built-in AGENTS.md fallback and the personal or managed `instructionFiles` preference. See [Claude Code memory](https://code.claude.com/docs/en/memory).

The scanner follows simple Markdown `@` imports up to four levels inside the chosen folder or Claude home, detects cycles and lists unresolved external references without expanding them. Imported documents are protected. It also inspects a project's local auto-memory index and topic files when it can resolve their location. It does not replay a session's reading history.

### Plugins and MCP

Loadout checks Claude's local installation registry, configured plugin caches and skills-directory plugin manifests. Plugin-provided skills use the manifest's namespace. A root skill in a personal skills-directory plugin retains its ordinary name. Project plugin activation depends on trust. The [plugin loading reference](https://code.claude.com/docs/en/plugins/loading) and [manifest reference](https://code.claude.com/docs/en/plugins/manifest-reference) describe how these sources combine.

For MCP, the app inspects `.mcp.json`, managed sources, supported plugin declarations, and the user and selected-project MCP maps inside `~/.claude.json`. Local registrations take priority over same-named project and user registrations. Project servers can need approval. The managed `managed-mcp.json` file can suppress ordinary user, project and plugin servers. See [MCP configuration](https://code.claude.com/docs/en/mcp) and [managed MCP](https://code.claude.com/docs/en/managed-mcp).

Loadout also reads the [documented global preferences](https://code.claude.com/docs/en/settings-reference#global-config-settings) from `~/.claude.json`, such as `copyOnSelect` and `diffTool`. The app never presents the whole account state file for viewing or deletion. Changing a single preference or MCP registration in that file saves an unencrypted backup of the entire original, including account data, for Undo.

## Codex

### Configuration and trust

The scanner checks the system config, requirements and legacy managed config under `/etc/codex`, then `$CODEX_HOME/config.toml` (normally `~/.codex/config.toml`), profile files and project `.codex/config.toml` layers. An applicable closer layer overrides more distant scalar defaults. Tables can supply different fields. Requirements constrain the allowed values independently.

Codex uses the nearest configured project-root marker, normally `.git`. Without a marker the chain starts at the launch folder. The app checks recorded trust for the launch folder, project root and main checkout. Project configuration without recorded trust is shown as inactive. Trust for an active session can differ. The app never grants trust. See the [configuration guide](https://developers.openai.com/codex/config-basic/) and the CLI's [layer loader](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/loader/mod.rs).

### Skills

- Loadout looks under `.agents/skills` along the project chain and in the user's home, and under the CLI's project and user `.codex/skills` roots. It includes bundled `$CODEX_HOME/skills/.system` and administrator `/etc/codex/skills` sources. Ordinary roots allow nested skill directories. Bundled and plugin layouts use direct children.
- Codex can retain distinct skills with the same name. Different paths to the same canonical document are marked as duplicates. For an ordinary skill or a linked document, a nearby plugin manifest can supply a [namespace](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/ext/skills/src/loader/namespace.rs), such as `checks:audit`. The CLI accepts a missing name by falling back to the folder name and requires a nonempty frontmatter description.
- An explicit mention uses `$skill-name`. Setting `policy.allow_implicit_invocation` to false in the adjacent `agents/openai.yaml` means the user must select it explicitly. Claude-specific invocation flags do not change Codex policy.
- The scanner interprets user `[[skills.config]]` selectors by name or canonical document path in order. **Manage** writes or updates a path rule, preserving unrelated name selectors. A path rule applies across projects that load that document. The `skills.bundled.enabled` switch affects the bundled group.

See [Codex skills](https://developers.openai.com/codex/skills/), the CLI's [discovery roots](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/ext/skills/src/host_roots.rs), [skill parser](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/skills/src/parser.rs) and [selection rules](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/skills_config.rs).

### Instructions and integrations

Codex selects a global nonempty `AGENTS.override.md` or `AGENTS.md` from its home. For projects it considers one file per directory, from the project root to the launch directory, starting with `AGENTS.override.md`, then `AGENTS.md`, then configured fallback names. The project budget defaults to 32 KiB. Loadout indicates truncation, exhaustion and explicit distrust. Project fallback files are protected because they can be general project documents. See the [AGENTS.md guide](https://developers.openai.com/codex/guides/agents-md/) and [CLI implementation](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/agents_md.rs).

Loadout also inspects TOML agent files, configured roles, execution policy files, hooks, MCP server tables, plugin settings, installed cache manifests and legacy custom prompts. It does not evaluate execution rules or approve hooks. A cached plugin version with no verifiable activation is labeled unverified.

## Boundaries of a local scan

Loadout shows local definitions and the rules it can establish from their contents. It does not query running sessions or remote services. Built-in commands without files, live MCP-provided skills, account entitlements, flag overrides, custom runtime roots, external or inline plugin sources, exact sandbox decisions and every setting-specific merge exception can change actual behavior. Use the harness's own session diagnostics when those matter.

Files are limited to 8 MiB each. Descendant discovery skips hidden trees, nested repositories, common dependency and build folders, and directory symlinks. It stops at 32 levels, 100,000 directory entries or 1,000 candidate subfolders. Open a narrower folder to inspect an excluded subtree. Home, harness and filesystem roots skip descendant discovery. Recognized skill roots have separate bounded scans and can follow skill links. Read errors and invalid files appear in the scan warnings or as invalid rows.

The native app scans in the background. Refresh after changing files outside the app. A successful edit is rescanned immediately.

## Removing a skill from both harnesses

The two-logo row groups available definitions that resolve to the same document. **Delete from both** also works for separate installations. It matches editable skills by name within the same owning folder, or within personal global settings, then includes other editable links to those documents found in the scan. This includes disabled and overridden installations. Same-name skills in unrelated folders stay separate. Commands, managed copies, plugin files and system skills are excluded.

Loadout checks each listed path before moving any of them. A link moves as a link. If its backing folder is also listed, that folder moves separately with its assets. Undo restores folders before links and refuses to overwrite a replacement. The [usage guide](usage.md#storage-and-privacy) covers local history, privacy and the same-filesystem requirement.
