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
`UNRELEASED` describe changes in this branch awaiting publication.

For a Product with several Services, pass `--service <UUID>` to `nrz env`
or select the Service once with `nrz context use`. A single Service is selected
automatically. Use `--all` to set or delete its default and `--environment`
to set or delete an override. Deleting the default preserves existing overrides.

## Workspace access

Run `nrz login` to choose a workspace and approve a key in the browser.
Choose one policy per login, either in the browser or with a flag.

```bash
nrz login --full
nrz login --preset read-only --expires-in 3600
nrz login --preset deploy
nrz login --role "Release managers" --role "Reviewers" --allow env.read
nrz login --allow dns.read,dns.records.write --name "Zone editor"
```

Repeat `--role` to combine roles by ID or exact name. Include extra actions
with `--allow`. Review the combined actions in the browser and deselect any
you do not want. Use `--preset` or `--full` on its own.

Full access follows your account for actions available to keys. A preset,
role or list sets a ceiling at consent. Later role edits never widen this
ceiling. Losing account access suspends the corresponding action until
access returns. Revoke a key in the console to invalidate it permanently.
Keys default to no expiry. `--expires-in` takes positive seconds.
Use `--token` alone to import an existing key.

Use the catalog to find identifiers, available actions and current grants.
Checks and previews do not execute the action. Your current key always limits
the result. Pass `--key-id` to intersect it with another key of your own.
This also works with `access request`.

Use `--environment-id` for a service in a specific environment,
`--branch-id` for a provider branch
of a Kaiki database, or `--deployment-id` for a deployment in a project.
For `--actor-id cloud-builder`, include both `--deployment-id` and
`--execution-id` to check a specific assignment. The reason `assignment`
indicates that the execution lacks a matching current assignment.
For `approvals.decide`, pass `--approval-id <UUID>` to `check` or `explain`
to inspect a specific request. Use `access plan` to see conditions that
apply to an increase in rights (`access.expand`).

```bash
nrz domains address-changes --json
nrz domains zones --search example.com --limit 50 --json
nrz db list --search app --limit 50 --json
nrz access catalog --json
nrz access permissions --project-id "$project" --json
nrz access check --actor-id "$actor" --kind zone --target-id "$zone" --action dns.read
nrz access explain --actor-id "$actor" --kind zone --target-id "$zone" --action dns.read --key-id "$key"
nrz access validate - < access.kdl
nrz access plan access.kdl --json
# Review the changes, requirements and digest. Generate a fresh UUID per operation.
request_id=$(uuidgen)
nrz access apply access.kdl --digest "$digest" --request-id "$request_id"
nrz access request --actor-id "$actor" --kind zone --target-id "$zone" --action dns.read --key-id "$key"
nrz access approvals --json
# If nextCursor is present, use it for the next page.
nrz access approvals --cursor "$next_cursor" --json
# Select a request ID, inspect the full request and use its top-level digest.
nrz access approvals "$request_id" --json
nrz access approve "$request_id" --digest "$reviewed_digest"
# To withdraw a request instead, use nrz access cancel "$request_id" --digest "$reviewed_digest".
```

`nrz access approvals` returns up to 50 summaries in `approvals` per call.
Use `nextCursor` as returned and stop when it is absent. Each summary shows
the actor, command, status, timestamps and whether you have voted. When
available, `initiatorId` identifies the initiator and `activeUntil` shows
the end of temporary access. Open `nrz access approvals <ID>` separately
to inspect the command, conditions, consequences and any policy plan before
deciding. The request ID and `--cursor` are mutually exclusive.

By default, approval covers one reviewed command. Before approving a rule
with `valid-for`, check its full scope. For 5 minutes to 168 hours from the
reviewer's decision, the actor may repeat that action with any parameters on
every target selected by the rule. An `all` selector includes future targets.
The actor can use any active session or key, subject to current permissions
and each key's limits. Other conditions keep their own deadlines.
Use `nrz access cancel` to end an active grant or withdraw a pending request.

To combine reusable groups, resources, roles, and rules with individual
members, targets, actions, and conditions, put them in the same assignment.
Use names or IDs available from `nrz access catalog`. This example grants
the union of the listed actions on all three sets of zones.

