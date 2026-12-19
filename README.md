# GitLab for Wormation

Version 3.0.1 provides seven nodes in the **GitLab** palette group:

| Node | Kind | Use it for |
| --- | --- | --- |
| GitLab Issues | `gitlab.issues` | Issues, comments, links and time tracking |
| GitLab Merge Requests | `gitlab.merge_requests` | Reviews, approvals, discussions, diffs and merging |
| GitLab Projects & Groups | `gitlab.project` | Projects, groups, members, users, labels, milestones and boards |
| GitLab Repository | `gitlab.repository` | Files, branches, commits, statuses, tags and releases |
| GitLab CI/CD | `gitlab.cicd` | Pipelines, tests, jobs, environments, deployments and schedules |
| GitLab Custom Request | `gitlab.api` | Custom REST calls and global search |
| GitLab Binary Download | `gitlab.download` | Raw files, repository ZIPs and job artifacts |

Use protocol 0.3 servers and workers supporting plugin credentials with service
paths, `paged-reads`, `http-body-10m`, `binary-download` and `download-envelope`.
Review grants when upgrading; older pinned flows stay on their version.
Verify the release SHA-256 and signature according to your installation policy.

## Connect

1. Approve the exact instance host and the **GitLab connection** credential type.
   This grants access across all seven nodes. Approve
   `binary-download` separately for GitLab Binary Download. GitLab Custom Request can call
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

When upgrading from v2, move issue and merge request operations from **GitLab**
to **GitLab Issues** and **GitLab Merge Requests** respectively. Move project,
group and user operations from **GitLab API** to **GitLab Projects & Groups**.
Select the operation explicitly when replacing a node that used a v2 default.
The project field appears only for operations on an existing project.

`issues` and `pullRequests` (merge requests) default to one page per
input. Supply ordered query pairs such as `page` and `per_page`. Read
`{{ $json.body[0].iid }}` and use `{{ $json.headers['x-next-page'] }}` for
the next page when present. Outputs contain `status`, `headers` and `body`.

`createIssue` posts one JSON payload per item, e.g. `{"title":"Fix the build"}`
or `{{ $json.data }}`. The default payload is `{}`. Nonempty structured
fields override matching JSON keys. Use the JSON field for additional
options or to clear a value explicitly. Automatic retries are disabled on
all seven nodes. Check GitLab before retrying an uncertain write; retries
can create duplicates. Use an explicit error branch for retrying reads.

### Examples

Select the operation in the editor. These examples show stored configuration
without the credential. Supply the connection separately. The [operation
catalog](src/catalog.rs) lists all IDs, HTTP methods and route parameters.
It uses SDK 0.3.0's `forms` feature for the operation selector and ordered
query parameters. The `guest-v3` feature selects the execution protocol.

| Task | Configuration |
| --- | --- |
| Comment on a merge request | `{"operation":"createMergeRequestNote","project":"team/app","mergeRequestIid":"{{ $json.iid }}","comment":"Reviewed by CI"}` |
| Review code | `{"operation":"mergeRequestDiffs","project":"team/app","mergeRequestIid":"7","output":"items"}` |
| Read a repository file | `{"operation":"getFile","project":"42","filePath":"config/app.json","query":[{"name":"ref","value":"main"}]}` |
| Start a pipeline | `{"operation":"createPipeline","project":"42","ref":"main","variables":"[{\"key\":\"STAGE\",\"value\":\"demo\"}]"}` |
| List projects in a group | `{"operation":"groupProjects","group":"org/team","pages":"5","output":"items"}` |
| Custom API call | `{"operation":"request","method":"GET","path":"/projects/42/statistics"}` |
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

- List operations accept `pages` from `"1"` to `"10"`. The node follows
  numeric `x-next-page` values only. Use `per_page` in `query` to change
  page size. Multiple pages combine into one array with `pagesFetched` and
  the last page's headers. Keyset links require manual pagination.
- `output` defaults to `response`. `body` emits an object directly and
  wraps arrays and scalar values in `{"body": ...}`. `items` emits a row
  for each array element, preserving its source input. Empty lists emit
  no rows in this mode.
- Full responses include `rateLimit` when GitLab provides numeric headers.
  `getFile` adds `text` for Base64-encoded UTF-8 files. `jobTrace` returns
  text in `body`. Treat logs, files and variables as sensitive workflow data.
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
and installed calls. Use `--bundle PATH --export-smoke smoke.json` for a CI
candidate. Add `--migration` with the matching core replacement catalog;
`--marketplace` fetches a published release from GitHub.

Releases use the [Wormation release action](https://github.com/wormation/plugin-release-action) on version tags matching the package manifest.
