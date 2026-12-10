# Public release audit

Audit of `KldsSeeGhosts/ComfyStudio` before making it public, done on 2026-12-10 on
branch `t3/go-public`. This file names what was found and where, but not the sensitive
values. The values, the identity map and the rewrite script are kept outside the
repository in `~/Documents/ComfyStudio-backups/history-rewrite/`.

## Scope and method

- Working tree of `t3/go-public`: `origin/main` (`d7753ca`) plus `t3/github-updates`
  (`93c12ac`) and `t3/krea2-support` (`f86136c`), both merged without conflicts.
- History: every branch and tag on origin and every `refs/pull/*` ref GitHub keeps
  (124 commits), including commit metadata and messages.
- GitHub content that becomes public with the repository: issue and pull request text
  and comments, the one release and its assets, and the two Actions artifacts.
- Tools: `gitleaks` 8.30.1 (`gitleaks git --log-opts=--all` and `gitleaks dir`), targeted
  `git grep` and `git log -p` searches for tailnet addresses, `ts.net` names, host and
  user names, home directory paths, email addresses, phone numbers, the Apple team ID,
  key material and token prefixes, `strings` over the release binaries and artifacts,
  and a visual check of every image in the tree.

## Finding counts

| Class | Count |
| --- | --- |
| Must remove | 3 |
| Should generalize | 8 |
| Fine public | 9 |

## Must remove

1. **Commit identity.** Seven commits on `main` (and in the PR refs) carry the owner's
   full legal name, a personal email address and a laptop host name as author or
   committer. Six are GitHub web merges that used the account's primary email; one is a
   local commit. Fix: history rewrite with a mailmap to the GitHub noreply identity, and
   turn on GitHub's email privacy settings so web merges stop using the real address.
2. **Release `v0.2.0-rune` assets.** The DMG and the Windows exe were built locally. The
   binaries embed the Mac home directory path (1801 times), a Windows profile path that
   contains the owner's first name (2017 times) and the GPU host's tailnet address. The
   release notes name the Windows host and its install folder. Fix: keep this release
   only in the private archive (the recommended route below), or delete the release
   before the repository becomes public.
3. **Owner's first name in issue comments.** Two comments, on issues #8 and #10, use the
   first name. Fix: they stay in the private archive under the recommended route. If the
   issues are transferred or the repository is flipped in place, edit the comments first
   and delete the old revisions from each comment's edit history.

## Should generalize

All are fixed in the working tree. Items 1 to 5 and 7 are also replaced in the
rewritten history.

1. **Tailnet IP addresses** of the GPU host (two addresses) in `AGENTS.md`, a settings
   test, `design/studio-redesign.md` and the HTML mockups. Replaced with
   `<your-comfyui-host>` or `gpu-host`. Test fixtures that used `100.0.0.x` now use the
   documentation range `192.0.2.x`.
2. **Tailscale MagicDNS names** (two hosts and the tailnet ID) in `AGENTS.md` and
   `docs/windows-comfyui-lifecycle.md`. Replaced with placeholders.
