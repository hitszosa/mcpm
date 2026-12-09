# Documentation guide

If you use AI to write documentation, follow this guide strictly.

Applies to command documentation and CLI help text under `crates/mcpm/docs`. Use the modular files under `node/` (synced with `docs-zh/node/`) as the format reference.

## Reader perspective

- Documentation serves users. Start by explaining what the command does, when to use it, and what result to expect.
- Organize content around usage. When migrating or rewriting, avoid copying old documents verbatim or mirroring implementation structure.
- Readers should be able to complete operations without understanding internal design.
- When documenting scripting or expression features (such as CEL conditions in `[[restart_on]]`), provide complete reference tables of available variables and built-in functions along with ready-to-use examples so users can write expressions from the documentation alone.

## File organization

- Split each command family into modular topic files following `crates/mcpm/docs/server/` and `crates/mcpm/docs/node/`. Do not flatten an entire command family into one or two giant files.
- Keep a `README.md` index in each command family directory covering command entry points, grouped command tables, common workflows, and shared conventions.
- Avoid repeating large blocks of content across files; link to the canonical section instead.

## Command structure and multi-mode splitting

### Single-execution-mode template

Organize every single-execution-mode command in this exact heading order:

```markdown
## `command`

<Brief description and command syntax>

### Options

### Examples

### Output modes

### Output format

### Notes
```

### Multi-execution-mode splitting

When a command has distinct execution modes (different option sets, runtime behaviors, or output shapes), split each mode into its own `##` section following the template above—for example:

- `mcpm info` and `mcpm info --upgrade`
- `mcpm node init` and `mcpm node init --remote`
- `mcpm node launch` and `mcpm node launch -D`
- `mcpm node status` and `mcpm node status -d`
- `mcpm node logs` and `mcpm node logs -f`
- `mcpm node exec` and `mcpm node exec -i`
- `mcpm node config [CONF] show` and `mcpm node config [CONF] show --raw-file`

## Specs and tables

- **Express every data, JSON, or config spec in a code block or one-by-one field list**:
  - For JSON / NDJSON outputs, show the complete schema in a typed code block (such as `ts`) covering nested structures, enum literals, and nullability, followed by a valid `json` example.
  - For configuration references (such as `node.toml` or `conf.toml`), show composite structures (such as `[entry]`, `[cluster.servers]`, and `[[restart_on]]`) in TOML code blocks and list each field individually.
  - **Do not** cram inline field lists (such as `{ "a", "b", "c" }` or `(field1, field2, ...)`) into table cells or parenthetical prose to replace a spec.
- **Keep tables concise**:
  - Tables are welcome for explaining options, output modes, TSV columns, individual config fields, and CEL variables/functions, but keep every cell brief and scannable.

## What to include and omit

Include:

- Command purpose, arguments, options, defaults, and mutual exclusions
- User-visible output samples, states, prompts, and common error outcomes
- Usage workflows, scenarios, and configuration structure
- Complete references for expression variables, built-in functions, and config fields
- User-visible behaviors that could otherwise be misunderstood

Omit:

- Implementation details: border drawing, viewport/refresh mechanics, internal state machines, locks, caches, metadata encodings, transport mechanics, and internal rendering terms (`Interactive`, `Plain`, `Primary`, `frame`, `session`, `shim`, `frontend`)
- Obvious comparisons and repetition already clear from option tables
- Temporary development-process discussions and implementation-only constraints
- Self-evident statements, such as `remove` not adding an item

## Language

- Use formal, objective prose. Avoid colloquial expressions.
- **Avoid defensive phrasing**: do not write defensive or adversarial formulations such as "never...", "strictly forbidden...", "will not silently downgrade...", "cannot be hijacked by...", "immune to...", "guaranteed 0 bytes on stderr", or "hard-rejected".
- State behavior positively and directly: what the command supports, how defaults are chosen, what it outputs, and what happens on error.
- Avoid stacked negations ("does not A, does not B, nor C"). Keep each paragraph focused on one topic.

## Output modes and formats

- Use the four standard mode names: `tui`, `console`, `tsv`, and `json` (never `--raw` or `--no-ui`).
- **`### Output modes`**: present a concise table showing every supported mode, TTY/redirect defaults, and explicit flags. Link to the root `README.md` for global resolution priority, exit codes, and the standard error format.
- **`### Output format`**: include a subsection for each supported mode (`#### TUI`, `#### Console`, `#### TSV`, `#### JSON`) showing what users actually see:
  - **TUI**: describe visible regions, interactive shortcuts, and built-in commands without internal drawing or refresh details.
  - **Console**: provide realistic text output samples (showing both terminal and redirected output when they differ meaningfully).
  - **TSV** (only for TSV-capable tabular commands): show a realistic TSV sample with headers plus a concise column table.
  - **JSON**: show the complete typed spec in a code block followed by a valid `json` (or NDJSON) example.

## CLI help text

- Group content logically. Use **bold + underline** for section headings.
- Use **bold** for referenced CLI parameters.
- Keep body text in the default style.
- Remove internal terms such as `Primary`, `frame`, `session`, `shim`, and `frontend`.
- Present content in the reader's order. Do not stack limits in short paragraphs.

## Chinese and English synchronization

- After completing the Chinese documentation, synchronize the English version with matching file layout and section structure.
- After migration, delete obsolete flat or legacy documents and update all indexes and cross-links.
