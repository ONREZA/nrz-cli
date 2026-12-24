# Breaking Changes and Migration Guide

This document is the canonical, machine-readable migration guide for breaking
`nrz-cli` changes. `CHANGELOG.md` remains the release history; this file explains
required user actions. Sections marked `UNRELEASED` describe implemented but
unpublished behavior
and must receive exact `from`/`to` versions before release.

## UNRELEASED — Managed PostgreSQL commands

Run `nrz upgrade` before using `nrz db`. The Kaiki V2 endpoints require a CLI
newer than 0.61.5. Older versions receive HTTP 426 (`CLI_UPDATE_REQUIRED`).

Remove `--preview-branches` from scripts. List and detail responses omit
`kaikiSyncNeeded` and `autoCreatePreviewBranch`. Handle unavailable limits,
a missing plan and connection information without a password. When multiple
databases are injected into services of a Product, select an exact database ID.

For database create, delete, start, stop and branch create or delete, read
`operationId` and `status` from the receipt. An accepted operation can still
be pending. Use `nrz db create --wait` or
`nrz db operation <OPERATION_ID> --database <DATABASE_UUID> --wait` to follow
it to completion. Keep the original creation key and request if the response
is lost.

## UNRELEASED — Product fork plans with SQL

Run `nrz upgrade` before planning a Product fork. The plan endpoint returns
HTTP 426 (`CLI_UPDATE_REQUIRED`) to CLI versions through 0.61.5 because they
require obsolete database fields. To check a saved specification, run
`nrz fork --product-id "$PRODUCT_ID" plan --spec plan.json`.

In the specification, set each database decision to `fork` to copy it or `omit`
to exclude it. The `existing` mode is no longer available. Review that choice
before creating a fork. In scripts, read `targetAvailable` once at the top
level of the plan. Database entries in the plan omit `targetAvailable` and
`targetDatabaseEnvironmentId`. Read the actual target database identifier
from the fork operation after creation.

## 0.60.0 — Product identifiers

Upgrade from 0.59.1 or earlier with `nrz upgrade` before deploying. The CLI
reads `productId` and `productEnvironmentId` from the API. Existing project
configuration and environment selections require no changes.

## 0.54.2 — Local native toolchains

The built-in Go, Dart, Flutter, and Hugo recipes for local `nrz deploy`
now require Go 1.27.4, Dart 3.14.1, Flutter 3.50.1, and Hugo 0.170.1,
respectively. Select the required compiler on `PATH` when using a
built-in install or build step.

Flutter 3.50.1 bundles Dart 3.14.0. If your Dart or Flutter project pins an
SDK range that excludes its selected version, update the range in
`pubspec.yaml` and regenerate `pubspec.lock` with that SDK before deploying.

## 0.52.0 — Service environment variables

Scripts upgrading from 0.51.2 or earlier must select a Service when a Product
has several. Pass `--service <UUID>` to `nrz env` or save the choice with
`nrz context use <environment> --service <UUID>`. In a single-Service Product
the CLI can select the Service automatically.

`nrz env set KEY --all` writes a Service default. To remove just the value in
QA, use `nrz env delete KEY --environment QA`. If the Service has a default
for that key, QA inherits it again. To remove the default itself, use
`nrz env delete KEY --all`. Other Services and explicit overrides keep
their values. To replace a linked Workspace variable with a value owned by the
Service, pass `--yes` when setting it.

In JSON mode, `env list` keeps `envVars` and `total`. Rows identify the scope
with `environmentId`, `environmentIds` and `inherited`. Reads and writes identify
the selected `serviceId` and `environmentId`. For writes, use the command result
and key in place of the former `created` flag.

## 0.41.0: runtime-inspected Functions publication

| Field | Value |
| --- | --- |
| Status | `RELEASED` |
| From version | `<=0.40.3` |
| To version | `0.41.0` |
| Required action | Upgrade the CLI when the platform enables the new protocol |
| Compatibility error | `CLI_UPDATE_REQUIRED` or an unsupported context protocol |

The CLI uses its native Functions runtime to evaluate module initialization,
exported `config` and handlers. Computed configuration is supported. Publication
sends the inspected metadata with the exact captured source bytes. The server
requires this metadata and no longer infers it from JavaScript syntax.

Run `nrz functions check` before publishing a project with Functions. Initialization
errors, invalid handlers and unsupported imports are reported locally. Handler
bodies are not invoked during inspection.

This change uses `execution-context-v2` and `runner-context-v4`; older clients
stop when negotiating the context. Once the compatible CLI release is available,
update it with `nrz upgrade`,
then retry the command. Existing project source need not be rewritten merely to
match the old static extractor's syntax restrictions.

## 0.39.0-beta.5: runner-context-v3

| Field | Value |
| --- | --- |
| Status | `RELEASED` |
| From version | `<=0.39.0-beta.4` |
| To version | `0.39.0-beta.5` |
| Required action | Upgrade `nrz-cli` before using the updated build plane |
| Compatibility error | `CLI_UPDATE_REQUIRED` |
| Platform rollout | Publish CLI, pin the exact archive digest, then activate Server and Builder together |

`runner-context-v3` makes `rootDirectory` and `packageManager` mandatory parts
of the deployment-scoped build snapshot. A platform runner no longer reads the
checkout-root `onreza.toml` before it knows the immutable root, and it does not
fall back to mutable local package-manager detection.

