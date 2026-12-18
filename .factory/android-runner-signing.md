# New runner-local Android signing identity

Created a new RSA-4096 / SHA256withRSA PKCS12 identity at the user's explicit
request. The private directory is `/home/frre/.local/share/yoloforge/signing/android`
(0700); keystore, password and configuration are 0600. The current runner's HOME
and XDG signing paths link to this same directory, so no duplicate keys are kept.
No private material is stored in Git or uploaded to external services.

`android/release-certificate.sha256` pins the exported certificate's SHA-256:
`25ff864c9307286c64f79b2ba0eaba4226957561a889f9139a04903b07a35291`.

This replaces the previous pinned identity. Android installations signed with
another key cannot be updated directly with this key. Existing Google Play apps
may require an upload-key reset or a signing-key migration before publishing.
Other runners and CI still need explicit provisioning; this change provisions
only this local runner.

Verification: eight signing tests passed; the default signing-input check passed;
keytool exported the real certificate and its hash matched the pin; private
directory/file permissions were checked. No release build, push, tag,
publication or deployment was performed.
