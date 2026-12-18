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
        let mut names = HashSet::new();
        for field in fields {
            assert_ne!(field["name"], "baseUrl");
            assert!(names.insert(field["name"].as_str().unwrap()));
        }
        let mut ids = HashSet::new();
        for option in fields[0]["options"].as_array().unwrap() {
            let id = option["value"].as_str().unwrap();
            assert!(ids.insert(id));
            assert!(operations.insert(id.to_owned()));
            let mut cfg = json!({"operation":id,"project":"g/r","baseUrl":"https://stale.example",
                    "credential":{"origin":"https://git.example","url":"https://git.example/sub"}});
            for f in fields {
                if f["required"] == true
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
        assert_eq!(ids.len(), node.routes.len());
    }
    assert_eq!(kinds.len(), 7);
    assert_eq!(operations.len(), 144);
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
            build("gitlab.api", json!({"operation":"request","path":path})).is_err(),
            "{path}"
        );
    }
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        let (_, req) = build(
            "gitlab.api",
            json!({"operation":"request","method":method,"path":"/projects/42"}),
        )
        .unwrap();
        assert_eq!(req.url, "https://gitlab.com/api/v4/projects/42");
        assert_eq!(req.method, method);
    }
    assert!(
        build(
            "gitlab.api",
            json!({"operation":"request","method":"TRACE","path":"/user"})
        )
        .is_err()
    );
}

#[test]
fn state_changes_ignore_hidden_inputs() {
    for (id, event) in [("closeIssue", "close"), ("reopenIssue", "reopen")] {
        let (_, req) = build(
            "gitlab.issues",
            json!({"operation":id,"project":"42","issueIid":"7","body":"{","pages":"99"}),
        )
        .unwrap();
        assert_eq!(req.url, "https://gitlab.com/api/v4/projects/42/issues/7");
        assert_eq!(
            serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
            json!({"state_event":event})
        );
    }
    let (_,req)=build("gitlab.issues",json!({"operation":"createIssue","project":"42","title":"test","assignee_ids":"1, 2","body":"{\"confidential\":true}"})).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
        json!({"title":"test","assignee_ids":[1,2],"confidential":true})
    );
}

#[test]
fn pages_follow_only_numeric_cursors_and_keep_filters() {
    let (ep,req)=build("gitlab.issues",json!({"project":"42","pages":"2","output":"items","query":[{"name":"labels","value":"a"},{"name":"labels","value":"b"}]})).unwrap();
    let mut n = 0;
    let rows = response::fetch(&ep, req, |r| {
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
    assert_eq!(rows, [r#"{"iid":1}"#, r#"{"iid":2}"#]);
    assert!(build("gitlab.issues", json!({"project":"42","pages":"11"})).is_err());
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
