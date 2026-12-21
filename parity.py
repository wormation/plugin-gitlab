"""Replay the native HTTP adapter and installed guest against isolated transport."""

import argparse
import base64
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


def downstream(call, node, credential, mode=None, *, flow=None, expected=None):
    """Save, reopen and run the actual mapping used by the next node."""
    if flow is None:
        flow = call("FlowService/CreateFlow", name="GitLab downstream")["flow"]
    start = next(n for n in flow["nodes"] if n["type"] == "trigger.start")
    config = dict(LIST, credential=credential)
    if ".gitlab.api@" in node:
        config.update(resource="issues", operation="issues")
    if mode is not None:
        config["output"] = mode
    assignments = [{"name": "issue", "value": "{{ $json.iid }}"}]
    if expected is None:
        expected = [{"issue": 7, "cursor": "3"}]
        assignments = [
            {"name": "issue", "value": "{{ $json.body[0].iid }}"},
            {"name": "cursor", "value": "{{ $json.headers['x-next-page'] }}"},
        ]
    output = {
        "keepOnlySet": True,
        "assignments": assignments,
    }
    draft = dict(
        flow,
        nodes=[
            start,
            {
                "id": "read",
                "type": node,
                "configJson": json.dumps(config),
            },
            {"id": "out", "type": "core.set", "configJson": json.dumps(output)},
        ],
        edges=[{"from": start["id"], "to": "read"}, {"from": "read", "to": "out"}],
    )
    saved = call(
        "FlowService/SaveFlow", flow=draft, expectedDraftVersion=flow["draftVersion"]
    )["flow"]
    flow = call("FlowService/GetFlow", id=saved["id"])["flow"]
    read = next(n for n in flow["nodes"] if n["id"] == "read")
    assert read["type"] == node and json.loads(read["configJson"]) == config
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
    assert result["status"] == ("succeeded" if expected else "skipped"), result
    assert json.loads(result["itemsJson"]) == expected, result.get("error")
    return flow


def upgrade_and_restore(
    api, call, previous, activation, kind, credential, account, calls
):
    old = api.install(call, previous)
    assert old["version"].startswith(("3.", "4."))
    old_kind = next(k for k in old["kinds"] if ".gitlab.issues@" in k)
    recipe = old["credentialRequests"][0]["id"]
    call(
        "PluginService/SetPluginActivation",
        **dict(
            activation,
            version=old["version"],
            installation=old["installation"],
            operations=[],
            approvedTypes=[recipe],
        ),
    )
    old_credential = account(call, kind=recipe)
    if old["version"].startswith("4."):
        # v4 gitlab.api defaulted to a custom request. v5 needs an explicit pair.
        old_api = next(k for k in old["kinds"] if ".gitlab.api@" in k)
        custom = {"path": "/projects/42/statistics"}
        for node, config in [
            (old_api, dict(custom, credential=old_credential)),
            (
                kind,
                dict(
                    custom, credential=credential, resource="api", operation="request"
                ),
            ),
        ]:
            result = api.run(call, node, config, [ITEM])
            assert result["status"] == "succeeded", result.get("error")
        assert [c[:2] for c in calls] == [("GET", "/api/v4/projects/42/statistics")] * 2
        calls.clear()
    original = downstream(call, old_kind, old_credential, "response")
    flow_id, version = original["id"], original["draftVersion"]

    def publish(draft, previous):
        return call(
            "VersionService/PublishFlow",
            flowId=flow_id,
            expectedDraftVersion=draft,
            expectedPublishedVersion=previous,
        )["flow"]

    published = publish(version, original.get("publishedVersion", "0"))
    retained = downstream(call, kind, credential, "response", flow=published)
    changed = downstream(
        call, kind, credential, "data", flow=retained, expected=[{"issue": 7}]
    )
    assert changed["publishedVersion"] == version
    publish(changed["draftVersion"], version)
    restored = call(
        "VersionService/RestoreVersion",
        flowId=flow_id,
        version=version,
        expectedDraftVersion=changed["draftVersion"],
    )["flow"]
    assert restored["nodes"] == original["nodes"]
    publish(restored["draftVersion"], changed["draftVersion"])
    print(f"v{old['version']} → v5 saved response → data → rollback passed", flush=True)


