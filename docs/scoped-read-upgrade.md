# Scoped-read client upgrade

Server, desktop, runner, CLI and Android must be updated together.

## Retired endpoints

`GET /v1/snapshot`, `GET /v1/desktop/snapshot` and
`GET /v1/runners/{id}/snapshot` return HTTP 410 with an upgrade instruction.
They do not load database snapshots. Clients must not fall back to them.
The store's snapshot helpers remain available for integration-test fixtures.

## CLI resource pages

`GET /v1/projects`, `/v1/streams`, `/v1/commands`, `/v1/questions` and
`/v1/tickets` return `{entries, next}`. Each entry contains only `id`, `label`,
`state`, `revision` and `parent_id`; detail bodies are not included.

Pages contain at most 25 entries in descending unique-ID order. This is not
creation-time order. Pass the returned `next` value as `before` to fetch the
next page, keeping the same filter. `next: null` marks the final page.
Stream/ticket pages accept `project`, command pages `stream`, and question
pages `command`. Filters and the exclusive cursor are applied in SQL before
the limit. The client never traverses every page automatically.

CLI examples:

```
factory-cli project list
factory-cli --before <next-id> project list
factory-cli --before <next-id> commands --stream <stream-id>
```

`--snapshot` now explicitly means bounded global metadata through
`POST /v1/desktop/view` with `view=metadata`.

Original inputs/results use the selected-resource endpoints, including
`GET /v1/tasks/{id}`, `/v1/commands/{id}`, `/v1/questions/{id}` and
`/v1/projects/{id}`.

## Android

Lists use the desktop view contract, with user-initiated page changes and
server-side search. Project selection has its own resource-page browser.
Project settings load the selected original project before editing.
Direct conversations use `view=intent, direct=<id>` rather than retaining
the session-list page as their live context.

The foreground agent count comes from `/v1/desktop/activity-count`: a SQL
aggregate constrained by currently online runners. It is not inferred from
the current command page. View responses enforce the 200,000-byte
uncompressed response budget.

## Verification is separate

Compile checks do not establish migration losslessness, live PostgreSQL
query plans, timings, or Android UI behavior. Those checks require their
respective database/device environment and are not implied by this upgrade.
