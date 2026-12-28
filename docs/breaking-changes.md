# Breaking Changes and Migration Guide

This document is the canonical, machine-readable migration guide for breaking
`nrz-cli` changes. `CHANGELOG.md` remains the release history; this file explains
required user actions. Sections marked `UNRELEASED` describe implemented but
unpublished behavior. Specify exact `from` and `to` versions before release.

## 0.65.0 — Device login and workspace access
To migrate from `0.64.0` to `0.65.0`, run `nrz upgrade` and update scripts that consume workspace or database responses.

Device login now requests a key without an expiration unless you specify
`--expires-in SECONDS` or choose a lifetime in the browser. Existing keys
retain their expiration. A successful JSON response reports `expires_in: null`
for a permanent key. Read the initial `awaiting_authorization` challenge from
the structured auth progress frame on stderr under `details`. Stdout contains
only the terminal JSON result.

The workspace API replaces `role` with `owner`. Use that flag only for
ownership. For action checks, run `nrz access permissions --project-id ID`
or `nrz access explain` for one action and target. A key can narrow what
the actor may do. `nrz login --full` follows the actor's current access
for actions available to keys. A preset, named roles or explicit actions
set a ceiling when consent is granted.

If a command returns `APPROVAL_REQUIRED`, inspect the request with
`nrz access approvals ID`. After approval, repeat the same command with
`--access-request-id ID`. For `nrz access apply`, reuse the original
`--request-id` and reviewed digest. See the [README](../README.md) for
commands that wait for approval and for resuming multi-step work.

When requesting a key or editing a policy, select deploy hook actions
independently. `deployments.hooks.read` lists metadata and
`deployments.hooks.create` returns the new hook's metadata.
Only grant `deployments.hooks.reveal` to actors who should receive the secret
URL and be able to trigger builds. Use `deployments.hooks.revoke` to retire a
hook. For example, check URL access before granting it with
`nrz access explain --kind project --target-id PROJECT_ID --actor-id ACTOR_ID --action deployments.hooks.reveal`.

Project and service responses hide repository URLs without `git.sources.read`.
In `nrz fork --product-id ID policy SOURCE_ID show --json`, hidden policy
fields are `null`. These can include `gitUrl`, `repositoryKey`, `actorUserId`,
`approvedSecretIds` and `databases`. Keep hidden lists distinct from empty
arrays when reviewing a policy.

The `previewProtected` field in `nrz deploy --json` is null when
`projects.read` or its required approval is missing. Treat this as unknown.
For `nrz deploy --verify`, a protected URL can require additional project
access to determine its protection policy.

## 0.65.0 — Database access and network permissions

Creation and replay return the same kind of receipt. Fetch credentials
separately with `nrz db connection DATABASE_UUID`. Grant `kaiki.operations.read`
for polling and `--wait`. Check `operationsAvailable` in list and detail results.
A new service connection no longer extends the consumer project's access to
people and agents by default. Existing links retain that inheritance.
Use the `sharing` entry from `nrz access catalog` to enable or revoke it for
one branch without changing the service connection. When both projects move
to another workspace, re-enable inheritance there if needed.

Copying SQL binding settings in Product forks requires `services.configure`.
The service grants do not transfer.
If `fork show` reports `PREPARING` with `SERVICE_ACCESS`, use the current
`operation.pendingServiceAccess` entries to grant `kaiki.roles.use` in the new
Product environment. Verify any hidden roles before granting access.
For a Git fork policy with `reapprovalRequired: true`, review SQL bindings
and approval requirements before saving the complete policy again.
Saving a Git fork policy now also requires `deployments.read`.
For `approvalWindowRequired: true`, request the necessary temporary approvals
with `nrz access request` as the account that saved the policy.

`kaiki.credentials.read` now covers the primary role. For an additional
role, use `--user-id` with `kaiki.users.read` and `kaiki.users.reveal`.
Primary passwords shared across branches require database-wide access,
including the relevant approvals, for disclosure or a new connection.
Existing service bindings keep their role. Use `db config --user-id` for a
separate role on that branch, including across projects in the same workspace
environment. The operator needs `services.configure` on the consuming project
and `kaiki.roles.grant` on the database. In `db targets`, `canListUsers: true`
marks branches where `db users DATABASE --branch-id BRANCH` can request
the role list. Approval may be required.

`nrz db query` and `nrz db schema` now execute through the SQL API with
`kaiki.sql.execute`. The CLI no longer downloads credentials for these
commands. Pass exact non-UUID branch IDs with `--branch-id`. The `--branch`
flag accepts names and UUIDs. The server limits execution to 30 seconds
and returns up to 1,000 rows within 1 MiB. Check `rowCount` for truncation.
Large schemas fail explicitly. Use narrower SQL queries to inspect them.

`nrz endpoints list --json` returns `permissions` in place of `canManage`.
Check the relevant `projects.network.*` action for each change. Publishing
and unpublishing, establishing and revoking exports, and establishing and
revoking imports have separate actions.

## 0.65.0 — KV attachments

`nrz kv-v2 attachments set` returns an attachment receipt. Read the
current state with `nrz kv-v2 attachments get` to obtain `canRead`,
`canWrite`, `canDelete` and `canDetach`. Availability describes the
connection. Each data or detach action still needs its own permission
and any required approvals.

## 0.65.0 — Resource lists

`nrz db list` returns the first 100 visible databases by default.
Pass `--limit` to choose between 1 and 200 rows. To fetch the following
page, repeat the command with the same filters and `--cursor` set to the
`next` field of the JSON result. Stop when `next` is null. The same rules
apply to `nrz domains zones`. Never reuse a cursor across workspaces.

## 0.65.0 — Service settings

In `nrz services list --json`, use the `permissions` array in place of
`canManage`. Creation uses `services.create`, removal uses `services.delete`,
and adding a source uses `sources.create`. For `nrz services update`, send
only the settings you intend to change. Setting `--name` requires
`services.update`. Any of `--source-id`, `--source-ref` or `--root-directory`
requires `projects.source.write`. When changing both the name and the source,
the platform checks both permissions in a single request.

## 0.62.0 — Managed PostgreSQL commands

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

## 0.62.0 — Product fork plans with SQL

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