def check(api, args):
    calls = []
    mode = "list"

    def respond(method, path, headers, raw):
        calls.append((method, path, headers.get("Content-Type"), raw))
        assert headers["x-fixture-origin"] == ORIGIN
        if plugin_call or mode == "bearer":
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
        if mode == "no_rows":
            return 200, []
        if mode == "mixed":
            return 200, [BODY[0], 2, None, [3], 2]
        if mode == "two":
            return 200, BODY + [{"iid": 8}]
        if mode == "windows":
            if len(calls) == 1:
                return 200, []
            if len(calls) == 16:
                return 200, [{"iid": 16}, {"iid": 17}]
            return 200, [{"iid": len(calls)}]
        if mode == "trace":
            return 200, b"job log\n"
        if mode == "item_limit":
            # Each window alone fits. The last response exceeds the total by one.
            if len(calls) == 16:
                return 200, b"[" + b"0," * 99_999 + b"0]"
            return 200, BODY if len(calls) == 1 else []
        if mode == "byte_limit":
            return 200, b"x" * (1024 * 1024)
        if mode == "echo":
            return 200, {"token": TOKEN}, {"X-Echo": TOKEN}
        if mode == "pages":
            if "page=2" in path:
                return 200, [{"iid": 8}]
            return 200, BODY, {"X-Next-Page": "2", "RateLimit-Remaining": "9"}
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

    plugin_call = False

    def account(call, origin=ORIGIN, kind="gitlabApi"):
        fields = {"baseUrl": origin} if kind == "gitlabApi" else {"origin": origin}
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
            for name in ("api", "download")
        }
        assert set(kinds.values()) == set(plugin["kinds"])
        kind = kinds["api"]
        data = json.loads(args.bundle.read_bytes())
        digest = hashlib.sha256(base64.b64decode(data["component"])).hexdigest()
        assert all(k.endswith(f"@{plugin['version']}:{digest}") for k in kinds.values())
        (request,) = plugin["credentialRequests"]
        recipe = request["id"]
        activation = {
            "package": "gitlab",
            "version": plugin["version"],
            "installation": plugin["installation"],
            "enabled": True,
            "hosts": ["gitlab.com"],
            "operations": [
                {
                    "kind": kinds["download"],
                    "operation": "binary-download",
                    "approved": True,
                }
            ],
            "approvedTypes": [recipe],
            "acknowledgeUnsigned": True,
        }
        call("PluginService/SetPluginActivation", **activation)
        palette = call("FlowService/ListNodeTypes")["types"]
        assert {n["type"] for n in palette if n.get("category") == "GitLab"} == set(
            kinds.values()
        )
        listed = next(n for n in palette if n["type"] == kind)
        fields = json.loads(listed["configSchemaJson"])["fields"]
        resource, operation = [f for f in fields if f["name"] != "credential"][:2]
        assert resource["name"] == "resource" and len(resource["options"]) == 6
        assert operation["name"] == "operation" and operation["dependsOn"] == "resource"
        assert operation["searchable"] and len(operation["options"]) == 140
        smoke = {
            "format": 1,
            "variables": {},
            "flows": [
                {
                    "key": "71f57285-8e61-4d7f-9f31-05d6159a895a",
                    "name": "GitLab · list issues",
                    "credentials": [{"type": recipe, "name": "GitLab smoke account"}],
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
                                    "resource": "issues",
                                    "operation": "issues",
                                    "output": "data",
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
        native = account(call)
        credential = account(call, kind=recipe)
        wrong = account(call, "https://other.invalid")
        bearer = account(call, kind="httpBearer")
        nested = account(call, ORIGIN + "/team")
        connection = account(call, ORIGIN + "/team", recipe)
        print(kind, hashlib.sha256(args.bundle.read_bytes()).hexdigest(), flush=True)
        invalid = call("FlowService/CreateFlow", name="Invalid GitLab pair")["flow"]
        (start,) = invalid["nodes"]
        invalid["nodes"].append(
            {
                "id": "step",
                "type": kind,
                "configJson": json.dumps(
                    dict(MERGES, resource="issues", credential=credential)
                ),
            }
        )
        invalid["edges"] = [{"from": start["id"], "to": "step"}]
        try:
            call(
                "FlowService/SaveFlow",
                flow=invalid,
                expectedDraftVersion=invalid["draftVersion"],
            )
        except RuntimeError as err:
            assert "operation" in str(err) and "resource" in str(err), err
        else:
            raise AssertionError("saved an invalid resource/operation pair")
        assert not calls
        for mode, config, count, ok in [
            ("list", LIST, 1, True),
            ("bearer", LIST, 1, True),
            ("numeric", dict(LIST, project="42"), 1, True),
            ("merge", MERGES, 1, True),
            ("instance", dict(LIST, project="42"), 1, True),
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
            ("echo", LIST, 1, True),
            ("boundary", LIST, 1, True),
            ("oversize", LIST, 1, False),
            ("batch", LIST, 16, True),
        ]:
            pair = []
            selected = {"bearer": bearer, "instance": nested}.get(mode, native)
            for node, account_id in [
                (NATIVE, selected),
                (
                    kind,
                    connection if mode == "instance" else credential,
                ),
            ]:
                plugin_call = node != NATIVE
                calls.clear()
                settings = config
                if plugin_call:
                    resource = "merge_requests" if mode == "merge" else "issues"
                    settings = dict(config, resource=resource, output="response")
                    if config.get("operation") == "createIssue":
                        settings["confirm"] = True
                if mode == "instance" and not plugin_call:
                    settings = dict(config, baseUrl=ORIGIN + "/team/")
                result = api.run(
                    call,
                    node,
                    dict(settings, credential=account_id),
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
            if mode == "instance":
                assert calls[0][1].startswith("/team/api/v4/")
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
        # A saved URL from an older node must never redirect a new connection.
        plugin_call = True
        mode = "switch"
        for selected, prefix in [(connection, "/team"), (credential, "")]:
            calls.clear()
            result = api.run(
                call,
                kind,
                dict(LIST, project="42", baseUrl=ORIGIN + "/old", credential=selected),
                [ITEM],
            )
            assert result["status"] == "succeeded", result.get("error")
            assert len(calls) == 1 and calls[0][1].startswith(
                prefix + "/api/v4/projects/42/issues?"
            )
        for node, selected in [(NATIVE, native), (kind, credential)]:
            plugin_call = node == kind
            downstream(call, node, selected, "response" if plugin_call else None)
        for mode, output, expected in [
            ("two", None, [{"issue": 7}, {"issue": 8}]),
            ("two", "data", [{"issue": 7}, {"issue": 8}]),
            ("no_rows", "data", []),
        ]:
            calls.clear()
            downstream(call, kind, credential, output, expected=expected)
            assert len(calls) == 1
        print(
            "Reopened drafts: response, omitted, data ($json.iid), empty list",
            flush=True,
        )
        for mode, expected in [
            (
                "mixed",
                [BODY[0], {"value": 2}, {"value": None}, {"value": [3]}, {"value": 2}],
            ),
            ("empty", [{}]),
            ("windows", [{"iid": i} for i in range(2, 18)]),
            ("echo", None),
            ("rate", None),
            ("invalid", None),
        ]:
            calls.clear()
            count = 16 if mode == "windows" else 1
            result = api.run(
                call, kind, dict(LIST, credential=credential), [ITEM] * count
            )
            assert len(calls) == count and TOKEN not in json.dumps(result)
            if mode in ("rate", "invalid"):
                assert result["status"] == "failed"
            else:
                assert result["status"] == "succeeded", result.get("error")
                rows = json.loads(result["itemsJson"])
                if mode == "echo":
                    assert set(rows[0]) == {"token"}
                else:
                    assert rows == expected, rows
        trace = {
            "resource": "cicd",
            "operation": "jobTrace",
            "project": "42",
            "jobId": "1",
            "credential": credential,
        }
        mode = "trace"
        calls.clear()
        result = api.run(call, kind, trace, [ITEM])
        assert len(calls) == 1 and json.loads(result["itemsJson"]) == [
            {"value": "job log\n"}
        ]
        for mode, config, limit in [
            ("item_limit", dict(LIST, credential=credential), "100,000 items"),
            ("byte_limit", trace, "16 MiB"),
        ]:
            calls.clear()
            result = api.run(call, kind, config, [ITEM] * 16)
            assert len(calls) == 16 and result["status"] == "failed", (
                mode,
                len(calls),
                result.get("error"),
            )
            assert limit in result["error"], result["error"]
            print("Cross-window limit:", limit, flush=True)
        mode = "extended"
        for name, config, method, path, payload in [
            (
                "issues",
                {
                    "operation": "closeIssue",
                    "confirm": True,
                    "project": "42",
                    "issueIid": "7",
                },
                "PUT",
                "projects/42/issues/7",
                {"state_event": "close"},
            ),
            (
                "merge_requests",
                {
                    "operation": "createMergeRequestNote",
                    "confirm": True,
                    "project": "42",
                    "mergeRequestIid": "9",
                    "comment": "{{ $json.data.title }}",
                },
                "POST",
                "projects/42/merge_requests/9/notes",
                {"body": ITEM["data"]["title"]},
            ),
            ("project", {"operation": "projects"}, "GET", "projects", None),
            (
                "project",
                {"operation": "getProject", "project": "42"},
                "GET",
                "projects/42",
                None,
            ),
            (
                "project",
                {"operation": "groupMembers", "group": "7"},
                "GET",
                "groups/7/members",
                None,
            ),
            ("project", {"operation": "currentUser"}, "GET", "user", None),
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
                    "confirm": True,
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
                    "confirmMethod": "PATCH",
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
            node = kinds["download"] if name == "download" else kind
            if name != "download":
                config = dict(config, resource=name)
            result = api.run(call, node, dict(config, credential=credential), [ITEM])
            assert result["status"] == "succeeded", (name, result.get("error"))
            assert len(calls) == 1 and calls[0][:2] == (method, "/api/v4/" + path), (
                calls
            )
            if payload is not None:
                assert json.loads(calls[0][3]) == payload, calls
            if name == "download":
                (download,) = json.loads(result["itemsJson"])
                assert download["binary"]["id"] and download["status"] == 200
                assert download["headers"]["content-type"] == "application/json"
            else:
                assert json.loads(result["itemsJson"]) == [{"id": 42}]
        mode = "pages"
        combined = BODY + [{"iid": 8}]
        for output in ["data", "items", "body", "response"]:
            calls.clear()
            result = api.run(
                call,
                kind,
                {
                    "project": "42",
                    "pages": "3",
                    "output": output,
                    "credential": credential,
                },
                [ITEM],
            )
            assert result["status"] == "succeeded", result.get("error")
            assert len(calls) == 2
            rows = json.loads(result["itemsJson"])
            if output == "response":
                (row,) = rows
                assert row["headers"]["x-next-page"] == "2" and row["pagesFetched"] == 2
                assert row["rateLimit"] == {"remaining": 9} and row["body"] == combined
            else:
                assert rows == ([{"body": combined}] if output == "body" else combined)
        mode = "list"
        calls.clear()
        for change in [
            {"approvedTypes": []},
            {"hosts": ["other.invalid"]},
        ]:

            def withdraw(change=change):
                call("PluginService/SetPluginActivation", **dict(activation, **change))

            result = api.resume_snapshot(
                call,
                kind,
                dict(CREATE, confirm=True, credential=credential),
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
                "credentialId": native,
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
                (native, ORIGIN, bearer),
                (wrong, ORIGIN, wrong),
                (native, "https://other.invalid", native),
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
            for config, selected, replacement in [
                (LIST, native, credential),
                (CREATE, bearer, credential),
                (dict(MERGES, baseUrl=ORIGIN + "/team"), nested, connection),
            ]:
                api.migration(
                    call,
                    [(NATIVE, selected), (kind, replacement)],
                    config,
                    activation,
                )
            assert not calls
            assert before == snapshot()
        if args.previous:
            upgrade_and_restore(
                api, call, args.previous, activation, kind, credential, account, calls
            )
            assert len(calls) == 3 and all(c[0] == "GET" for c in calls)
            calls.clear()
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
                approvedTypes=[r["id"] for r in second["credentialRequests"]],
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
            api.run(
                call, kind, dict(CREATE, confirm=True, credential=credential), [ITEM]
            )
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
    parser.add_argument(
        "--previous",
        type=Path,
        help="Also test upgrade and rollback with a v3 or v4 bundle",
    )
    parser.add_argument("--migration", action="store_true")
    parser.add_argument("--marketplace", action="store_true")
    args = parser.parse_args()
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration

    check(integration, args)
