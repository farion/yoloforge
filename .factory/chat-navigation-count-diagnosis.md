# Chat navigation count: running release versus current implementation

Read-only diagnosis of the running Factory on 2026-12-19:

- `GET /v1/desktop/view` with `view=sessions`, `role=directs` and the selected
  project returned `server_version: "0.2.103"`.
- `direct_counts` returned `{"active":7,"archive":53}`.
- `navigation.directs_attention` was `"idle"`.
- `navigation.directs_open` was absent, not zero.
- The running desktop executable contains support for `directs_open`.

The missing server field explains why seven open chats have no navigation badge.
Neither counting the current page nor using search-filtered `direct_counts` as a
navigation total would fix that contract.

Release commit `efd9612eca0b` was created at 17:44:09 +0100 on 2026-12-19.
The chat-count implementation in `e4de4c41b789` followed at 18:30:07 +0100.
Updating to 0.2.103 therefore does not install this server change.

The current source already populates `navigation.directs_open` from all open
manual chats in the project. Desktop and Android already display that total in
gray when no activity/input icon is present. The protocol regression assertion
also checks that the encoded response retains the navigation total.

Remaining operational step: release and deploy a Factory-server build containing
`e4de4c41b789` or its integrated equivalent. No service, installation, release tag,
or deployment was changed during this diagnosis.