```kdl
group "Editors" { member "alice" }
group "Support" { member "bob" }
resources "Production" { zones "example.com" }
resources "Sandbox" { zones "example.net" }
role "Reader" { allow "dns.read" }
role "Editor" { allow "dns.records.write" }
rule "Review" { approval "dns.records.write" { by "reviewer"; valid-for "30m" } }

access 1 {
    member "carol"
    group "Editors" "Support"
    resources "Production" "Sandbox"
    zones "example.org"
    role "Reader" "Editor"
    allow "dns.verify"
    rule "Review"
}
```

### SQL and credentials

`nrz db create` returns an operation receipt. Polling with `--wait` needs
`kaiki.operations.read`. Request connection details separately with
`nrz db connection DATABASE_UUID` and treat the result as a secret.
For the primary role, grant `kaiki.credentials.read` and the corresponding
database or branch read action. For an additional role, grant
`kaiki.users.read` and `kaiki.users.reveal` on the selected branch. The
additional role can have its own approval policy.

```bash
nrz db connection "$db" --branch-id "$branch_id" --user-id "$user"
nrz db branches connection --database "$db" --branch-id "$branch_id" --user-id "$user"
```

Use `--branch-id` for the provider's exact identifier, including opaque
values such as `br-live`. Both connection forms and `db branches delete`
skip the branch list with this option. Looking up a name requires
`kaiki.branches.read` and any approval for that action.

Some branches share the primary password. Reading it or connecting a new
service with it requires `kaiki.credentials.read` on the whole database
and approvals covering every branch that uses this password. A key limited
to a branch cannot read it. Look for `mainBranchFamilyCredential: true`
in `db info` and `familyCredential: true` on affected `db branches` items,
`db targets` rows, connection responses and roles in the access catalog.
Review `family-credential` in plans and approval requests.

Use `nrz db targets "$db" --project-id "$project"` to find the binding.
A row with `canListUsers: true` permits a separate role lookup on that
branch. Listing roles may require approval. It returns no passwords.

```bash
nrz db users "$db" --branch-id "$branch"
```

Append `--user-id "$user"` to the suggested `nrz db config` command to select
an additional role. The service may belong to a different project in the
same workspace environment. Grant `services.configure` on the service's
project and `kaiki.roles.grant` on the database. The service receives
`kaiki.roles.use` for that role. The binding itself grants no access to
people or agents. Use `--primary-role` to switch back. Omitting both options
preserves the selected role on an existing binding.

`nrz db query` and `nrz db schema` send SQL to Kaiki. A key with only
`kaiki.sql.execute` can use a known database UUID and branch without
listing resources or receiving a password:

```bash
nrz db query --database "$db" --branch main 'SELECT 1'
nrz db schema "$db" --branch-id "$branch"
```

The server resolves branch names before approval. Use `--branch-id` for
an exact provider ID, especially when it is not a UUID. The SQL API has
a 30-second execution deadline and returns up to 1,000 rows within 1 MiB.
Check `rowCount` against `rows.length`. A schema too large for one response
fails explicitly. The CLI waits for a required approval before execution.
It never automatically repeats a query after a network or execution error.

### Kaiki branch sharing

A new connection grants access to the service. People and agents of the
consumer project can inherit their project's database actions on the selected
branch separately. Existing links keep their inheritance until revoked
or transferred. Moving a database with its consumer to a new workspace
preserves the service connection and disables people and agent inheritance. In `nrz access catalog --json`, find the entry in `sharing` by
`databaseId`, `branchId`, `projectId` and `environmentId`. Review its `enabled`
flag. To change it, use the **link ID** as a KDL argument in the same plan and
apply workflow:

```kdl
access 1 { sharing "LINK_ID" "enable" }
```

To revoke inheritance replace `"enable"` with `"disable"`. This leaves the
service binding intact. The plan's `sharing` rows identify the branch and
show the proposed state. Enabling also covers future project members who
obtain the matching actions, including SQL and branch-specific credentials. Review
`changes` for effects on current subjects, including their other grants.
Use `nrz access explain --kind database --target-id DB_ID --branch-id BRANCH_ID --actor-id ACTOR --action kaiki.credentials.read`
to inspect a specific decision. For `access check`, `access explain` and
`access request`, omitting `--branch-id` selects the main branch when
checking passwords, user reads, SQL, settings, statistics or restore.
A temporary request shows the resolved branch in its consequences.
The approved window still applies to the selected action across all
resources covered by the rule.

