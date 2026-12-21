# GitLab for Wormation

Version 5.0.0 provides two nodes in the **GitLab** palette group:

- **GitLab** (`gitlab.api`): choose a connection, then search **Resource**
  and **Operation**. The six resources cover 140 REST operations. Changing
  the resource clears an incompatible operation and keeps the connection.
- **GitLab Binary Download** (`gitlab.download`): download raw files, repository
  ZIPs, job artifact archives or individual artifacts. Wormation requires a
  separate node because binary transfers cannot run in batches, while paging
  and 10 MiB REST responses require batching.

Use Wormation 0.53+ with protocol 0.3 enabled. The packer, server and workers
must support `dependent-choices`, plugin credentials with service paths,
`paged-reads`, `http-body-10m`, `binary-download` and `download-envelope`.
Review grants when upgrading; older pinned flows stay on their version.
Verify the release SHA-256 and signature according to your installation policy.

## Connect

1. Approve the exact instance host and the **GitLab connection** credential type.
   This grants access across both nodes. Approve
   `binary-download` separately for GitLab Binary Download. Custom Request can call
   any REST endpoint allowed by the token, including administrative writes.
   Use a narrowly scoped account. For private
   addresses the installation administrator must also allow the destination
   network for your tenant.
2. Create a **GitLab connection**. Enter the **GitLab base URL** (for example
   `https://gitlab.com` or `https://git.example.org/team`) without `/api/v4`.
   Enter the access token without a prefix. Use `read_api` for reads or `api`
   for writes. The worker sends the token as `Authorization: Bearer`.
3. Import `smoke.json`, bind the GitLab credential and provide an item like
   `{"project":"group/subgroup/repo"}`. Use a raw path or numeric ID such as
   `"42"`. The plugin encodes the project as one path segment. For installations
   under a subpath, use numeric project IDs. Wormation's service path checks
   reject encoded slashes, including those in group/project paths, branch
   names and nested file paths sent as a single segment.

## Operations and migration

### Upgrading from v4

Install and activate v5 alongside the old package. Keep the old version and
its grants enabled for pinned workflows, queued runs and rollback. In a draft,
replace each REST node with **GitLab**, select the connection again and choose
the resource below. Keep the existing operation ID and settings. If the old
node used an implicit operation, explicitly select the old default.

| Previous kind | Resource | Stored `resource` | Previous default `operation` |
| --- | --- | --- | --- |
| `gitlab.issues` | Issues | `issues` | `issues` |
| `gitlab.merge_requests` | Merge Requests | `merge_requests` | `pullRequests` |
| `gitlab.project` | Projects & Groups | `project` | `projects` |
| `gitlab.repository` | Repository | `repository` | `tree` |
| `gitlab.cicd` | CI/CD | `cicd` | `pipelines` |
| `gitlab.api` | Custom Request & Search | `api` | `request` |

**Custom Request migration:** `gitlab.api` keeps its kind, but its default
operation changes in v5. When upgrading a v4 custom request, explicitly set
`"resource":"api","operation":"request"` and retain the method, path and query.
For global search, set `"resource":"api","operation":"search"`.

New GitLab nodes default to **Issues → List issues**. Resource and operation
are fixed selectors. The host rejects invalid pairs on save and the plugin
checks them before sending requests. Binary Download keeps its existing kind
and operation IDs; it has no resource selector.

Review the project, payload and query before enabling **Confirm this GitLab
write** (`"confirm":true`). Changing operation clears confirmation in the
editor. For custom non-GET requests, select the matching **Confirm custom
request method** instead (for example `"method":"PATCH","confirmMethod":"PATCH"`).
Confirmation is part of the saved configuration and applies to every input.
Check downstream mappings with read-only calls before publishing.

### Upgrading from v3

Since v4, REST operations default to **Data (one item per
record)**. GitLab Binary Download still returns a `binary` reference with
`status` and `headers`.

1. Follow the v4 migration table above to move the draft to v5.
2. If `output` was omitted, v5 uses `data`. A saved `response`, `body` or `items` selection stays in
   effect. To switch it, choose **Output → Data (one item per record)** or set
   `"output":"data"`. Choose **Full response** (`response`) to keep the v3
   envelope when upgrading a draft with no explicit selection.
3. Change `{{ $json.body.id }}` to `{{ $json.id }}` for a single record.
   For a list, `{{ $json.iid }}` now reads **each** issue, where
   `{{ $json.body[0].iid }}` read only the first. Two issues can trigger two
   downstream writes; `[]` skips the next node. Keep the full response or
   filter the rows first if a write should happen only once.
4. Save and reopen the draft. Check the selection, expressions and counts with
   read-only calls before approving publication. To roll back, restore and
   republish the previous pinned revision without replaying writes.

### Older versions

When upgrading from v2, use the **Issues** or **Merge Requests** resource
for the old **GitLab** node. Move project, group and user operations from
**GitLab API** to **Projects & Groups**.
Select the operation explicitly when replacing a node that used a v2 default.
The project field appears only for operations on an existing project.

`issues` and `pullRequests` (merge requests) default to one page per
input. Supply ordered query pairs such as `page` and `per_page`.

`createIssue` posts one JSON payload per item, e.g. `{"title":"Fix the build"}`
or `{{ $json.data }}`. The default payload is `{}`. Nonempty structured
fields override matching JSON keys. Use the JSON field for additional
options or to clear a value explicitly. Automatic retries are disabled on
both nodes. Check GitLab before retrying an uncertain write; retries
can create duplicates. Use an explicit error branch for retrying reads.