For Yarn builds, the platform image contains both Yarn Classic 1.x and modern
Yarn 4. The runner selects Classic only from explicit project evidence
(`packageManager: yarn@1` or a v1 lockfile); `.yarnrc.yml`, a modern lockfile or
an explicit newer Yarn version selects Yarn 4. In a nested workspace, project
evidence takes precedence and the checkout-root lockfile is the fallback.
Corepack network downloads are disabled, so a missing bundled toolchain fails
before executing user commands.

There is no v2 compatibility mode. Existing installations must upgrade:

```bash
nrz upgrade --channel beta --version 0.39.0-beta.5
```

The public execution-context protocol remains `execution-context-v1`; this
cutover changes the deployment-scoped platform runner contract only.

## 0.36.0-beta.2: execution-context-v1

| Field | Value |
| --- | --- |
| Status | `RELEASED` |
| From version | `<=0.36.0-beta.1` |
| To version | `0.36.0-beta.2` |
| Required action | Upgrade `nrz-cli` and select an Environment context |
| Compatibility error | `CLI_UPDATE_REQUIRED` |
| Platform rollout | Coordinated Server, Builder and CLI cutover |

### Who must migrate

- users of `nrz deploy`, Environment-backed `nrz dev`, `nrz env`,
  `nrz rules`, `nrz functions invoke` or `nrz domains add`;
- CI using `--env` or `NRZ_ENV`;
- custom roles/API keys used for deploy or configuration materialization.

Built-in `Owner`, `Admin` and `Developer` roles receive the new execution
permission. Custom roles and API keys are not expanded automatically because
that would silently grant plaintext secret-use authority.

### Environment selection

Before:

```bash
nrz deploy --env preview
NRZ_ENV=preview nrz deploy
```

After:

```bash
nrz context use preview
nrz deploy

nrz deploy --environment preview
NRZ_ENVIRONMENT=preview nrz deploy
```

`deploy`, Environment-backed `dev` and `env exec` do not silently default to
production. Repository selection is stored in gitignored
`.onreza/environment.json`. Use `nrz dev --local` for an explicit local-only
development session without Server configuration.

`nrz rules pull/publish/status`, `nrz functions invoke` and
`nrz domains add` now use the same selection order. `domains add` no longer has
an implicit production target; pass `--environment` or save repository context.

Machine-readable context responses expose the exact `selectionSource` as one
of `EXPLICIT`, `PROCESS`, `REPOSITORY` or `DEPLOYMENT`; the CLI never guesses a
newer Environment after Deployment admission.

### Secret input

Before:

```bash
nrz env set API_TOKEN secret-value --secret --env preview
```

After:

```bash
printf %s "$API_TOKEN" | nrz env set API_TOKEN --stdin --secret --environment preview
nrz env set API_TOKEN --from-file ./api-token.txt --secret --environment preview
```

Secret values are no longer accepted as positional arguments. Changing
secret/plain category or moving an existing legacy scope requires the explicit
safety flags reported by CLI remediation. If a key is declared in
`[env.declarations]`, its `plain`/`sensitive` visibility supplies the category;
otherwise `--plain` or `--secret` remains mandatory. `--note` writes only
non-secret metadata.

In this release, deleting a legacy Project definition required an explicit
`nrz env delete KEY --all`. See the 0.52.0 migration above for Service defaults
and Environment overrides.

`nrz env pull` and `nrz env push` are removed. Server state is authoritative:
use `nrz env set/delete` for mutations, `nrz env validate` for declaration
checks, and `nrz env exec -- <command>` for ephemeral local use without writing
plaintext dotenv files.

Platform runner credentials are internal. Builder passes a one-shot tmpfs token
file; CLI consumes and removes it before starting user commands. User automation
must continue to use normal `NRZ_TOKEN`/workspace credentials and must not set
`NRZ_RUNNER=PLATFORM` or `NRZ_TOKEN_FILE`.

### Permission migration

Automation that materializes configuration must receive `env.materialize` in
addition to its existing deploy permissions. Generic `env.read` continues to
return public values and secret metadata, never secret plaintext.

Migration checklist:

1. Upgrade CLI to the exact version recorded in this section.
2. Replace `--env` with `--environment` and `NRZ_ENV` with
   `NRZ_ENVIRONMENT` in automation.
3. Run `nrz context use <environment>` in linked interactive repositories.
4. Grant `env.materialize` only to custom roles/API keys that execute code with
   platform configuration.
5. Replace positional secret values with `--stdin` or `--from-file`.
6. Replace dotenv pull/push automation with exact `env set/delete` operations.
7. Run the affected command once in a non-production Environment.

### Stable failure behavior

| Error | Meaning | Remediation |
| --- | --- | --- |
| `CLI_UPDATE_REQUIRED` | CLI uses the retired execution protocol. | Upgrade to the recorded target version. |
| `ENV_MATERIALIZATION_FORBIDDEN` | Principal lacks plaintext execution permission. | Grant `env.materialize` or use a different principal. |
| `ENVIRONMENT_CONTEXT_STALE` | Saved Environment no longer belongs to the linked project/workspace. | Run `nrz context use` again. |
| `ENV_CONFIG_OVERRIDE_UNSUPPORTED` | Legacy model cannot store different values for the same key per Environment. | Use one legacy value/scope or wait for the Environment-first config model. |