In `nrz db info --json`, use `permissions` for the database and
`mainBranchPermissions` for its main branch. Each item returned by
`nrz db branches --json` has its own `permissions`. A permitted action
can still require approval.

Consumer inheritance excludes PostgreSQL user management. For a database
operator, limit a key to the exact branch and the needed actions, e.g.
`kaiki.users.read` and `kaiki.users.rotate`. Approval of rotation leaves
the key's scope unchanged. Reading the database or updating a user's
settings requires separate permissions.

### Reading a plan

For `access validate` and `access plan`, compare `previousFragments` with
`patch` by fragment type and ID. This snapshot includes visible fragments
being replaced or removed, even for an unused role with no effective access
changes. A cached catalog may be older than the plan. In approval requests
use `policy.previous` for the prior fragments and assignments.

Each row in `changes` describes one actor or an entire set of actors with
the same access changes, sources and approval conditions. When `actorSet`
is present, use the zero-based index `actorSets[actorSet]` for the full list.
The first ID also appears in `actorId`. Count it once. Otherwise use only
`actorId`. Each actor in the row is affected on every selected target.
For example, `actorSets: [["anna", "sam"]]` with `actorSet: 0` and two
selected projects represents four actor–project pairs. The same rules
apply to `policy.plan` in an approval request.

In `changes`, `targetId: "*"` covers current and future resources of that
kind. Check the separate rows for exceptions. A change with `targetSet`
references a zero-based index into the plan's `targetSets` array. Use the
selected set minus `exceptTargets` for that row. Without `targetSet`, use
`targetId` directly.

For a Kaiki change with `branchSet`, use `targetSets[targetSet]` for database
IDs and `targetSets[branchSet]` for branch IDs. Pair them by position before
dropping pairs whose database appears in `exceptTargets`. The row's `targetId`
and `branchId` give the first remaining pair. For example, `[db1, db2, db3]`
and `[z, a, b]` with `db1` excluded select `db2/a` and `db3/b`.

In a plan or approval, `branchId: "*"` covers the remaining and future
Kaiki branches in each selected database. Exclude branches listed separately
for the same actor and database.

A UUID in `deploymentId` selects one deployment. In a plan or approval,
`deploymentId: "*"` covers the remaining and future deployments in each
selected project. Exclude deployments listed separately for the same actor
and project. To check one deployment with `--deployment-id`, pass its UUID.

Each `conditionIds` entry indexes the plan's `conditions`
array and describes the resulting policy. When `previousConditionIds` is
present, it indexes the same array for the policy before the change.
Compare both lists to see which confirmations are being added or removed.
The `sources` in `check` and `explain` show only matching groups, resource
sets, roles, rules and direct entries. A consumer project can contribute
through branch sharing. In a plan, `sourceIds` indexes the shared `sources`
array. A missing `previousSourceIds` means the same paths applied before.
A source's `selector` indexes `selectors`. For the target you are reviewing,
follow the selector's `inline` and each `resources[].targets` path independently.
Each path is either `"all"` or a zero-based index into `targetSets`. Keep every
matching path within that change, excluding `exceptTargets`. For example, if
two sets overlap on a project, both paths apply unless the row excludes it.

A plan condition can encode `scope.targets` as `{"sets":[1,2]}`. Read those
target sets in order and keep the first occurrence of each ID. This is the
approval's full scope, including targets reviewed in separate rows. Checks
and explanations return the resolved scope. Human output lists the indexed
sets and selectors once per plan, followed by source and change references.
JSON output preserves the server's document, including the shared dictionaries.
A hidden result can omit paths and reviewer details.

`canDelegate` and `canRemoveApproval` indicate independent delegation and
removal of your own approval requirements. The corresponding
`canDelegateWithApproval` and `canRemoveApprovalWithApproval` identify
actions requiring a decision. A plan separates `delegable` from
`delegableWithApproval` under the proposed policy without temporary grants.
`check` and `explain` include active approvals for the selected credential.

