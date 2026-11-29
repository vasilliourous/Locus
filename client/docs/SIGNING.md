# Client release signing — Chrysalis

```
audience:    human-operator
status:      live
authoritative-for: release signing, key custody under .chrysalis-keys/
verified-against: client/scripts/, .github/workflows/client.yml
```

> **The private key is a single point of failure in both directions.** Losing it
> means no installed client can ever accept another update. Leaking it means
> anyone can publish a build every client will install. Read this before
> touching anything under `.chrysalis-keys/` or the CI signing step.

---

## 1. Why signing exists at all

`tauri-plugin-updater` **mandatorily** verifies a minisign signature over every
downloaded update:

```rust
// tauri-plugin-updater-2.11.0/src/updater.rs:740
verify_signature(&buffer, &self.signature, &self.context.config.pubkey)?;
```

There is no bypass. The `dangerous_*` config flags affect TLS only, not
signature verification. So the plugin can only install a package that was signed
by a key whose public half is compiled into the app.

This is the trade for using the plugin's install path — which handles NSIS on
Windows, `.app`/`.dmg` on macOS, and the Linux package formats correctly. The
retired Wails client hand-rolled that and destroyed an installation (FIXES #22),
so we keep the plugin and pay the cost of key management.

---

## 2. What the plugin actually verifies

Verified by reading `minisign-verify-0.2.5` **and** `tauri-plugin-updater-2.11.0`
(the crate that calls it), and by an end-to-end test against this keypair:

- It is **real minisign format**, not raw Ed25519: an Ed25519 key plus an 8-byte
  key ID, and a signature carrying a *global* signature over the trusted comment.
  OpenSSL alone cannot produce this — use the `minisign` tool.
- The plugin's `verify_signature()` calls `base64_to_string()` on **both** the
  pubkey and the signature, and that helper requires the result to be UTF-8
  **text**. So both fields are base64 of the corresponding file's *entire text*:
  `base64(chrysalis_update.pub)` and `base64(<artifact>.sig)`. See §3 for why the
  pubkey is the trap.
- The key ID in the signature must match the key ID in the public key, or
  verification fails with *"created with a different key"*.

### Proven, not assumed

Both halves were tested before any production code was written:

| Case | Result |
|---|---|
| Artifact signed with the real key, verified via the plugin's own decode+verify path | **OK** |
| Artifact tampered with after signing | **FAILED: signature verification failed** |
| Correct signature, wrong public key | **FAILED: created with a different key** |

A verifier that accepts anything would be worse than none, which is why the
negative cases are recorded here.

> **What these original tests missed, and why it matters.** They verified the
> *cryptography* — sign, tamper, wrong key. They did not verify the *plumbing*:
> that the values written into `tauri.conf.json` and into the hub's
> `signature_<platform>` column are the ones this decode path expects. Both were
> wrong in the first release that used them (2026-09-29), and the failure
> appeared only on a real device, at install time. The lesson is that "the
> signature verifies" and "the signature is delivered in the right envelope" are
> different claims, and only the first was tested. The second is now pinned by
> `client/src-tauri/tests/update_signature_contract.rs`.

---

## 3. The keypair

| | |
|---|---|
> **ROTATED 2026-10-16 (3.3.0).** The previous keypair (key ID `64D65025E2E479FD`)
> was unrecoverable — it existed only in the write-only GitHub Actions secret
> store and no offline copy was ever made. It was replaced rather than recovered.
> The table below describes the key in use **now**; clients built against the old
> key cannot auto-update (§5), and the recovery procedure for that fleet is
> [`../../docs/operate/RELEASE-RECOVERY.md`](../../docs/operate/RELEASE-RECOVERY.md).

| | |
|---|---|
| **Public key (as configured)** | `dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgNERBOUI0OEYzOTI1MUNFRgpSV1R2SENVNWo3U3BUY1p3VnpKbjg1MkpVZEw0dnVMUEJWRC91RXBjTU1ibmx6dWxZeENKZjZoRgo=` |
| **Underlying minisign key** | `RWTvHCU5j7SpTcZwVzJn852JUdL4vuLPBVD/uEpcMMbnlzulYxCJf6hF` |
| **Where it lives** | `client/src-tauri/tauri.conf.json` → `plugins.updater.pubkey` |
| **Secret key** | The `*_UPDATE_KEY_B64` entry in `server/secrets.env.age` — the durable copy. `.chrysalis-keys/chrysalis_update.key` is a per-session cache extracted from it. The entry is `CHRYSALIS_UPDATE_KEY_B64`, or `LOCUS_UPDATE_KEY_B64` in any bundle encrypted before 2026-11-25; both scripts accept either. |
| **Where it must go** | GitHub Actions secret `CHRYSALIS_UPDATE_KEY` (**the only name since 2026-11-29**), **and** an offline copy you control, **and** a passphrase-encrypted backup inside `server/secrets.env.age` |
| Key ID | `4DA9B48F39251CEF` (shown in the `.pub` comment line) |

The three-way custody in the last row is not decoration. The reason this rotation
was necessary at all is that the previous key had only the *first* of those three
copies, and it was the one that cannot be read back.

### ⚠️ The configured pubkey is base64 of the WHOLE `.pub` file — not the bare key

This is the single easiest thing to get wrong, and it was wrong until
2026-09-29. `tauri-plugin-updater` runs `base64_to_string()` over the pubkey
**before** `PublicKey::decode()`, and that helper insists the decoded bytes are
valid UTF-8 *text*. So:

| Value | Result |
|---|---|
| base64(the whole `.pub` file text) | ✅ decodes to text, `PublicKey::decode` accepts it |
| the bare key line (`RWT9ee…`) | ❌ `base64_to_string` fails — its 42 bytes are binary, not text |

The failure mode is worth knowing because it is confusing out of context: the
student sees

```text
The signature RWT9eeTiJVDWZDZ8hFQ7TOE6BW7OEwARW+kVEU7m2jIlxcjfiGR9InKW
could not be decoded, please check if it is a valid base64 string.
```

(The key in that transcript is the one retired 2026-10-16. The text is the
message that was actually printed on 2026-09-29 and is kept verbatim; the value
that would be printed today is the bare form of `RWTvHCU5…` above.)

— an error naming the *signature* while the actual fault is the *pubkey*, because
the plugin decodes the pubkey first. The configured value is derived
deterministically:

```sh
# Regenerate the configured form from the .pub file
base64 -w0 .chrysalis-keys/chrysalis_update.pub
```

`client/src-tauri/tests/update_signature_contract.rs` pins this: it reads
`tauri.conf.json`, applies the plugin's own decode, and asserts the result is
minisign text matching `.chrysalis-keys/chrysalis_update.pub`. It also asserts the bare
key is rejected, so the trap cannot be reintroduced silently.


The key has **no passphrase**, deliberately: CI must sign non-interactively. That
makes the secret-store copy the only thing protecting it — treat it like the
production database credentials.

`.chrysalis-keys/` is in the root `.gitignore`. Verify it stays that way:

```sh
git check-ignore -v .chrysalis-keys/chrysalis_update.key
```

### The working copy is a cache, extracted per session

`.chrysalis-keys/chrysalis_update.key` is **not kept between sessions** and an empty
`.chrysalis-keys/` is the normal state after a clone. The durable copy is
the `*_UPDATE_KEY_B64` entry in `server/secrets.env.age`. To sign anything locally:

```sh
export LOCUS_SECRETS_PASSPHRASE_FILE=decryptionkeyforsecretsdeleteafteruse.txt
./server/scripts/chrysalis-key-extract.sh           # writes 0700 / 0600, verifies the key ID
#  ... sign ...
./server/scripts/chrysalis-key-extract.sh --remove  # drop the cache again
```

Why it works this way: the directory is gitignored, so on 2026-10-16 it vanished
with the working tree and took the key with it. Making the cache empty by default
means the *recovery* route is the route used every day, so it is exercised rather
than discovered broken. [`../../.chrysalis-keys/README.md`](../../.chrysalis-keys/README.md)
owns the detail.

---

## 4. Generating a replacement keypair

Only do this if the key is lost or must be rotated — see §5 for the
consequences. Requires the real `minisign` tool (the crate in the registry,
`minisign-verify`, is **verify-only** and cannot sign).

> This procedure was executed on 2026-10-16 to produce the current key
> (`4DA9B48F39251CEF`). It is kept as the procedure because a rotation will be
> needed again, and the *custody* steps below are the ones that were missed last
> time — the generation steps were never the problem.

```sh
# Fetch minisign 0.12 (or newer) for your platform
curl -sSL -o minisign.tar.gz \
  https://github.com/jedisct1/minisign/releases/download/0.12/minisign-0.12-linux.tar.gz
tar xzf minisign.tar.gz

# -G generate, -W no passphrase (required for non-interactive CI signing)
# THE PATHS ARE THE TRAP — see the note below. Run this from the REPO ROOT.
./minisign-linux/x86_64/minisign -G -W \
  -p .chrysalis-keys/chrysalis_update.pub -s .chrysalis-keys/chrysalis_update.key \
  -c "Chrysalis client update signing key"

# BEFORE anything else: confirm the private key cannot be committed.
# Generating into a non-ignored path is how a live signing key becomes a
# one-`git add -A` incident.
git check-ignore -v .chrysalis-keys/chrysalis_update.key
```

> **Generate at the repo root, never in `client/`.** The contract test resolves
> `.chrysalis-keys/` as `CARGO_MANIFEST_DIR/..` — that is, the repo root — and its
> mismatch assertion only runs **when the file it looks for exists**. A key
> generated at `client/.chrysalis-keys/` is therefore not found, the assertion is
> skipped, and the test **passes regardless of whether the configured pubkey
> matches the key**. It reads as a green guard over the one relationship it exists
> to check. This was hit during the 2026-10-16 rotation and caught only by a
> deliberate wrong-key probe (`update_signature_contract.rs`,
> `the_configured_pubkey_is_base64_of_the_public_key_file`).

Then, **before shipping anything**:

1. Put the public key into `tauri.conf.json` → `plugins.updater.pubkey` as
   **base64 of the whole `.pub` file** — *not* its second line. See §3: the bare
   key line fails at the plugin's `base64_to_string` step. Derive it:
   `base64 -w0 .chrysalis-keys/chrysalis_update.pub`.
2. Put the whole `chrysalis_update.key` file into the `CHRYSALIS_UPDATE_KEY` GitHub
   secret — see §4a for the exact command.
3. Put an offline copy somewhere you control: a password manager, and ideally a
   second location. **This is the copy whose absence caused the 2026-10-16
   rotation.** An Actions secret is not a backup — it is write-only, so it can
   never be read back to become one.
4. Add a passphrase-encrypted backup of the private key to
   `server/secrets.env.age` (`server/scripts/secrets-encrypt.sh`), so a clone
   plus the passphrase can reproduce it. This bundle deliberately excluded the key
   until 2026-10-16; that exclusion is what made a lost Actions secret
   unrecoverable, and generating the key locally first is what removed it.
5. Re-run the sign/verify round trip in §6, **including the negative cases**.
6. Retarget the two key literals that pin the *shape* of the values: the bare key
   in `client/src-tauri/tests/update_signature_contract.rs`
   (`the_bare_public_key_is_not_a_valid_pubkey`) and the table in §3. Leaving the
   old key in place there makes the guard test a value that no longer exists,
   which reads exactly like a passing guard.

---

## 4a. Installing the secret on GitHub — and why a migrated repo loses it

**CI reads the key from the repository's Actions secret `CHRYSALIS_UPDATE_KEY`, and only that name.** The `LOCUS_UPDATE_KEY` alias was retired on 2026-11-29.
If it is absent the signing step fails with:

```text
::error::LOCUS_UPDATE_KEY is not set. A release without signatures cannot be
installed by any client — see client/docs/SIGNING.md.
```

That failure is deliberate (an unsigned release is installable by nobody), but
the message does not say *how* to fix it, which is a real cost when it fires.

```sh
# From a checkout, with gh authenticated against the right account.
# If .chrysalis-keys/ is empty, recover the key from the bundle first — the recovery
# procedure is docs/operate/RELEASE-RECOVERY.md §2:
gh secret set CHRYSALIS_UPDATE_KEY --repo vasilliourous/Locus < .chrysalis-keys/chrysalis_update.key

# Verify it exists (prints only names and dates, never values):
gh secret list --repo vasilliourous/Locus
```

### ⚠️ Secrets do NOT survive a repository move

This is the trap that has already cost a full red CI run. GitHub Actions secrets
are stored against the **repository**, and **none** of the following carry them:

| Operation | Do secrets come with it? |
|---|---|
| `git clone` / copying the working tree | **No** — secrets are not in git at all |
| Renaming the repository | **Yes** — a rename keeps the same repository |
| Creating a new repository from this one | **No** |
| Transferring ownership | **Yes** — same repository, new owner |

So after a copy or a fresh repo, the signing secret must be re-set by hand
**before the first `v*` tag**, or the tag fails at signing. The key file is not in
git — and `.chrysalis-keys/` is deliberately emptied every session, so a copy of the
tree carries neither the key nor a stale copy of it. The durable sources are the
offline copy at `~/.chrysalis-secrets/chrysalis_update.key`, the Actions secret, and the
passphrase bundle; `server/scripts/chrysalis-key-extract.sh` rebuilds the cache from
the bundle in one command.

The **same key must be used**, not a freshly generated one: the matching public
half is compiled into every already-installed client, and a new key produces
updates those clients will all refuse (§5). The one exception is a deliberate
rotation, which also requires a new `pubkey` in `tauri.conf.json` and a major
version bump — the rotation itself is that exception, and
[`../../docs/operate/RELEASE-RECOVERY.md`](../../docs/operate/RELEASE-RECOVERY.md)
is its runbook.

### The key IS in the passphrase-encrypted secrets bundle (since 2026-10-16)

Every server credential moved into a committed, passphrase-encrypted file on
2026-10-16 (`server/secrets.env.age`, see
[`../../docs/operate/SECRETS-MANAGEMENT.md`](../../docs/operate/SECRETS-MANAGEMENT.md)).

**The old signing key could not be included, and that is exactly why it was
lost.** It existed *only* in the GitHub Actions secret store; Actions secrets are
write-only by design — no API, `gh` command, or UI action returns the value, with
or without a token — so there was never a copy on any machine to encrypt. When
that key needed to be used, it could not be retrieved, and the fleet it signed
for could not be updated; the record of those attempts is in the operator's
recovery manifest at `~/.chrysalis-secrets/RECOVERY-MANIFEST.md`.

**The key in use now is backed up there deliberately**, per §4 step 4. The
rotation changed the order of operations: generate locally *first*, encrypt a
backup into the bundle, then set the Actions secret. That ordering is what makes
the loss of an Actions secret survivable, and skipping step 4 recreates the
2026-10-16 failure exactly. The bundle entry is `*_UPDATE_KEY_B64`, base64 of
the whole key file; recovering it is
[`../../docs/operate/RELEASE-RECOVERY.md`](../../docs/operate/RELEASE-RECOVERY.md) §2.

The result is an asymmetry worth stating plainly: a clone plus the passphrase is
now enough to **sign a release**, which was not true before this rotation.

### The check that cannot be done locally

Nothing in the repo can prove the *secret* is set — that state lives on GitHub.
`client/src-tauri/tests/update_signature_contract.rs` proves the config and the
`.pub` file agree, and that the publish path guards the signature shape. It
cannot see the secret. The only test is the first tag push, so set the secret
*before* tagging.

---

## 5. Rotation — the hard constraint

**A client only trusts the public key it was built with.** There is no
server-side mechanism to hand out a new one. So rotating the key means:

- Every client built with the **old** key will refuse every update signed with
  the **new** key. Permanently.
- Those clients can only be moved forward by an update signed with the **old**
  key. If the old key is lost, they can only be updated by reinstalling by hand.

Therefore:

| Situation | Consequence |
|---|---|
| Key **lost**, clients in the field | Those clients can never auto-update again. Recovery is a manual reinstall (a new installer signed with the new key). |
| Key **leaked** | Anyone can publish a malicious build that every client installs. Rotate immediately; accept that old clients need manual reinstalls. |
| Key **leaked and clients small** | Cheaper to rotate early. This is one argument for rotating while the fleet is small. |

**The public key is part of the app's identity.** Changing it is a breaking
change on the same level as changing the app ID, and it must be planned as one.

### This has now happened (2026-10-16)

The rotation below is not hypothetical. The old key (`64D65025E2E479FD`) was
lost, and the sequence actually executed was:

- Every client built before the rotation trusts only the **old** public key, so
  none of them can auto-update any more. The app identity was unchanged *by that
  rotation* (it was `com.locus.client`), so the fix was a **manual uninstall +
  reinstall** of the new build for each affected device — not a new app.
  *(The identity has since moved to `com.chrysalis.client`, 2026-11-25, with a
  data-root adoption; that does not change this remedy. See
  `../../docs/reference/NAME-MIGRATION.md` §3.2.)*
- The version ladder is deliberately **continuous across the rotation** (the
  rotation itself shipped as `3.3.0`, following the `3.2.30` that preceded it).
  A reinstall onto the new key therefore lands in the middle of the same ladder,
  so the reinstalled client *can* auto-update to whatever follows. Had the ladder
  been reset to a new major, every future release would also need a manual
  install — which is the concrete reason the app identity was kept.
- Because the hub advertises one active release to **every** client, a device
  still running an old-key build will download the new release and fail at
  signature verification. That failure is expected and is the signal that the
  device has not been reinstalled yet; it is not a broken release.


---

## 6. Verifying a signature by hand

```sh
# A raw updater payload (Linux/macOS, and the retired portable Windows client):
minisign -V -p chrysalis_update.pub -m locus-linux-amd64 -x locus-linux-amd64.sig
# The Windows installer — signed separately, because minisign signs exact bytes
# and a Windows client updates from THIS file, not from the raw binary:
minisign -V -p chrysalis_update.pub \
  -m installer-Locus_3.2.14_x64-setup.exe \
  -x installer-Locus_3.2.14_x64-setup.exe.sig
```

Expected: `Signature and comment signature verified`.

To test exactly what the plugin does (including the base64 wrapping), build the
harness described in §2 — it base64-encodes the `.sig` and `.pub` files, decodes
them, and calls `minisign_verify::PublicKey::decode` + `verify`. That is the only
test that proves the *plugin* will accept the signature, as opposed to minisign
verifying its own output.

---

## 7. Where signing happens in the pipeline

```
CI build  →  four raw binaries + the Windows NSIS installer + manifest.json
          →  sign EACH raw binary with minisign       ← the signing secret
          →  sign the Windows INSTALLER separately
          →  attach binaries, installers and .sig files to the GitHub Release
                                                    ↓
hub       →  fetch-release.py downloads and verifies format + SHA-256
          →  update_config gains signature_<platform> columns
                                                    ↓
client    →  checks GET /api/update?version=…&platform=…
          →  the hub answers with the DYNAMIC manifest shape:
                 { "version": "2.3.0", "url": "…", "signature": "…" }
          →  UpdaterBuilder::endpoints([our url]) -> check() -> Update
          →  install(), which re-verifies the minisign signature
```

> **On Windows the signed payload is the installer, not the raw binary.** The
> signature must cover the exact bytes the client installs — minisign signs
> bytes, not filenames — so signing only `locus-windows-amd64.exe` would leave
> the installer unverifiable and no Windows client able to update. The Windows
> slot in `update_config` therefore points at the installer, carrying the
> installer's own signature.

### Why the dynamic manifest shape, and not a hand-built `Update`

The first design attempted to construct a `tauri_plugin_updater::Update`
directly from hub data. **That does not compile**: two of its fields
(`extract_path`, `context`) are private, so a struct literal from outside the
crate is rejected. Only `Updater::check()` produces one.

The workable route uses what the plugin *does* expose:

- `UpdaterBuilder::endpoints(..)` **replaces** the configured endpoint list, so
  a URL built at runtime is honoured (and `tauri.conf.json` can leave
  `endpoints` empty, meaning no stale static manifest can ever be consulted).
- `check()` accepts a **dynamic** response — a single `{version, url, signature}`
  object — which the hub can serve directly, per platform and per entitlement.

So the plugin owns download, mandatory signature verification and the platform
install, while the *decision* stays ours.

Two independent integrity checks on purpose: SHA-256 catches a corrupted or
truncated download; the minisign signature catches a *substituted* artifact,
which a hash published by the same server could never detect.

---

## 8. Related

- `client/docs/UPDATE-ARCHITECTURE.md` — why the updater is hub-mediated
- `docs/operate/RELEASING.md` — publishing a build to the hub
- `docs/operate/OPS.md` → "Client Update System"
- `docs/reference/FIXES.md` — the historical defects this design avoids
