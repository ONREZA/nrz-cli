# Network diagnostics and private previews

Run `nrz doctor --network --json` in a linked project. To select a specific
receiver, add `--project-id <uuid> --node edge-spb-azusa`. Outside a project,
the CLI can still check API connectivity and the HTTPS entry of a named node.
Local DNS can fail while a configured proxy resolves the destination itself.

The project check requires read access and permission to deploy. It asks for a
60-second challenge bound to one CLI key and the project's eligible receiver.
No files are sent and no deployment is created. The result includes elapsed
times and the selected route. Check each outcome in the JSON document.

| Field | What was tested |
| --- | --- |
| `apiDns`, `api` | Local DNS and an HTTP response from the API origin |
| `proxy` | Presence of an HTTPS proxy setting. The per-route flag accounts for NO_PROXY. |
| `admission` | Availability of a diagnostic challenge |
| `relayDns`, `relayHttps` | DNS and HTTPS ping to the assigned relay |
| `direct` | Authenticated challenge using direct UDP only |
| `relay` | Same challenge using secure WebSocket only, if offered |
| `auto` | Automatic path selection with the publisher's socket settings |

A timeout on the direct route can have several causes. If relay succeeds,
retry the deployment normally. For support, send the operation ID from the
source summary and the doctor output. Never send tokens, invitation strings,
proxy settings, private preview URLs or raw network traces.

A connected relay WebSocket only confirms the first hop. If the receiver
still does not answer the QUIC handshake, the publisher can renew its UDP
mapping while keeping the same operation and identity. Retries stay within
the original admission window. HTTPS proxies must preserve the API response
`Date` header so the CLI can calculate that window independently of the
workstation clock.

During longer uploads, the human output shows the attempt, current route and
encoded bytes written to QUIC. This includes Bao proofs and retries. Only
the publication receipt or authenticated readback confirms publication.

## Runtime logs

Use a key scoped to `logs.read` on your project. For a key scoped to a
single deployment, include both `--project-id` and `--deployment-id`.
No project listing or deployment status permission is required.
Build logs and metrics have independent permissions, `logs.build.read`
and `metrics.read`.

If `logs.read` requires approval, a single-use decision covers one query.
For continuous output, request a timed window before using `--follow`.
A retry with `--access-request-id` presents that decision on the initial
query only.

`nrz logs --follow --limit 50` prints the requested tail, then reads subsequent
pages with the same project, deployment and search filters. Each page requires
current access. The CLI retries temporary failures and honors Retry-After.
Use Ctrl+C to stop. In JSON mode, Ctrl+C emits a single object containing
the last `--limit` entries. Polling overlaps up to five seconds to capture
late arrivals with event IDs. Older delayed entries may be missed. For an
incident investigation, also query the retained history.

## Private HTTP previews

- `nrz dev --share` starts a read-only preview of the local app for one
  authorized collaborator. The host needs Linux and access to the project.
  Use a development or preview environment with a single local HTTP process.
  Send the invitation privately. It contains temporary credentials and local
  network addresses. Stop the dev session to revoke the preview.
- The viewer runs `nrz connect` and supplies the invitation on stdin, or uses
  `--invitation-file <path>`. Open the exact displayed loopback URL. Its
  random path is private. Both users need access to the environment and
  direct UDP connectivity. The session expires after 15 minutes.
- For a private service in a test deployment, follow the
  [opt-in HTTP adapter instructions](../examples/private-http/README.md).
  The workspace owner uses `nrz connect private` with the declared target
  and an existing protected preview secret. The adapter uses the service's
  explicit network permissions.

Both viewers support passive GET and HEAD responses up to 4 MiB. Scripts,
SPA navigation, HMR, writes and arbitrary forwarding are unavailable. Use
relative links that stay under the session URL prefix.