A preview’s `approvals` list includes requirements covered by existing grants.
`activeUntil` shows when that coverage expires. In an approval request,
`policy.plan` preserves this preview. The CLI counts outstanding requirements
using the request’s own `approvals` and `approvedBy`. When reviewer details
are hidden, rely on the request status.
Each approval may have its own `activeUntil`. Check the deadline for the
required action.

In `keyLimits`, each key lists its enabled state and actions excluded by
its scope. Rows marked `onEnable: true` describe potential access after reactivation.
The disabled person or agent has no current access, including permissions
listed under `effective` on these rows.
A result marked `hidden: true`, patch marked `patchHidden: true` or approval scope marked `redacted: true`
omits details outside your visibility. In a visible policy review,
`policy.plan` contains the exact proposed changes and `policy.previous`
contains the affected definitions before the change. For delegated sessions
`initiatorId` identifies the administrator who initiated the request.

For a project, `nrz access permissions --project-id UUID` lists the signed-in
credential’s granted actions in `permissions` and currently available actions
in `availablePermissions`. To inspect a missing approval, run
`nrz access explain --kind project --target-id UUID --actor-id ACTOR --action ACTION`.
The CLI uses API keys, so its catalog omits key records. When inspecting a
session catalog, `personal: true` marks a personal credential. An agent with
`enrollmentPending: true` is waiting for enrollment.

A pending application only records the request. Once approved, repeat the
same apply command including the file, digest and UUID. Review a new plan
if access has changed. For other commands returning `APPROVAL_REQUIRED`,
use `details.requestId` and `details.digest` to locate the request. After
approval repeat the original command with `--access-request-id UUID`
or `NRZ_ACCESS_REQUEST_ID` set for that invocation. In multi-step commands,
the request ID selects the specific HTTP operation awaiting approval.
For local deployments, Edge Rules, function test invocations and multi-step
environment, domain, database and rollback commands, keep the command
running. It waits for each protected
step and retries that step with the original input. JSON progress on stderr
includes `details.requestId`, `details.digest` and, after admission, the
separate `details.buildDeadline`. Approval does not extend the build deadline.
Stopping the CLI discards any unpublished in-memory state.

Local `deploy` accepts a manual retry only for project settings, context
resolution or admission in the same project. After admission, keep the
command running. A status or publication approval cannot start a second
deployment. Admission covers the selected target, branch and revision.
The CLI checks the Git branch and commit again after waiting. Without Git,
retrying the same admission restores its synthetic revision. Neither
revision freezes uncommitted files or build output. Publication checks
its own manifest and may require another approval. A retry of the same
`rollback` activation restores its generated idempotency key.

Keep the original inputs across retries. If approval interrupted `db create`,
`db branches create`, `deploy-set` or KV store or branch creation (including
forks), repeating that step with `--access-request-id` restores the generated
UUIDs. Repeat all explicit IDs and keys unchanged. For `deploy-set`, keep the
same working directory and credential so the CLI can read the original selection.

For an unknown result after submission, reuse the printed
`--idempotency-key` for Kaiki or `deploy-set`. If approval interrupted
`db create --wait` after admission, resume with `db operation` and the
operation ID. With `db operation --wait`, a manual approval applies to the
first read. Each subsequent poll may require a new decision unless an
active grant covers it.

One-time `deploy-set` approval covers the resolved Git revisions, environment,
selected services and any cancellations shown during review. The CLI
checks every local branch and commit before admission. Start a new
request to deploy changed revisions. After admission the same key retrieves
the receipt even if the checkout changed. If the first response was lost,
keep the local command receipt and retry with `--idempotency-key`. Include
the executed admission's `--access-request-id` if available. When the
checkout changed after an uncertain submission, this retry only looks
up the receipt. A missing receipt or failed lookup stops the retry. If
approval is still pending, restore the original checkout before retrying.

Recovery saves the operation, deployment and service IDs. Live status
requires a separate `deployments.read` check. Resume an approved status
or runner-context read with its own `--access-request-id` and the original
`--idempotency-key`. The CLI checks each local Git branch and commit
again before building.
For a KV retry without an approval ID, pass the printed `--id` and,
when present, `--main-branch-id`. JSON errors include these values
as `details.id` and `details.mainBranchId`.

