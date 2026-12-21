use super::*;
use std::collections::HashSet;

fn build(kind: &str, mut config: Value) -> Result<(Endpoint, host::HttpRequest), String> {
    if config.get("credential").is_none() {
        config["credential"] = json!({"url":"https://gitlab.com"});
    }
    let node = NODES.iter().find(|n| n.kind == kind).unwrap();
    let endpoint = validate(node, &config)?;
    let req = request(&endpoint, &config, |key| Ok(config[key].clone()))?;
    Ok((endpoint, req))
}

#[test]
fn every_editor_operation_builds_a_request() {
    let mut kinds = HashSet::new();
    let mut operations = HashSet::new();
    for node in NODES {
        assert!(kinds.insert(node.kind));
        let descriptor = node.descriptor();
        assert_eq!(descriptor.category, "GitLab");
        assert!(!descriptor.automatic_retry);
        assert!(descriptor.config_schema.len() < 32768);
        let schema: Value = serde_json::from_str(&descriptor.config_schema).unwrap();
        let fields = schema["fields"].as_array().unwrap();
        let output = fields.iter().find(|f| f["name"] == "output");
        assert!(fields.iter().all(|f| f["name"] != "useRawData"));
        assert!(descriptor.requires.contains(&Capability::Http));
        assert!(descriptor.requires.contains(&Capability::Expressions));
        assert_eq!(descriptor.requires.len(), 3);
        if node.download() {
            assert!(output.is_none());
            assert!(descriptor.requires.contains(&Capability::BinaryDownload));
            assert_eq!(schema["downloadEnvelope"], true);
        } else {
            assert!(descriptor.requires.contains(&Capability::Batch));
            assert_eq!(schema["httpBodyMiB"], 10);
            assert_eq!(schema["pagedReads"], true);
            let output = output.unwrap();
            assert_eq!(output["default"], "data");
            assert_eq!(output["runtimeExpression"], false);
            assert_eq!(
                output["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| o["value"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["data", "response", "body", "items"]
            );
        }
        let mut names = HashSet::new();
        for field in fields {
            assert_ne!(field["name"], "baseUrl");
            assert!(names.insert(field["name"].as_str().unwrap()));
        }
        let mut ids = HashSet::new();
        let selector = if node.download() {
            &fields[0]
        } else {
            assert_eq!(fields[0]["name"], "resource");
            assert_eq!(fields[0]["default"], "issues");
            assert_eq!(fields[0]["runtimeExpression"], false);
            assert_eq!(fields[0]["searchable"], true);
            assert_eq!(fields[0]["options"].as_array().unwrap().len(), 6);
            assert_eq!(fields[1]["dependsOn"], "resource");
            assert_eq!(fields[1]["default"], "issues");
            &fields[1]
        };
        assert_eq!(selector["name"], "operation");
        assert_eq!(selector["runtimeExpression"], false);
        assert_eq!(selector["searchable"], true);
        for option in selector["options"].as_array().unwrap() {
            let id = option["value"].as_str().unwrap();
            assert!(ids.insert(id));
            assert!(operations.insert(id.to_owned()));
            let mut cfg = json!({"operation":id,"project":"g/r","baseUrl":"https://stale.example",
                    "credential":{"origin":"https://git.example","url":"https://git.example/sub"}});
            if !node.download() {
                let [parent] = option["parents"].as_array().unwrap().as_slice() else {
                    panic!("expected exactly one resource for {id}");
                };
                cfg["resource"] = parent.clone();
            }
            for f in fields {
                if f["name"] == "confirm"
                    && f["showIf"]["operation"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(id))
                {
                    cfg["confirm"] = json!(true);
                }
                if f["required"] == true
                    && f["type"] == "string"
                    && f["name"] != "project"
                    && f["showIf"]["operation"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(id))
                {
                    let name = f["name"].as_str().unwrap();
                    cfg[name] = if name == "path" {
                        json!("/user")
                    } else {
                        json!("7")
                    };
                }
            }
            let (endpoint, req) = build(node.kind, cfg).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(req.url.starts_with("https://git.example/sub/api/v4/"));
            assert!(!req.url.contains(':') || !req.url[8..].contains(':'));
            let project_visible = fields.iter().any(|f| {
                f["name"] == "project"
                    && f["showIf"]["operation"]
                        .as_array()
                        .is_none_or(|ops| ops.contains(&json!(id)))
            });
            assert_eq!(req.url.contains("/projects/g%2Fr"), project_visible, "{id}");
            assert_eq!(req.method, endpoint.method);
            assert_eq!(
                req.body.is_some(),
                matches!(endpoint.method, "POST" | "PUT" | "PATCH")
            );
            assert!(req.headers.iter().all(|(k, _)| k == "content-type"));
        }
        assert_eq!(ids.len(), node.routes().count());
    }
    assert_eq!(kinds, HashSet::from(["gitlab.api", "gitlab.download"]));
    assert_eq!(operations.len(), 144);
}

#[test]
fn invalid_pairs_and_unconfirmed_writes_fail_before_http() {
    for config in [
        json!({"resource":"unknown", "operation":"issues"}),
        json!({"resource":null}),
        json!({"resource":"repository"}),
        json!({"resource":"issues","operation":null}),
        json!({"resource":"issues","operation":"pullRequests"}),
        json!({"resource":"merge_requests","operation":"issues"}),
        json!({"resource":"download","operation":"archive"}),
        json!({"operation":"createIssue"}),
        json!({"operation":"createIssue","confirm":"true"}),
        json!({"resource":"api","operation":"request","path":"/user","method":"POST","confirmMethod":"DELETE"}),
    ] {
        let mut cfg = config;
        cfg["project"] = json!("42");
        assert!(matches!(
            run(context(cfg, 0, 1, false), vec![]),
            Err(NodeError::Config(_))
        ));
    }
}

#[test]
fn custom_request_is_confined_to_api_root() {
    for path in [
        "https://other.invalid",
        "//other",
        "/../user",
        "/a/./b",
        "/a/%2e%2e/b",
        "/a\\b",
        "/x?y",
        "/x#y",
        "/",
    ] {
        assert!(
            build(
                "gitlab.api",
                json!({"resource":"api","operation":"request","path":path})
            )
            .is_err(),
            "{path}"
        );
    }
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        let (_, req) = build(
            "gitlab.api",
            json!({"resource":"api","operation":"request","method":method,"confirmMethod":method,"path":"/projects/42"}),
        )
        .unwrap();
        assert_eq!(req.url, "https://gitlab.com/api/v4/projects/42");
        assert_eq!(req.method, method);
    }
    assert!(
        build(
            "gitlab.api",
            json!({"resource":"api","operation":"request","method":"TRACE","path":"/user"})
        )
        .is_err()
    );
}

