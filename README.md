# nrz - ONREZA Platform CLI

[![CI](https://github.com/ONREZA/nrz-cli/actions/workflows/release.yml/badge.svg)](https://github.com/ONREZA/nrz-cli/actions)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

`nrz` is a Rust CLI for ONREZA project lifecycle: detect, dev, build, deploy, database, KV, env vars, domains, and releases.

## Installation

### Linux/macOS
```bash
installer="$(mktemp)"
curl -fsSL https://raw.githubusercontent.com/onreza/nrz-cli/main/install.sh -o "$installer"
less "$installer"  # optional: review before running
bash "$installer"
rm -f "$installer"
```

### Windows (PowerShell 7+)
```powershell
$installer = (New-TemporaryFile).FullName
iwr -useb https://raw.githubusercontent.com/onreza/nrz-cli/main/install.ps1 -OutFile $installer
Get-Content $installer  # optional: review before running
pwsh -NoProfile -File $installer
Remove-Item $installer
```

Both installers verify the downloaded archive against the SHA-256 manifest
published with the selected GitHub release.

### npm
```bash
npm install -g @onreza/nrz
npm install -g @onreza/nrz@beta  # prerelease channel
```

With npm 12 or newer, allow the native binary installer explicitly:

```bash
npm install -g --allow-scripts=@onreza/nrz @onreza/nrz
npm install -g --allow-scripts=@onreza/nrz @onreza/nrz@beta
```

This permits nrz's postinstall script to download and verify the native binary.

### From source
```bash
cargo install --git https://github.com/onreza/nrz-cli
```

## Quick Start

```bash
# 1) Authenticate (or pass --token / NRZ_TOKEN in CI)
nrz login

# 2) Create local scaffold and optionally link/create platform project
nrz init
# alternatives:
# nrz init --local
# nrz init --create --name my-app
# nrz init --project-id proj_abc123

# 3) Detect framework and persist it to onreza.toml
nrz detect --save

# Explain what build/deploy config the CLI will use
nrz config explain --json
# Local-only explanation without fetching server project settings:
# nrz config explain --local --json

# 4) Local development with ONREZA emulation (KV + DB)
nrz dev

# 5) Validate build output
nrz build

# 6) Deploy
nrz deploy --prod
```

## Core Commands

| Area | Commands |
|------|----------|
| Project | `nrz init`, `nrz link`, `nrz projects list`, `nrz projects create --name <slug>` |
| Build/Deploy | `nrz detect`, `nrz build`, `nrz deploy`, `nrz rollback` |
| Product copies | `nrz fork --product-id <UUID> plan --spec <file>`, `create --spec <file>`, `show <fork-id>`, `usage <fork-id>` |
| Selective releases | `nrz publish --source-environment <UUID> --source-composition <UUID> --target-environment <UUID> --service <UUID> --preview` |
| Runtime | `nrz deployments`, `nrz logs` |
| Edge Rules | `nrz rules check`, `nrz rules status --effective`, `nrz rules explain <url>`, `nrz rules pull`, `nrz rules publish --wait` |
| Database | `nrz db list`, `nrz db query "SELECT 1"`, `nrz db schema`, `nrz db branches` |
| Remote KV v2 | `nrz kv-v2 stores list`, `nrz kv-v2 branches --store <UUID> list`, `nrz kv-v2 attachments get --project-id <UUID> --environment-id <UUID>`, `nrz kv-v2 data --store <UUID> --branch <UUID> get <key>` |
| Local KV | `nrz kv get <key> --env preview`, `nrz kv set <key> <value> --ttl 60 --env preview`, `nrz kv list --prefix app_` |
| Service environment | `nrz context use <environment> --service <UUID>`, `nrz env list`, `nrz env set`, `nrz env delete`, `nrz env validate`, `nrz env exec -- <command>` |
| Domains | `nrz domains list`, `nrz domains add example.com`, `nrz domains verify <domain_id>` |
| Account | `nrz whoami`, `nrz workspace list`, `nrz workspace switch <slug>`, `nrz workspace resume --workspace <slug>`, `nrz upgrade` |

Interactive commands that use a saved `nrz login` credential for a Hobby workspace
count as activity. CI, Builder, JSON mode, commands using `--token`, `NRZ_TOKEN`
or `NRZ_TOKEN_FILE`, and automatic deployments do not extend the inactivity
deadline. If the workspace is already suspended, run
`nrz workspace resume --workspace <slug>` before cleanup starts. This requires
permission to manage projects in the workspace.
For machine-readable output, pass `--json --force` to confirm resumption
without a prompt.

Run `nrz upgrade` if your version lacks `workspace resume`, or open the affected
workspace in the ONREZA console to record activity or restore service.
If a workspace was renamed, you can still select its saved profile. The CLI
resolves the target from its login credential and shows the current workspace
slug before you confirm. Run `nrz login` again to save its current slug locally.

Use `nrz kv-v2 attachments get` to read the environment's KV attachment,
its generation and its availability. Pass that generation to
`attachments set --expected-generation <GENERATION> --store <UUID> --branch <UUID>`
to attach a branch, or to `attachments delete --expected-generation <GENERATION> --force`
to detach it and keep its data. Each command takes `--project-id` and
`--environment-id`. An unavailable attachment reports `available: false`
and keeps its Store and branch IDs. Its complete generation token can still be used to
detach the branch. If the generation changed, read the current attachment
before deciding whether to repeat the operation. To inspect or change the
contents of the attached branch, pass its `storeId` and `branchId` to
`nrz kv-v2 data`.

Check `attachable` in `nrz kv-v2 stores list` or `stores info` to identify
Stores that support environment attachments. Human output uses the Store's
display name when present. JSON output includes the canonical `name` and the
optional `displayName`. For data shared with `ctx.kv`,
use nonempty UTF-8 keys up to 512 bytes and avoid glob patterns and the
reserved `:meta` suffix. Binary values work
through the Functions encoding within runtime payload limits. On attachable
Stores, `data get` includes record attributes when the key exists. `data put`
preserves an existing key's metadata and expiry. Use `--replace` to set the
complete record, optionally passing `--metadata <JSON object>` and
`--expires-at <RFC3339>`. Omitted attributes are cleared during replacement.
Attachable Stores always acknowledge durable writes and deletes. Legacy Stores
support buffered writes, `--durable` and branch batching configuration.

Prerelease binaries can be tested with `nrz upgrade --channel beta`,
or a pinned version such as `nrz upgrade --version v0.33.0-beta.0`.

Breaking beta migrations and exact required actions are documented in
[`docs/breaking-changes.md`](docs/breaking-changes.md). Sections marked
`UNRELEASED` are plans, not current CLI behavior.

For a Product with several Services, pass `--service <UUID>` to `nrz env`
or select the Service once with `nrz context use`. A single Service is selected
automatically. Use `--all` to set or delete its default and `--environment`
to set or delete an override. Deleting the default preserves existing overrides.

## Edit Edge Rules

Select the Service and Environment with `nrz context use` or pass
`--service-id <UUID> --environment <name-or-id>` to remote `nrz rules` commands.
Without a Service flag or saved context, the CLI selects the sole available
Service. For Projects with several Services, select one explicitly.
Use `status --json` to compare the local file with the active USER rules,
`status --effective --json` to inspect the serving release and adapter rules,
and `pull --json` to export the user-authored rules to `onreza.rules.toml`.

Use `nrz rules check --json` to validate the file and read diagnostics.
`nrz rules explain <url> --local --json` evaluates the local rules with the
active adapter rules. It sends a synthetic request to the platform's evaluator.
It leaves domain routing and effects that depend on a live request for separate
verification. Use synthetic values for request headers and query parameters.

With approval to publish, run `nrz rules publish --wait --json`. Pass
`--expected-user-id <UUID>` with `userId` from pull or `active.id` from status
to compare against the state you started editing. If status confirms an absent
USER contribution, use `--expected-user-id absent`. Review changes again if the
server reports a conflict. Use `--force-rules` to replace dashboard-authored
content that differs from the file. Publishing identical content transfers
ownership to the file without the flag. Publication without `--wait` returns the queued
deployment ID. Check the first response at the expected live URL after activation.

For a domain-wide www redirect when attaching the apex of a connected zone, run
`nrz domains add example.com --redirect-from-www`. The same Service selection
applies.

## Test a change in a Product copy

Pass the same JSON document to `fork plan` and `fork create`. Start the plan with
the running parent environment ID, a future UTC `expiresAt`, and a stable
`idempotencyKey`. Supply `databases` for the parent’s database instances and
`approvedSecretIds` for any secrets you choose to copy.
The plan lists the parent's Services, database instances, secret IDs and blockers.
For each database, choose `fork` or `omit` by `sourceDatabaseEnvironmentId`.
A manual copy can also choose `existing` with an explicit `targetDatabaseEnvironmentId`
in its selected `targetWorkspaceEnvironmentId`.

After creation, use `fork show` to read progress and the resolved resource IDs.
Use `fork update` to change Services while keeping the copy's test data. To release
a tested Service, preview its exact source composition with `nrz publish`, then
repeat the selection with a UUIDv7 `--idempotency-key`. Git and CLI releases use
the selected artifact unchanged with the target runtime configuration. If the target Service
changed, pass the exact replacement from the response through `--confirmations`.
`fork delete` starts cleanup. Check `fork show` for the outcome and `fork usage`
for measured charges.

Use `fork policy <source-id> set` to authorize PR copies and `disable` to turn them off.

## Agent Skills

This repository includes reusable skills for AI coding assistants in `skills/`:
- `nrz-cli-deploy`
- `nrz-cli-ci-automation`
- `nrz-cli-env-db-kv`
- `nrz-cli-project-bootstrap`

Install from Context7:
```bash
npx ctx7 skills install /onreza/nrz-cli nrz-cli-deploy
npx ctx7 skills install /onreza/nrz-cli nrz-cli-ci-automation
npx ctx7 skills install /onreza/nrz-cli nrz-cli-env-db-kv
npx ctx7 skills install /onreza/nrz-cli nrz-cli-project-bootstrap
```

## Automation and JSON Mode

The CLI is designed for both human and machine usage:
- Global flags: `--json`, `--token`, `--workspace`.
- Env vars: `NRZ_JSON`, `NRZ_TOKEN`, `NRZ_WORKSPACE`; `NRZ_ENVIRONMENT` selects the platform execution context for every Environment-aware command. Legacy `NRZ_ENV` is scoped only to the local `kv` namespace.
- In JSON mode, commands return structured output in `stdout`; errors are JSON with exit code `1`.

Example:
```bash
nrz deploy --json --token "$NRZ_TOKEN" --workspace my-team --environment production
```

Deploy JSON reports `previewProtected` for the selected Environment address using
the Server's Environment type and project policy. If the policy cannot be read,
the value is `null` with a warning; the deployment remains live.
`verification.url` identifies the same stable Environment address tested by
`--verify`. Before contacting the application, `--verify` waits up to 60 seconds for
DNS publication while the same deployment remains active at that address.
If verification fails after activation, check the deployment ID and its live
status before redeploying.

`nrz rollback --environment production --list` lists retained releases and
saved compositions.
When a Product moves to another Workspace, each environment starts its release
history with its current running Services. Earlier releases are unavailable for rollback.
Use `--release-id <release-id>` to reactivate one Service or
`--composition-id <composition-id>` to restore the complete saved composition.
The server rejects an ID of the wrong kind. The request reports an operation
ID and desired generation. An Edge receipt confirms when it is live.
After a lost response check the Environment state before retrying. Each CLI
invocation issues a new command.
By default, activation waits for the current rollout's final observation.
Add `--finish-observation-early` to finish that observation early for this
activation; process grace and connection draining remain unchanged.

For a local deployment the CLI requests permission over HTTPS, then opens
a direct QUIC connection over UDP. When the receiver offers an ONREZA relay,
the same connection can use secure WebSocket over TCP/443 from the first
attempt. On restricted networks, allow WebSocket upgrades and HTTPS CONNECT
to the relay. The relay client honors `HTTPS_PROXY`, `ALL_PROXY` and
`NO_PROXY` (including lowercase names) for HTTP and HTTPS proxies.
If the connection times out, share the operation ID with support.

The CLI reports upload timing, path, retries, proxy use and classified
failures to ONREZA for the admitted operation. These diagnostics exclude
file names, payloads, network addresses, proxy credentials and transfer grants.
A failed diagnostic request cannot change the publication outcome.

`nrz deploy --wait-timeout 600` waits up to 600 seconds for activation after
source publication (default: 1800 seconds, or 30 minutes, to allow queued
blue-green activation and preparation). This does not change upload timeouts;
the wait deadline also bounds in-flight status requests. If activation is not confirmed in time, the CLI exits with code
1 and `DEPLOY_WAIT_TIMEOUT`, including the deployment ID, URL, and last known
status. The deployment is not cancelled and may still complete on the server;
check its status before starting another deployment. A timeout or status-read error
finishes the uploaded build's log session with a warning, without marking the build
as failed. Confirmed deployment failures still retain their failure diagnostics.

Run `nrz deployments --id <DEPLOYMENT_UUID> [--json]` to inspect the publication,
activation outcome, current release and S3 confirmation separately. If the last
copy was lost, `publication.loss` reports whether a CLI upload is required or
how the automatic rebuild progressed. Inspect `rebuildId` separately using the
same command. A rebuild may produce a different release.
While a rollback can still be cancelled in Console, `cancellableRollbackId`
identifies the command, including across retries during a move.
A successful deployment reports `activationConfirmed: true` as soon as activation succeeds.
During the next 300 seconds a changed process can trigger recovery after a
repeated crash or sustained failure of a configured readiness check. The report
shows the triggering layer, the resulting release when known, and any failure
while restoring the previous release. Recovery can finish after the window.
The archive upload runs independently of activation.

## Configuration

Project configuration is stored in `onreza.toml` (committed to git). Local runtime state is stored in `.onreza/` (must stay gitignored).

Reference:
- [`docs/onreza-toml.md`](docs/onreza-toml.md)
- [JSON Schema](https://docs.onreza.ru/schemas/onreza-project-v1.schema.json) (generated; `nrz init` wires it via `#:schema`)

## Development

See [the contributor guide](docs/development.md) for local development of
detection, framework adapters, generated contracts and Functions inspection.

```bash
proto install                                  # install pinned tools
proto run moon -- setup                         # install Rust components and Cargo tools
proto run moon -- run workspace:hooks            # install git hooks (lefthook)
proto run moon -- run workspace:fmt              # format Rust code
proto run moon -- run workspace:clippy           # strict lint
proto run moon -- run workspace:test             # all tests
proto run moon -- run workspace:check            # standard local quality gate
proto run moon -- run workspace:cpd              # reject new duplicate code
proto run moon -- run workspace:mutants          # full mutation test (long-running)
cargo build --release                          # release build
bun .dagger/scripts/capture-git-metadata.ts
dagger call release-metadata --source=. --git-metadata=.nrz-release/git.json --channel=beta --bump=minor
```

Commit messages are validated with Conventional Commits via Cocogitto + Lefthook, format: `type(scope): subject`.
Release version/package metadata and GitHub publishing remain Dagger-owned; do not use `cog bump` as the nrz release path.

## Supported Binary Targets

| Target |
|--------|
| `linux-x64` |
| `darwin-x64` |
| `darwin-arm64` |
| `win32-x64` |

## License

MIT
