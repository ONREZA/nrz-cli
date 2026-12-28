---
name: nrz-cli-env-db-kv
description: Use when users manage ONREZA environment variables, managed PostgreSQL operations, or local KV data through nrz commands.
---

# nrz CLI Env, DB, and KV

## When to use
- Managing platform variables without local plaintext copies
- Running SQL against managed PostgreSQL from the local CLI
- Managing local KV data during development

## Environment variables
```bash
# select the Service and Environment for this checkout
nrz context use <environment> --service <service_uuid>

# inspect metadata (secret plaintext is never returned)
nrz env list --environment <environment> --project-id <project_id>

# write one plain or secret value
nrz env set PUBLIC_URL --value https://example.com --plain --environment <environment> --project-id <project_id>
printf %s "$API_TOKEN" | nrz env set API_TOKEN --stdin --secret --environment <environment> --project-id <project_id>
# remove the override in this Environment, or remove the Service default
nrz env delete OLD_KEY --environment <environment> --yes --project-id <project_id>
nrz env delete OLD_KEY --all --yes --project-id <project_id>

# validate or execute with an ephemeral materialized snapshot
nrz env validate --environment <environment> --project-id <project_id>
nrz env exec --environment <environment> --project-id <project_id> -- <command>
```

## Database

Use `kaiki.sql.execute` for queries and schema introspection. Prefer a known
database UUID with `--database` for a key without list permission. Pass the
branch name with `--branch` or an exact provider ID with `--branch-id`.
Treat `db connection` output as a secret. Never obtain a connection URI just
to execute `db query`. The server returns at most 1,000 rows and 1 MiB.
After an ambiguous network failure, verify the result before resubmitting SQL.

Check `familyCredential` on a branch or binding target, or
`mainBranchFamilyCredential` in database details. A shared primary password
requires `kaiki.credentials.read` at database scope and approval for every
affected branch before disclosure or a new service connection.
Use `db connection --user-id <uuid>` with `kaiki.users.read` and
`kaiki.users.reveal` for an additional role. In the database owner's project
`db config --user-id <uuid>` selects this role for a service. Omit the
role flag to keep an existing assignment or use `--primary-role` to reset it.

```bash
nrz db info
nrz db query "SELECT 1;" --project-id <project_id>
nrz db schema --project-id <project_id>
nrz db branches --project-id <project_id>
```

## KV operations
```bash
nrz kv set feature_flag enabled --ttl 3600 --env development
nrz kv get feature_flag --env development
nrz kv list --prefix feature_ --limit 100 --env preview
nrz kv delete feature_flag --env preview
```

## Safety checklist
- Confirm local vs remote target before destructive actions.
- Never copy secret values into argv or dotenv files; use `--stdin` or `--from-file`.
- Use `--force` only when command is explicitly approved.
- Prefer `--json` in automation for reliable parsing.