An approval normally applies to one command. Inside an `approval` block,
`ttl "12h"` sets the time for the decision. Optional `valid-for "30m"` lets
the same actor repeat the approved action within that rule's scope for
30 minutes, across sessions and keys. Choose a duration from 5 minutes
to 168 hours. Each key still enforces its own limits. A change to the
rule or revocation of the grant invalidates the corresponding access.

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

All copy commands except `show` and policy inspection require `forks.manage`.
Planning also requires `env.read`. Creating a copy or setting its Git policy
requires `env.copy`, `env.write`, `env.materialize` and `deployments.write`.
Creating a new CUSTOM environment also requires `environments.create`.
Selecting an existing workspace environment requires `projects.read` and
`environments.write` on the participating project.
Manual approvals cover the reviewed release, service bindings and configuration.
A Git policy authorizes future copies of the current parent composition.
Forking a database requires `kaiki.branches.create` and `kaiki.roles.grant`
on the database or its owning project. Copying SQL bindings also requires
`services.configure` on the project, including when setting a Git policy.
Responses with `hidden: true` omit
inaccessible details. An empty list in such a response can be incomplete.
Updates require `deployments.write`, `env.materialize` and, for an existing
deployment, `deployments.read`. Usage requires `billing.read`.

After creation, use `fork show` to read progress and the resolved resource IDs.
A database fork copies SQL binding settings without transferring grants.
When `operation.state` is `PREPARING` and `failureStage` is `SERVICE_ACCESS`,
`operation.pendingServiceAccess` lists visible grants missing on the target.
The target bindings can change after creation. Always use the current list
from `fork show`. Source bindings only describe the original settings.

For each entry, use its `serviceId` and exact `roleId` together with
`operation.targetEnvironmentId`. Confirm the role on
`targetDatabaseEnvironmentId` with `nrz access catalog`. A response with
`hidden: true` may omit entries or individual role IDs. If `roleId` is
missing, ask an administrator to verify the target role before granting
access. Review the KDL with `nrz access plan access.kdl`
and apply the reviewed digest as described above.

```kdl
access 1 {
  service "SERVICE_ID"
  environment "TARGET_ENVIRONMENT_ID"
  database-roles "ROLE_ID"
  allow "kaiki.roles.use"
}
```

Use `fork update` to change Services while keeping the copy's test data. To release
a tested Service, preview its exact source composition with `nrz publish`, then
repeat the selection with a UUIDv7 `--idempotency-key`. Git and CLI releases use
the selected artifact unchanged with the target runtime configuration. If the target Service
changed, pass the exact replacement from the response through `--confirmations`.
`fork delete` starts cleanup. Check `fork show` for the outcome and `fork usage`
for measured charges.

Use `fork policy <source-id> set` to authorize PR copies and `disable` to turn them off.
Saving or updating a policy also requires `deployments.read` to publish
the tested version on a Git push.
Approval binds the repository and connection. Future copies use the current parent composition.
When `hidden: true` is present, lists can omit individual databases. Supply a complete
policy document for `set`, since it replaces all previous decisions.
When `policy SOURCE_ID show` reports `reapprovalRequired: true`, review
the SQL bindings and current approval requirements, then save the complete
policy again.

With `approvalWindowRequired: true`, the account that saved the policy needs
temporary approval for one or more Git fork actions. Check the rules on the
project and each selected database. For each required action, request access
as that account and review the scope and duration before approving.

```bash
nrz access request --actor-id "$actor" --kind project --target-id "$project" --action "$project_action"
nrz access request --actor-id "$actor" --kind database --target-id "$db" --action "$database_action"
```

With `hidden: true`, entries in `runs` may omit the Git
`pullRequest` and `headSha`. Obtain the full policy before saving if the
output is partial.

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
If a protected Preview requires temporary access, keep the command running
while it waits for the separate decisions on `preview.tokens.issue` and
`preview.tokens.revoke`. The verification step requests a 15-minute credential
and asks to revoke it even if the application returns an error. If revocation
fails, use the displayed secret ID with `nrz preview revoke`.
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
After a lost response check the Environment state before retrying. A new
invocation starts a new command unless you resume the same pending approval
with `--access-request-id`. That retry preserves the original activation key.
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
