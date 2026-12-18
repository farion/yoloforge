# Release 647d3026-5a6f-47ba-a9c8-7ede56e28062: Base64 transport whitespace

Candidate: `52b8a50f7767ffe4511a5db21f65b7acb55f79f1`.
All three deployment targets were selected, with an empty resume tag.
The supplied error originates in the Factory Android signing importer before
signing-input checks, builds, release preparation, tags or publication.

The importer passed the secret directly to `base64.b64decode(validate=True)`.
That rejects ordinary line-wrapped Base64 and even a trailing newline. An inert
fixture using Python's standard MIME Base64 encoder reproduced the exact error:
`ANDROID_KEYSTORE_BASE64 must contain the existing base64-encoded release keystore.`
The actual secret was not inspected, logged or modified.

Normalize ASCII transport whitespace only before strict decoding. Alphabet,
padding, nonempty decoded data and all three required credentials are still
checked. Invalid characters, Unicode whitespace, quoted input, missing padding
and data after padding still fail closed before any signing files are created.
No fallback key, identity replacement or validation bypass was added.

Verification:

- 10 Android signing tests passed: exact-byte round trips for unwrapped,
  newline-terminated, MIME-wrapped and CRLF/whitespace input; private file modes;
  malformed-input rejection with no file creation or secret leakage.
- 8 Play release tests passed: wrapped credential imports and invalid credentials
  on both new/resumed release paths, cleanup after downstream gate failure,
  early failure handling, and non-Play selection, all using inert fixtures.
- 30 preflight tooling tests passed.
- Bash syntax checks, `git diff --check` and the bounded integration gate passed
  (including 11 API tests).

The release manifest/input contract, certificate pin, full native/Android
checks, CI platform/package coverage and 28-second integration watchdog are
unchanged. No real keystore, build, signing operation, test service, download,
release retry, upload, deployment, tag or push was performed. Original release
history is preserved.