3. **Windows SSH user name** (the owner's first name, as `user@host`) in `AGENTS.md`,
   the Windows lifecycle doc and `server/windows-lifecycle/iphone-broker.py`. The broker
   now takes `--ssh-target` or `COMFY_STUDIO_WINDOWS_SSH` and has no built-in host.
4. **A Linux home path** with the host name, in an old `AGENTS.md` revision (history
   only).
5. **Apple team ID.** It was in `ios/project.yml`, the generated Xcode project and two
   docs. Team IDs are semi-public (anyone with a signed build can read it), but on an
   individual membership the team maps to the owner's legal name, and the released IPA
   is unsigned, so nothing else publishes it. The team now comes from the gitignored
   `ios/Config/Signing.local.xcconfig`, included by the tracked
   `ios/Config/Signing.xcconfig`. CI builds without it.
6. **Host name as a sample value** in tests, design mockups and design notes. Replaced
   with `gpu-host` or "the GPU host". The bare name stays in history, because it is
   also the public GitHub handle and the bundle ID prefix.
7. **Host-specific operations in `AGENTS.md`** (address, SSH destination, install and log
   paths, launch flags, broker origin). Moved to the gitignored `AGENTS.local.md`, which
   `AGENTS.md` points to.
8. **CI runner selection.** With the repository public, setting `MACOS_RUNNER` or
   `WINDOWS_RUNNER` would have run anyone's pull request on a self-hosted machine. Those
   variables now apply only to pushes and manual runs; pull requests always use hosted
   runners. `docs/github-updates.md` no longer describes which production services run
   on the owner's Mac.

## Fine public

1. Bundle IDs `com.kidsseeghosts.comfy-studio` and `.tests`, the Keychain service names
   and the desktop app ID. They come from the public GitHub handle, and changing them
   would break installed apps and their Keychain items.
2. The GitHub handle, its noreply address, `noreply@anthropic.com` and
   `noreply@github.com` in commit metadata.
3. All gitleaks hits (5 in history, 4 in the tree) are false positives: model file
   names passed as a `key` argument in tests, and an Ed25519 test key and signature in
   `updates.rs`. No private keys, tokens, `.env` files or signing material exist in the
   tree or history.
4. Test fixtures with fake credentials (`user:pass@example.com`, `secret.png`, example
   SSH targets).
5. The Windows install path `D:\AiStack\ComfyUI` in `comfyui-control.cmd`. It contains
   no user name, and the doc now says to edit it.
6. Hardware and network descriptions (RTX 5090, Mac Studio, Tailscale) and the
   Tailscale address range `100.64.0.0/10` in the iPhone offline hint.
7. Images: the 12 preset JPEGs and the app icons are synthetic illustrations with no
   EXIF or XMP metadata. No NSFW or personal content is in the tree, history, fixtures,
   design files or issue text.
8. The two Actions artifacts from run 38 contain only hosted runner paths.
9. Commit messages, PR titles and PR bodies contain none of the sensitive values.

## History

History has must-remove items, so `t3/go-public` was not pushed. A mirror backup of
origin with all 18 refs is at
`~/Documents/ComfyStudio-backups/mirror-2026-12-10.git`.

GitHub keeps `refs/pull/*` for every pull request and does not let the owner delete
them. A force-push to the same repository leaves the old commits, with their metadata,
reachable from the pull request pages until GitHub Support purges them.

| Option | Keeps | Loses |
| --- | --- | --- |
| A. Rewrite and force-push to the same repository | PRs, issues, Actions history, run numbers, release | Nothing in the UI, but old commits stay public through PR refs until GitHub Support removes them; every PR's commit list points at the old commits |
| B. Fresh single-commit history in a new repository | Current tree | All commit history and blame, PR and issue links, Actions history, run numbers |
| C. Rewritten history in a new repository, old one renamed and kept private (recommended) | Full commit history with cleaned metadata and content; old repository keeps PRs, issues, runs and the release privately | PR, issue and Actions history in the public repository; `(#N)` in 7 commit subjects points at unrelated numbers; run numbers restart at 1 |

Recommendation: C. It is the only option that keeps commit history without leaving the
old commits reachable.

`~/Documents/ComfyStudio-backups/history-rewrite/rewrite.sh <worktree> <new-dir>`
clones the mirror backup, takes `t3/go-public` as `main`, keeps only `main` and tag
`v0.2.0-rune`, runs `git filter-repo` with the mailmap and text replacements, and
verifies that no sensitive value remains in contents, messages or identities. It never
pushes. A dry run on 2026-12-10 produced 115 commits, three identities (the GitHub
noreply address, Claude and GitHub), zero remaining values, the same 4 false-positive
gitleaks hits, and a `main` tree identical to `t3/go-public`.

## CI

- Repository Actions settings: Actions enabled, all actions allowed, default workflow
  token read-only. No secrets, variables or self-hosted runners exist yet.
- Runs 36 and 37 never started: "The job was not started because recent account
  payments have failed or your spending limit needs to be increased."
- Run 38 (today) ran Windows and Linux on hosted runners. The macOS job was cancelled
  after no hosted arm64 runner picked it up.
- The workflow defaults to hosted `macos-latest` (arm64) and `windows-latest`. Standard
  hosted runners are free for public repositories. If GitHub still blocks jobs over the
  failed payment after the flip, fix the payment method under Billing and plans.
- The iPhone job only builds the unsigned IPA; it does not run the iOS test suite, so the
  hanging `testPerfHostedStageView661Layout` cannot block CI.
- The AltStore source step stays: one script and one step, no secrets. Signulous uses
  the IPA release asset.

## Manual steps, in order

1. Review `t3/go-public` locally. Do not push it to the current repository.
2. In GitHub, Settings, Emails: turn on "Keep my email addresses private" and "Block
   command line pushes that expose my email".
3. Copy `AGENTS.local.md` and `ios/Config/Signing.local.xcconfig` from
   `~/Documents/ComfyStudio-backups/` into the main checkout (same relative paths).
4. Rerun the rewrite on the final branch tip and check it ends with `CLEAN`:
   `~/Documents/ComfyStudio-backups/history-rewrite/rewrite.sh <worktree> /tmp/comfystudio-clean.git`.
5. Rename the current repository, which stays private:
   `gh repo rename ComfyStudio-archive -R KldsSeeGhosts/ComfyStudio`.
6. Create a new private repository with the original name:
   `gh repo create KldsSeeGhosts/ComfyStudio --private`, then push the clean copy:
   `git -C /tmp/comfystudio-clean.git push --mirror https://github.com/KldsSeeGhosts/ComfyStudio.git`.
   Point local checkouts at it (`git remote set-url origin ...`, then
   `git fetch origin && git reset --hard origin/main` in a clean checkout, because all
   SHAs changed).
7. Set `BUILD_NUMBER_OFFSET` to 38 or more, because run numbers restart at 1 in the new
   repository: `gh variable set BUILD_NUMBER_OFFSET --body 40 -R KldsSeeGhosts/ComfyStudio`.
8. Optional: transfer open issues from the archive with `gh issue transfer`, after
   editing out the first name (finding 3).
9. Flip visibility: `gh repo edit KldsSeeGhosts/ComfyStudio --visibility public
   --accept-visibility-change-consequences`.
10. Create the update signing key and store it, as in `docs/github-updates.md`, "Turning
    it on", step 3 (`UPDATE_SIGNING_KEY` secret and `UPDATE_PUBLIC_KEY` variable).
11. `gh variable set UPDATES_ENABLED --body true -R KldsSeeGhosts/ComfyStudio`.
12. Start the first publishing run: `gh workflow run rune-release.yml --ref main`. Check
    that release `build-N` has both signed manifests, the DMG, the setup exe, the IPA
    and `altstore-source.json`.
13. First install, once per device: the DMG on each Mac, the setup exe on Windows, and
    the IPA through Signulous. Later builds arrive through the in-app updater.

## Final tree check

Run from the repository root on `t3/go-public`. The first command looks for tailnet
addresses, `ts.net` names and home directory paths by pattern. The second looks for the
exact sensitive values, as whole words, from a file kept outside the repository.

```sh
git grep -n -I -i -E '100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.[0-9]+\.[0-9]+|\.ts\.net|tail[0-9a-f]{6}|/Users/[a-z]|[a-z]:\\\\users\\\\|/home/[a-z]'
git grep -n -I -i -w -F -f ~/Documents/ComfyStudio-backups/history-rewrite/needles.txt
```

Expected output: two generic lines from the first command (the `100.64.0.0/10` range
in `design/ios-design-spec.md` and the `<broker-mac>.<tailnet-name>.ts.net` placeholder
in `docs/windows-comfyui-lifecycle.md`) and nothing from the second.