### Examples

Select the operation in the editor. These examples show stored configuration
without the credential. Supply the connection separately. The [operation
catalog](src/catalog.rs) lists all IDs, HTTP methods and route parameters.
It uses SDK 0.4.0's `forms` feature for the dependent selectors and ordered
query parameters. The `guest-v3` feature selects the execution protocol.

| Task | Configuration |
| --- | --- |
| Comment on a merge request | `{"resource":"merge_requests","operation":"createMergeRequestNote","confirm":true,"project":"team/app","mergeRequestIid":"{{ $json.iid }}","comment":"Reviewed by CI"}` |
| Review code | `{"resource":"merge_requests","operation":"mergeRequestDiffs","project":"team/app","mergeRequestIid":"7","output":"data"}` |
| Read a repository file | `{"resource":"repository","operation":"getFile","project":"42","filePath":"config/app.json","query":[{"name":"ref","value":"main"}]}` |
| Start a pipeline | `{"resource":"cicd","operation":"createPipeline","confirm":true,"project":"42","ref":"main","variables":"[{\"key\":\"STAGE\",\"value\":\"demo\"}]"}` |
| List projects in a group | `{"resource":"project","operation":"groupProjects","group":"org/team","pages":"5"}` |
| Custom API call | `{"resource":"api","operation":"request","method":"GET","path":"/projects/42/statistics"}` |
| Download job artifacts | `{"operation":"downloadArtifacts","project":"42","jobId":"123"}` |

Use project-local IIDs for issues and merge requests. Supply `expectedSha`
when merging or approving a specific revision. Repository paths, branch
names and group paths are raw strings; the node encodes them. For custom
requests, use an unescaped slash-prefixed path relative to `/api/v4` and
numeric project IDs. Put filters in `query`. Absolute URLs, encoded paths,
dot segments, fragments and inline queries are rejected. Consult the
[GitLab REST API](https://docs.gitlab.com/api/rest/) for payload keys,
required parameters, permissions, version and subscription restrictions.

### Responses and limits

- `data` passes objects through unchanged, including fields named `body`,
  `status` and `headers`. It splits a top-level list once in input, page and
  record order, preserving duplicates and input origins. Scalars and
  non-object list elements use `value`: `[2,null,[3]]` yields `{"value":2}`,
  `{"value":null}` and `{"value":[3]}`. A top-level JSON `null` or empty JSON
  response yields `{}`. `jobTrace` returns `{"value":"..."}` even for empty
  text. Data output is limited to 100,000 items and 16 MiB of serialized JSON
  across all inputs and batch windows. Exceeding either limit fails the node.
- `response` returns one `{status, headers, body}` per successful input,
  even for `[]`. It includes `rateLimit` for numeric rate headers, decoded
  `text` for Base64 UTF-8 files from `getFile`, and trace text in `body` for
  `jobTrace`. Treat logs, files and variables as sensitive workflow data.
- List operations accept `pages` from `"1"` to `"10"`. Use `per_page` in
  `query` to change page size. Each page's numeric `x-next-page` controls
  continuation. With `pages` above one, `response` combines the lists and
  reports `pagesFetched` with the **first** page's status, headers and rate
  limits (v3 used the last page). For manual paging, request one page and
  read `{{ $json.headers['x-next-page'] }}`. Keyset links require manual paging.
- `body` emits objects directly and wraps arrays, scalars and null in
  `{"body": ...}`. `items` splits top-level lists, emits objects directly
  and wraps other values in `{"body": ...}`. Empty lists emit no rows in
  `items` or `data`.
- REST calls have a 10 MiB limit per input across pages, 1,024 inputs and
  up to 1,024 HTTP requests per execution, subject to host time and output
  limits. GitLab Binary Download accepts up to 16 inputs and requests up to 64 MiB
  per file. The worker returns a `binary` reference. Redirects to external
  object storage are not followed.

When moving from `integration.gitlab` or a plugin version using `gitlabApi`
or HTTP Bearer, create a **GitLab connection** for each installation and select
it on the upgraded nodes. Existing node `baseUrl` values are ignored. Check
the connection, project, query and JSON before publishing. Keep HTTP endpoints, batches over 1,024
items and bodies over 10 MiB native. To roll back, discard the draft or
restore and republish the native revision. Keep pinned dependencies for
pending runs. Migration leaves Marketplace settings and credentials intact.

## Verification

With the Rust `wasm32-unknown-unknown` target, `wasm-tools` and a compatible
debug server and loopback worker (built via `crates/plugin-host/fixtures/mock_worker.py`
in the core checkout), run:

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
sh build.sh
../../wormation/target/debug/wormation-server plugin pack --manifest manifest.toml --component plugin.wasm --output target/gitlab.wormation-plugin
python3 -B parity.py --wormation ../../wormation
```

The fixture uses disposable PostgreSQL and loopback transport for native
and installed calls. It checks legacy full responses against native requests,
reopens saved drafts and verifies direct `{{ $json.iid }}` mappings and counts.
Use `--bundle PATH --export-smoke smoke.json` for a CI candidate. Add
`--previous PATH` with a v3 or v4 bundle to exercise upgrade and rollback with
read-only calls. Use `--migration` only with a matching core replacement catalog;
`--marketplace` fetches a published release from GitHub.

Releases use the [Wormation release action](https://github.com/wormation/plugin-release-action) on version tags matching the package manifest.
