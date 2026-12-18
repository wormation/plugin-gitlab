"""Replay the native HTTP adapter and installed guest against isolated transport."""

import argparse
import hashlib
import json
import sys
from pathlib import Path

ORIGIN = "https://gitlab.com"
TOKEN = "fixture-gitlab-sentinel"
NATIVE = "integration.gitlab"
ITEM = {"project": "team/sub/project", "page": 2, "data": {"title": "Café & Co"}}
LIST = {
    "project": "{{ $json.project }}",
    "query": [
        {"name": "page", "value": "{{ $json.page }}"},
        {"name": "per_page", "value": "1"},
        {"name": "labels", "value": "a+b"},
        {"name": "labels", "value": "c"},
    ],
}
CREATE = {"operation": "createIssue", "project": "42", "body": "{{ $json.data }}"}
MERGES = dict(LIST, operation="pullRequests")
BODY = [{"iid": 7, "title": "Issue"}]


def downstream(api, call, node, credential):
    flow = call("FlowService/CreateFlow", name="GitLab downstream")["flow"]
    (start,) = flow["nodes"]
    output = {
        "keepOnlySet": True,
        "assignments": [
            {"name": "issue", "value": "{{ $json.body[0].iid }}"},
            {"name": "cursor", "value": "{{ $json.headers['x-next-page'] }}"},
        ],
    }
    flow.update(
        nodes=[
            start,
            {
                "id": "read",
                "type": node,
                "configJson": json.dumps(dict(LIST, credential=credential)),
            },
            {"id": "out", "type": "core.set", "configJson": json.dumps(output)},
        ],
        edges=[{"from": start["id"], "to": "read"}, {"from": "read", "to": "out"}],
    )
    run = call(
        "RunService/StartRun",
        flowId=flow["id"],
        draft=flow,
        inputJson=json.dumps([ITEM]),
    )["runId"]
    call("RunService/WatchRun", runId=run)
    result = call(
        "RunService/GetNodeData", runId=run, nodeId="out", side="DATA_SIDE_OUTPUT"
    )
    assert json.loads(result["itemsJson"]) == [{"issue": 7, "cursor": "3"}], result.get(
        "error"
    )


