# OpenCode transcript parity

The desktop transcript is the visual reference for Android. Both remain native
read-only renderers (egui / Android views), not terminal emulators or WebViews.
Platform-specific input, accessibility and file-preview controls remain native.

## Shared contract

- 14-point monospace transcript; use system font scaling on Android.
- Full-width prompt and tool backgrounds; 14-point horizontal content inset.
  User prompts retain their blue marker. Factory provenance uses petrol
  (`#41adb5`, background `#142a2e`); purple is reserved for user interaction.
  Factory prompts/orders have a left marker, handoffs a right marker.
  A handoff's native tool call stays in its original activity group; the
  separate handoff receipt follows the final output of its archive owner,
  including continuation archives. Details are initially collapsed.
  A successful command alone is not a completed handoff: the receipt says
  “Handed over to Reviewer” only once the linked Reviewer command is queued.
- One real monospace blank line between messages. Tool blocks have a background
  blank line above and below their content, not arbitrary vertical pixel padding.
- Activity is initially collapsed. Its `+`/`−` disclosure is a muted monospace
  line, not a filled button/card. Hover/focus changes the label, not its background.
  Opening it reveals the end of that group, not the end of the conversation.
- Each expanded tool call is a single non-collapsible block, with `$` before its
  invocation. Original arguments, output, patches and errors remain accessible.
- Completed replies show model, duration and token rate when provided. Known
  turn outcomes use Phosphor status icons on that footer; without a footer they
  get a standalone icon. Failure details remain readable.
- A new user prompt or an idle event ends the previous footer association.
  Unknown event fields/outcomes must retain their literal fallback, not be
  silently discarded.

`shared/opencode-turn-outcomes.json` is consumed by both desktop Rust tests and
Android JVM tests. Extend this corpus when changing event recognition rather
than maintaining two independent lists of examples.
Android's `OpenCodeDesktopParityTest` covers native footer placement, plain
disclosures, expansion/collapse, full-width blocks and line-height padding.
Existing platform tests cover prompts, markdown/code, tool headings, patches,
questions, errors/retries, attachments and viewport following.

## Platform adaptations

Android uses taps/long presses instead of hover-only interactions and wraps for
narrow screens. Large tool outputs retain a link to their full native detail
view. Touch-friendly question forms, attachment previews and file navigation
must remain functional; they must not turn ordinary activity lines into cards.
Markdown tables currently use stacked labelled cells on Android for readability
at phone widths, rather than a horizontally wide desktop table.

Keep presentation decisions and lossless event recognition covered by portable
fixtures. A shared renderer would require replacing one native UI stack or
introducing a new rendering runtime; it is not needed to share this contract.