#[test]
fn state_changes_ignore_hidden_inputs() {
    for (id, event) in [("closeIssue", "close"), ("reopenIssue", "reopen")] {
        let (_, req) = build(
            "gitlab.api",
            json!({"operation":id,"confirm":true,"project":"42","issueIid":"7","body":"{","pages":"99"}),
        )
        .unwrap();
        assert_eq!(req.url, "https://gitlab.com/api/v4/projects/42/issues/7");
        assert_eq!(
            serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
            json!({"state_event":event})
        );
    }
    let (_,req)=build("gitlab.api",json!({"operation":"createIssue","confirm":true,"project":"42","title":"test","assignee_ids":"1, 2","body":"{\"confidential\":true}"})).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
        json!({"title":"test","assignee_ids":[1,2],"confidential":true})
    );
}

#[test]
fn pages_follow_only_numeric_cursors_and_keep_filters() {
    let (ep,req)=build("gitlab.api",json!({"project":"42","pages":"2","output":"items","query":[{"name":"labels","value":"a"},{"name":"labels","value":"b"}]})).unwrap();
    let mut n = 0;
    let reply = response::fetch(&ep, req, |r| {
        n += 1;
        if n == 2 {
            assert!(r.url.ends_with("?labels=a&labels=b&page=2"));
        }
        Ok(host::HttpResponse {
            status: 200,
            headers: vec![("X-Next-Page".into(), (n + 1).to_string())],
            body: json!([{"iid":n}]).to_string().into_bytes(),
        })
    })
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        response::Budget::default()
            .output(ep.output, reply)
            .unwrap(),
        [r#"{"iid":1}"#, r#"{"iid":2}"#]
    );
    assert!(build("gitlab.api", json!({"project":"42","pages":"11"})).is_err());
}

