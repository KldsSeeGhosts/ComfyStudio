# Security policy

ComfyStudio is pre-release software for a trusted, single-user ComfyUI server. It does not provide server authentication, tenant isolation or an Internet-facing service boundary.

## Reporting a problem

Do not publish secrets, private workflows, server addresses or a working exploit in a public issue.

Use the repository's private vulnerability reporting feature when it is enabled. If it is not available, ask the maintainer for a private reporting channel without including exploit details. Include the affected revision, platform, reproduction steps using synthetic data, impact and any suggested fix.

Before a public release, the repository owner must enable private reporting or publish a private security contact. No support or remediation deadline is promised for this pre-release.

## Safe operation

- Keep ComfyUI on a trusted private network or behind an authenticated HTTPS proxy.
- Do not put credentials in connection URLs or this repository. SSH service control uses the user's existing SSH configuration and trusted host keys.
- Treat downloaded workflows and custom nodes as code intended for the server. Review their node types before running.
- The optional deletion helper only accepts files recorded by a Studio run. This is a provenance check, not authentication.
- Install or update the helper only with the server owner's approval, and restart ComfyUI only after checking the queue.
- Workflow updates use optimistic revision checks and backups. ComfyUI does not provide an atomic conditional-write API; use a new filename if other clients may write the same file.

## Release checks

`cargo test --workspace` covers the protocol, workflow conversion and the native UI state machine. Installers are built with `cargo build --release --locked --bin comfy-studio`, NSIS on Windows and the DMG script on macOS. Nothing in the build needs signing or deployment credentials.

The workflow only runs once these changes are pushed. A local macOS result is not proof of cross-platform compatibility. Before distributing a binary, verify first-run setup, imports, save conflicts, media cancellation, large downloads, offline storage, SSH refusal behavior and platform dialogs in the actual native application.

Signing, notarization, private reporting and the project license must be configured by the repository owner. Dependency scan warnings are documented in `AUDIT.md`, not silently suppressed.
