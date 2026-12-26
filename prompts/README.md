# Built-in YoloForge prompts

Migrated prompts have one Markdown file per purpose (`<agent>/<purpose>.md`).
`shared/` holds cross-role context, fallbacks and tool instructions.
User prompts, repository instructions, and imported skills are not maintained here.
The main Reviewer prompt remains inline in `crates/factoryd/src/store/validation.rs`.

Rust selects and embeds these sources at build time with `embedded_prompt!`.
The installed binaries do not need this directory; changing a prompt requires a rebuild.

See the [migration audit](../docs/prompt-migration.md) for the original source
locations, the current call sites and the preserved assembly order.

- Plain files are copied verbatim, apart from the final file newline.
- Templates use named Rust format fields such as `{evidence}`. Pass each field
  by name at the call site, and write literal braces as `{{` and `}}` in templates
  (for example, in JSON examples). Plain files need no brace escaping.
- Leading and internal whitespace is significant. Preserve delimiters used by
  existing sessions, including the `Project execution profile:` heading when
  execution details are configured. Empty profile fields are omitted.
  Technical merger markers are assembled in Rust.

- Implementer handoffs select `factory-handoff.md` for automatic runs or
  `manual-handoff.md` for manually led turns, followed by the shared
  `handoff-result.md`. Ordinary chats receive neither handoff policy.
- `shared/factory-context.md` is common system orientation for Factory-owned
  sessions and their descendants, independent of project repository instructions.
  Runner, Merger and Orchestrator plugins inject it through the native context
  hook using the existing Factory session-root resolution. It does not change
  role-specific permissions or output contracts and contains no live project state.