#[test]
fn text_files_traces_and_redacted_failures() {
    let reply = |status, body: &str| host::HttpResponse {
        status,
        headers: vec![("Retry-After".into(), "60".into())],
        body: body.as_bytes().to_vec(),
    };
    let file = response::envelope(
        reply(200, r#"{"encoding":"base64","content":"aGk="}"#),
        "getFile",
    )
    .unwrap();
    assert_eq!(file["text"], "hi");
    assert_eq!(
        response::envelope(reply(200, "log"), "jobTrace").unwrap()["body"],
        "log"
    );
    let msg = response::envelope(reply(429, "<html>secret</html>"), "issues").unwrap_err();
    assert!(msg.contains("429") && msg.contains("60s") && !msg.contains("secret"));
}

fn reply(body: &str) -> host::HttpResponse {
    host::HttpResponse {
        status: 200,
        headers: vec![],
        body: body.as_bytes().to_vec(),
    }
}

fn context(mut config: Value, offset: u32, count: usize, collect: bool) -> Context {
    config["credential"] = json!({"url":"https://gitlab.com"});
    Context {
        node_id: "step".into(),
        run_id: "fixture".into(),
        batch: Some(BatchWindow { offset, total: 16 }),
        config: config.to_string(),
        inputs: vec![PortItems {
            port: "main".into(),
            items: json!(vec![json!({}); count]).to_string(),
        }],
        resumed: false,
        collect_item_errors: collect,
    }
}

// Supply exactly the expected HTTP calls. A missing request or retry fails the test.
fn run(ctx: Context, replies: Vec<host::HttpResponse>) -> Result<Value, NodeError> {
    let cfg: Value = serde_json::from_str(&ctx.config).unwrap();
    let mut replies = replies.into_iter();
    let result = execute_window(
        "gitlab.api",
        ctx,
        |name, _| Ok(cfg[name].to_string()),
        |_| Ok(replies.next().expect("unexpected HTTP call")),
        |_| panic!("unexpected download"),
    );
    assert_eq!(replies.len(), 0);
    let NodeResult::Output(outcomes) = result? else {
        panic!("unexpected suspension")
    };
    Ok(Value::Array(
        outcomes
            .into_iter()
            .map(|outcome| match outcome {
                Outcome::Item(item) => {
                    assert_eq!(item.port, "main");
                    let origin = item.origin.unwrap();
                    assert_eq!(origin.port, "main");
                    json!([
                        origin.index,
                        serde_json::from_str::<Value>(&item.item).unwrap()
                    ])
                }
                Outcome::Failure(error) => {
                    assert_eq!(error.origin.port, "main");
                    json!([error.origin.index, error.message])
                }
            })
            .collect(),
    ))
}

#[test]
fn direct_data_and_legacy_modes() {
    let cfg = json!({"resource":"api","operation":"request","path":"/user"});
    for (body, expected) in [
        (
            r#"{"id":7,"body":"note","headers":[],"status":"open"}"#,
            json!([[0,{"id":7,"body":"note","headers":[],"status":"open"}]]),
        ),
        (
            r#"{"items":[1,2],"next":"p"}"#,
            json!([[0,{"items":[1,2],"next":"p"}]]),
        ),
        (
            r#"[{"id":1},2,null,[3],2]"#,
            json!([[0,{"id":1}],[0,{"value":2}],[0,{"value":null}],[0,{"value":[3]}],[0,{"value":2}]]),
        ),
        ("[]", json!([])),
        ("null", json!([[0, {}]])),
        ("", json!([[0, {}]])),
        ("false", json!([[0,{"value":false}]])),
        (r#""ok""#, json!([[0,{"value":"ok"}]])),
    ] {
        assert_eq!(
            run(context(cfg.clone(), 0, 1, false), vec![reply(body)]).unwrap(),
            expected
        );
    }
    let mut cfg = cfg;
    for (mode, expected) in [
        (
            "data",
            json!([[0,{"id":7}],[0,{"value":null}],[0,{"value":[3]}],[2,{}]]),
        ),
        (
            "items",
            json!([[0,{"id":7}],[0,{"body":null}],[0,{"body":[3]}],[2,{"body":null}]]),
        ),
        (
            "body",
            json!([[0,{"body":[{"id":7},null,[3]]}],[1,{"body":[]}],[2,{"body":null}]]),
        ),
        (
            "response",
            json!([[0,{"status":200,"headers":{},"body":[{"id":7},null,[3]]}],[1,{"status":200,"headers":{},"body":[]}],[2,{"status":200,"headers":{},"body":null}]]),
        ),
    ] {
        cfg["output"] = json!(mode);
        assert_eq!(
            run(
                context(cfg.clone(), 0, 3, false),
                vec![reply(r#"[{"id":7},null,[3]]"#), reply("[]"), reply("null")]
            )
            .unwrap(),
            expected
        );
    }
    for bad in [
        json!("unknown"),
        json!("{{ $json.mode }}"),
        json!(false),
        Value::Null,
    ] {
        cfg["output"] = bad;
        assert!(matches!(
            run(context(cfg.clone(), 0, 1, false), vec![]),
            Err(NodeError::Config(_))
        ));
    }
}

#[test]
fn empty_first_input_and_later_windows_retain_origins() {
    let cfg = json!({"resource":"merge_requests","project":"42","operation":"pullRequests"});
    let mut replies = vec![reply("[]"), reply(r#"[{"iid":7},{"iid":7}]"#)];
    replies.extend((2..15).map(|_| reply("[]")));
    assert_eq!(
        run(context(cfg.clone(), 0, 15, false), replies).unwrap(),
        json!([[1,{"iid":7}],[1,{"iid":7}]])
    );
    assert_eq!(
        run(context(cfg, 15, 1, false), vec![reply("[1,2]")]).unwrap(),
        json!([[15,{"value":1}],[15,{"value":2}]])
    );
}

#[test]
fn first_metadata_current_cursor_and_ordered_pages() {
    let mut cfg = json!({"project":"42","pages":"5"});
    let page = |status, next: &str, remaining: &str, body: &str| host::HttpResponse {
        status,
        headers: vec![
            ("X-Next-Page".into(), next.into()),
            ("RateLimit-Remaining".into(), remaining.into()),
        ],
        ..reply(body)
    };
    let pages = || {
        vec![
            page(200, "2", "9", r#"[{"iid":7}]"#),
            page(201, "", "8", r#"[{"iid":8},{"iid":7}]"#),
        ]
    };
    assert_eq!(
        run(context(cfg.clone(), 0, 1, false), pages()).unwrap(),
        json!([[0,{"iid":7}],[0,{"iid":8}],[0,{"iid":7}]])
    );
    cfg["output"] = json!("response");
    assert_eq!(
        run(context(cfg.clone(), 0, 1, false), pages()).unwrap(),
        json!([[0,{"status":200,"headers":{"x-next-page":"2","ratelimit-remaining":"9"},"rateLimit":{"remaining":9},"pagesFetched":2,"body":[{"iid":7},{"iid":8},{"iid":7}]}]])
    );
    assert_eq!(
        run(
            context(cfg, 0, 1, false),
            vec![page(200, "2", "9", "[]"), page(200, "2", "8", "[]")]
        )
        .unwrap(),
        json!([[0, "GitLab pagination did not advance"]])
    );
}

#[test]
fn pages_share_ten_mib_per_input() {
    let cfg = json!({"project":"42","pages":"2"});
    for over in [false, true] {
        let mut first = reply("[1]");
        first.headers.push(("x-next-page".into(), "2".into()));
        first
            .body
            .resize(LIMIT as usize - 3 + usize::from(over), b' ');
        let output = run(context(cfg.clone(), 0, 1, false), vec![first, reply("[2]")]).unwrap();
        assert_eq!(
            output,
            if over {
                json!([[0, "Combined GitLab pages exceed 10 MiB"]])
            } else {
                json!([[0,{"value":1}],[0,{"value":2}]])
            }
        );
    }
}

#[test]
fn stop_or_collect_write_failures_without_retrying() {
    let cfg = json!({"project":"42","operation":"createIssue","confirm":true});
    let rate = || host::HttpResponse {
        status: 429,
        ..reply("secret")
    };
    let message = "GitLab HTTP 429: rate limit exceeded";
    assert_eq!(
        run(context(cfg.clone(), 0, 3, false), vec![rate()]).unwrap(),
        json!([[0, message]])
    );
    assert_eq!(
        run(
            context(cfg.clone(), 0, 3, true),
            vec![rate(), reply("{"), reply(r#"{"iid":8}"#)]
        )
        .unwrap(),
        json!([[0,message],[1,"response is not valid JSON"],[2,{"iid":8}]])
    );
    assert_eq!(
        run(context(cfg, 15, 1, true), vec![rate()]).unwrap(),
        json!([[15, message]])
    );
}

#[test]
fn file_and_trace_projections_depend_on_output() {
    let file =
        json!({"resource":"repository","operation":"getFile","project":"42","filePath":"file"});
    let body = json!({"encoding":"base64","content":"aGk="});
    let trace = json!({"resource":"cicd","operation":"jobTrace","project":"42","jobId":"1"});
    assert_eq!(
        run(
            context(file.clone(), 0, 1, false),
            vec![reply(&body.to_string())]
        )
        .unwrap(),
        json!([[0, body]])
    );
    let mut full = file;
    full["output"] = json!("response");
    assert_eq!(
        run(context(full, 0, 1, false), vec![reply(&body.to_string())]).unwrap(),
        json!([[0,{"body":body,"text":"hi","status":200,"headers":{}}]])
    );
    assert_eq!(
        run(context(trace, 0, 2, false), vec![reply("log\n"), reply("")]).unwrap(),
        json!([[0,{"value":"log\n"}],[1,{"value":""}]])
    );
}

#[test]
fn binary_reference_and_download_metadata_pass_through() {
    let cfg = json!({"operation":"downloadArtifacts","project":"42","jobId":"1","output":"data"});
    let mut ctx = context(cfg.clone(), 0, 1, false);
    ctx.batch = None;
    let binary = json!({"binary":{"id":"fixture","size":12},"status":200,"headers":{"content-type":"application/zip"}});
    let mut calls = 0;
    let NodeResult::Output(rows) = execute_window(
        "gitlab.download",
        ctx,
        |name, _| Ok(cfg[name].to_string()),
        |_| panic!("REST call"),
        |req| {
            calls += 1;
            assert_eq!(req.max_response_bytes, 64 * 1024 * 1024);
            Ok(binary.to_string())
        },
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(calls, 1);
    let [Outcome::Item(item)] = rows.as_slice() else {
        panic!()
    };
    assert_eq!(item.item, binary.to_string());
    assert_eq!(item.origin.as_ref().unwrap().index, 0);
}

#[test]
fn data_item_ceiling_spans_windows_and_resets() {
    let cfg = json!({"resource":"project","operation":"projects"});
    let mut replies: Vec<_> = (0..14).map(|_| reply("[]")).collect();
    replies.push(reply(&format!("[{}0]", "0,".repeat(99_999))));
    assert_eq!(
        run(context(cfg.clone(), 0, 15, false), replies)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        100_000
    );
    assert!(
        matches!(run(context(cfg.clone(),15,1,true),vec![reply("[1]")]),Err(NodeError::Execution(msg)) if msg.contains("100,000"))
    );
    assert_eq!(
        run(context(cfg, 0, 1, false), vec![reply("[1]")]).unwrap(),
        json!([[0,{"value":1}]])
    );
}

#[test]
fn data_byte_ceiling_counts_escaping_delimiters_and_window_separator() {
    let cfg = json!({"resource":"cicd","operation":"jobTrace","project":"42","jobId":"1"});
    let overhead = r#"[{"value":""},{"value":"\n"}]"#.len();
    for extra in [0, 1] {
        let mut replies: Vec<_> = (0..14).map(|_| reply("")).collect();
        // Empty traces also emit a value; charge all 14 objects and commas.
        let size = 16 * 1024 * 1024 - overhead - 14 * r#"{"value":""},"#.len() + extra;
        let log = "\n".repeat(size / 2) + &"x".repeat(size % 2);
        replies.push(reply(&log));
        run(context(cfg.clone(), 0, 15, false), replies).unwrap();
        let result = run(context(cfg.clone(), 15, 1, true), vec![reply("\n")]);
        if extra == 0 {
            assert_eq!(result.unwrap(), json!([[15,{"value":"\n"}]]));
        } else {
            assert!(matches!(result,Err(NodeError::Execution(msg)) if msg.contains("16 MiB")));
        }
    }
}
