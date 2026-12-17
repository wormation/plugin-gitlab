# GitLab for Wormation

`gitlab.project` lists issues, creates issues and lists merge requests.
Upgrade all Wormation servers and workers to a release **newer than v0.32.0**
with `gitlab-api` support and activate protocol 0.3 before installation.
Verify the release SHA-256 and signature according to your installation policy.

## Connect

1. Approve the exact instance host (`gitlab.com` by default), HTTP credential
   access and the `gitlab-api` operation for the installed kind. For private
   addresses the installation administrator must also allow the destination
   network for your tenant.
2. Set a fixed HTTPS instance URL such as `https://gitlab.com` or
   `https://git.example.org/team`, without `/api/v4`. Bind a GitLab API
   credential (`gitlabApi`) with that exact base and a token authorized for
   the project. Use `read_api` for reads or `api` for creation. The worker
   injects `PRIVATE-TOKEN`. Compatible HTTP credentials such as HTTP Bearer
   must match the origin. Marketplace registration grants no workflow access.
3. Import `smoke.json`, bind the GitLab credential and provide an item like
   `{"project":"group/subgroup/repo"}`. Use a raw path or numeric ID such as
   `"42"`. The plugin encodes the project as one path segment.

## Operations and migration

`issues` (default) and `pullRequests` (merge requests) return one page per
input. Supply ordered query pairs such as `page` and `per_page`. Read
`{{ $json.body[0].iid }}` and use `{{ $json.headers['x-next-page'] }}` for
the next page when present. Outputs contain `status`, `headers` and `body`.

`createIssue` posts one JSON payload per item, e.g. `{"title":"Fix the build"}`
or `{{ $json.data }}`. The default payload is `{}`. Check GitLab before
retrying an uncertain write; retries can create duplicates.

Review the draft replacement for `integration.gitlab` against the verified
package pin. Check the project, instance, credential, query and JSON before
applying and publishing separately. Keep HTTP endpoints, batches over 1,024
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