def check(api, args):
    calls = []
    mode = "list"

    def respond(method, path, headers, raw):
        calls.append((method, path, headers.get("Content-Type"), raw))
        assert headers["x-fixture-origin"] == ORIGIN
        if mode == "bearer":
            assert headers["Authorization"] == "Bearer " + TOKEN and not headers.get(
                "PRIVATE-TOKEN"
            )
        else:
            assert headers["PRIVATE-TOKEN"] == TOKEN and not headers.get(
                "Authorization"
            )
        if mode in ["denied", "rate"]:
            return (403 if mode == "denied" else 429), {"error": TOKEN}
        if mode == "invalid":
            return 200, b"not-json"
        if mode in ["boundary", "oversize"]:
            return 200, json.dumps(BODY).encode().ljust(
                10 * 1024 * 1024 + int(mode == "oversize")
            )
        if mode == "empty":
            return 204, b""
        if mode == "echo":
            return 200, {"token": TOKEN}, {"X-Echo": TOKEN}
        if mode == "pages":
            if "page=2" in path:
                return 200, [{"iid": 8}]
            return 200, BODY, {"X-Next-Page": "2"}
        if mode == "extended":
            return 200, {"id": 42}
        if method == "POST":
            return 201, BODY[0]
        if "merge_requests" in path:
            return (
                200,
                [{"iid": 9, "source_branch": "feature/test"}],
                {"X-Next-Page": "3"},
            )
        return 200, BODY, {"X-Next-Page": "3"}

    def account(call, origin=ORIGIN, generic=False):
        kind = "httpBearer" if generic else "gitlabApi"
        fields = {"origin": origin} if generic else {"baseUrl": origin}
        return call(
            "CredentialService/CreateCredential",
            name=kind + " " + origin,
            type=kind,
            fields=dict(fields, token=TOKEN),
        )["credential"]["id"]

    if args.migration:
        with api.tenant(respond) as call:
            rows = api.native_resume(
                call, NATIVE, dict(LIST, credential=account(call)), [ITEM]
            )
            assert rows[0]["body"] == BODY
    with api.tenant(respond) as call:
        plugin = api.install(
            call, args.bundle, "wormation/plugin-gitlab" if args.marketplace else None
        )
        kinds = {
            name: next(k for k in plugin["kinds"] if f".gitlab.{name}@" in k)
            for name in ("project", "repository", "api", "cicd", "download")
        }
        kind = kinds["project"]
        activation = {
            "package": "gitlab",
            "version": plugin["version"],
            "installation": plugin["installation"],
            "enabled": True,
            "hosts": ["gitlab.com"],
            "operations": [
                {"kind": k, "operation": "gitlab-api", "approved": True}
                for k in kinds.values()
            ]
            + [
                {
                    "kind": kinds["download"],
                    "operation": "binary-download",
                    "approved": True,
                }
            ],
            "allowCredential": True,
            "acknowledgeUnsigned": True,
        }
        call("PluginService/SetPluginActivation", **activation)
        smoke = {
            "format": 1,
            "variables": {},
            "flows": [
                {
                    "key": "71f57285-8e61-4d7f-9f31-05d6159a895a",
                    "name": "GitLab · list issues",
                    "credentials": [
                        {"type": "gitlabApi", "name": "GitLab smoke account"}
                    ],
                    "settings": {"tags": ["node-smoke-test"]},
                    "definition": {
                        "edges": [{"from": "start", "to": "read"}],
                        "nodes": [
                            {
                                "id": "start",
                                "type": "trigger.start",
                                "position": {"x": 0, "y": 0},
                                "config": {},
                            },
                            {
                                "id": "read",
                                "type": kind,
                                "position": {"x": 270, "y": 0},
                                "config": {
                                    "operation": "issues",
                                    "credential": "rustmation:credential:0",
                                    "project": "{{ $json.project }}",
                                    "query": [{"name": "per_page", "value": "1"}],
                                },
                            },
                        ],
                    },
                }
            ],
        }
        if args.marketplace:
            assert json.loads(Path("smoke.json").read_text()) == smoke
        (flow_id,) = call("VersionService/ImportBundle", bundleJson=json.dumps(smoke))[
            "flowIds"
        ]
        credential = account(call)
        wrong = account(call, "https://other.invalid")
        bearer = account(call, generic=True)
        nested = account(call, ORIGIN + "/team")
        print(kind, hashlib.sha256(args.bundle.read_bytes()).hexdigest(), flush=True)
        for mode, config, count, ok in [
            ("list", LIST, 1, True),
            ("bearer", LIST, 1, True),
            ("numeric", dict(LIST, project="42"), 1, True),
            ("merge", MERGES, 1, True),
            ("instance", dict(LIST, baseUrl=ORIGIN + "/team/"), 1, True),
            ("wrong-root", dict(LIST, baseUrl=ORIGIN + "/other"), 0, False),
            ("segments", dict(LIST, project="a%2Fb ?#"), 1, True),
            ("create", CREATE, 1, True),
            ("default", {"operation": "createIssue", "project": "42"}, 1, True),
            ("embedded", dict(CREATE, body='{"title":"{{ $json.project }}"}'), 1, True),
            ("missing", dict(LIST, project=""), 0, False),
            ("dot", dict(LIST, project=".."), 0, False),
            ("malformed", dict(CREATE, body="{"), 0, False),
            ("invalid", LIST, 1, False),
            ("denied", LIST, 1, False),
            ("rate", LIST, 1, False),
            ("empty", LIST, 1, True),
            ("wrong", LIST, 0, False),
            ("echo", LIST, 1, True),
            ("boundary", LIST, 1, True),
            ("oversize", LIST, 1, False),
            ("batch", LIST, 16, True),
        ]:
            pair = []
            selected = {
                "bearer": bearer,
                "wrong": wrong,
                "instance": nested,
                "wrong-root": nested,
            }.get(mode, credential)
            for node in [NATIVE, kind]:
                calls.clear()
                result = api.run(
                    call,
                    node,
                    dict(config, credential=selected),
                    [ITEM] * (16 if mode == "batch" else 1),
                )
                assert TOKEN not in json.dumps(result)
                assert len(calls) == count and result["status"] == (
                    "succeeded" if ok else "failed"
                ), (
                    mode,
                    node,
                    len(calls),
                    result.get("error"),
                )
                rows = json.loads(result.get("itemsJson") or "[]")
                for row in rows:
                    row["headers"].pop("date", None)
                pair.append((calls.copy(), rows))
            assert pair[0] == pair[1], mode
            if mode == "create":
                assert json.loads(calls[0][3]) == ITEM["data"]
            if mode == "list":
                assert (
                    calls[0][1]
                    == "/api/v4/projects/team%2Fsub%2Fproject/issues?page=2&per_page=1&labels=a%2Bb&labels=c"
                )
            if mode == "merge":
                assert (
                    "/merge_requests?" in calls[0][1]
                    and rows[0]["body"][0]["source_branch"] == "feature/test"
                )
            print(mode, count, "requests per implementation", flush=True)
        for node in [NATIVE, kind]:
            downstream(api, call, node, credential)
        mode = "extended"
        for name, config, method, path, payload in [
            (
                "project",
                {"operation": "closeIssue", "project": "42", "issueIid": "7"},
                "PUT",
                "projects/42/issues/7",
                {"state_event": "close"},
            ),
            (
                "project",
                {
                    "operation": "createMergeRequestNote",
                    "project": "42",
                    "mergeRequestIid": "9",
                    "comment": "{{ $json.data.title }}",
                },
                "POST",
                "projects/42/merge_requests/9/notes",
                {"body": ITEM["data"]["title"]},
            ),
            (
                "repository",
                {"operation": "getBranch", "project": "42", "branch": "foo/bar"},
                "GET",
                "projects/42/repository/branches/foo%2Fbar",
                None,
            ),
            (
                "cicd",
                {
                    "operation": "createPipeline",
                    "project": "42",
                    "ref": "main",
                    "variables": '[{"key":"STAGE","value":"demo"}]',
                },
                "POST",
                "projects/42/pipeline",
                {"ref": "main", "variables": [{"key": "STAGE", "value": "demo"}]},
            ),
            (
                "api",
                {
                    "operation": "request",
                    "method": "PATCH",
                    "path": "/projects/42",
                    "body": '{"name":"test"}',
                },
                "PATCH",
                "projects/42",
                {"name": "test"},
            ),
            (
                "download",
                {"operation": "downloadArtifacts", "project": "42", "jobId": "123"},
                "GET",
                "projects/42/jobs/123/artifacts",
                None,
            ),
        ]:
            calls.clear()
            result = api.run(
                call, kinds[name], dict(config, credential=credential), [ITEM]
            )
            assert result["status"] == "succeeded", (name, result.get("error"))
            assert len(calls) == 1 and calls[0][:2] == (method, "/api/v4/" + path), (
                calls
            )
            if payload is not None:
                assert json.loads(calls[0][3]) == payload, calls
            if name == "download":
                assert json.loads(result["itemsJson"])[0]["binary"]["id"]
        mode = "pages"
        calls.clear()
        result = api.run(
            call,
            kind,
            {"project": "42", "pages": "2", "output": "items", "credential": credential},
            [ITEM],
        )
        assert result["status"] == "succeeded", result.get("error")
        assert len(calls) == 2 and json.loads(result["itemsJson"]) == BODY + [
            {"iid": 8}
        ]
        mode = "list"
        calls.clear()
        for change in [
            {"allowCredential": False},
            {"operations": []},
            {"hosts": ["other.invalid"]},
        ]:

            def withdraw(change=change):
                call("PluginService/SetPluginActivation", **dict(activation, **change))

            result = api.resume_snapshot(
                call,
                kind,
                dict(CREATE, credential=credential),
                [ITEM],
                before_resume=withdraw,
            )
            assert (
                result["status"] == "failed"
                and not calls
                and TOKEN not in json.dumps(result)
            )
            call("PluginService/SetPluginActivation", **activation)
        call(
            "PluginService/SaveMarketplaceInstance",
            instance={
                "name": "GitLab",
                "provider": "gitlab",
                "baseUrl": ORIGIN,
                "credentialId": credential,
                "enabled": True,
            },
        )
        if args.migration:

            def snapshot():
                return call.sql(
                    "SELECT md5(row_to_json(c)::text) FROM credentials c WHERE type='gitlabApi' ORDER BY id; SELECT md5(row_to_json(i)::text) FROM plugin_marketplace_instances i ORDER BY id"
                )

            before = snapshot()
            for selected, base, replacement in [
                (credential, ORIGIN, bearer),
                (wrong, ORIGIN, wrong),
                (credential, "https://other.invalid", credential),
            ]:
                flow = call("FlowService/CreateFlow", name="GitLab blocker")["flow"]
                (start,) = flow["nodes"]
                flow.update(
                    nodes=[
                        start,
                        {
                            "id": "step",
                            "type": NATIVE,
                            "configJson": json.dumps(
                                dict(LIST, credential=selected, baseUrl=base)
                            ),
                        },
                    ],
                    edges=[{"from": start["id"], "to": "step"}],
                )
                saved = call(
                    "FlowService/SaveFlow",
                    flow=flow,
                    expectedDraftVersion=flow["draftVersion"],
                )["flow"]
                preview = call(
                    "FlowService/ReviewPluginReplacement",
                    flowId=saved["id"],
                    nodeId="step",
                    draftVersion=saved["draftVersion"],
                    credentialId=replacement,
                )
                assert preview["blockers"] and not preview.get("review")
            for config, selected in [
                (LIST, credential),
                (CREATE, bearer),
                (dict(MERGES, baseUrl=ORIGIN + "/team"), nested),
            ]:
                api.migration(
                    call, [(NATIVE, selected), (kind, selected)], config, activation
                )
            assert not calls
            assert before == snapshot()
        data = json.loads(args.bundle.read_bytes())
        manifest = data["manifest"]
        major, minor, patch = manifest["version"].split(".")
        manifest["version"] = f"{major}.{minor}.{int(patch) + 1}"
        manifest.pop("signature", None)
        before = call("FlowService/GetFlow", id=flow_id)["flow"]
        second = call(
            "PluginService/UploadPlugin",
            manifestJson=json.dumps(manifest),
            component=data["component"],
        )["plugin"]
        enabled = call(
            "PluginService/SetPluginActivation",
            **dict(
                activation,
                version=second["version"],
                installation=second["installation"],
                operations=[],
            ),
        )["plugin"]
        assert not any(op.get("approved") for op in enabled.get("operations", []))
        after = call("FlowService/GetFlow", id=flow_id)["flow"]
        assert (
            before["nodes"] == after["nodes"]
            and before["draftVersion"] == after["draftVersion"]
        )
        assert all(n["type"] not in second["kinds"] for n in after["nodes"])
        other = call("TeamService/CreateTenant", name="Second", slug="second")[
            "tenantId"
        ]
        call("TeamService/SwitchTenant", tenantId=other)
        assert not call("PluginService/ListPlugins").get("plugins")
        try:
            api.run(call, kind, dict(CREATE, credential=credential), [ITEM])
        except RuntimeError as err:
            assert TOKEN not in str(err)
        else:
            raise AssertionError("foreign GitLab node unexpectedly admitted")
        assert not calls
        if args.export_smoke:
            args.export_smoke.write_text(
                json.dumps(smoke, ensure_ascii=False, indent=2) + "\n"
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument(
        "--bundle", type=Path, default=Path("target/gitlab.wormation-plugin")
    )
    parser.add_argument("--export-smoke", type=Path)
    parser.add_argument("--migration", action="store_true")
    parser.add_argument("--marketplace", action="store_true")
    args = parser.parse_args()
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration

    check(integration, args)
