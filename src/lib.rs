use serde_json::{Value, json};
use std::cell::Cell;
use url::Url;
use wormation_plugin_sdk::guest_v3::{self as api, *};

mod catalog;
#[cfg(test)]
mod contracts;
mod parameters;
mod response;
use catalog::{NODES, Node, Route};
const LIMIT: u32 = 10 * 1024 * 1024;
struct GitLab;

impl api::exports::wormation::node::node::Guest for GitLab {
    fn descriptors() -> Vec<Descriptor> {
        NODES.iter().map(Node::descriptor).collect()
    }
    fn output_ports(_: String, _: String) -> Vec<String> {
        vec!["main".into()]
    }
    fn execute(kind: String, ctx: Context) -> Result<NodeResult, NodeError> {
        execute_window(&kind, ctx, host::render, host::http_fetch, host::download)
    }
}
api::export_v3!(GitLab with_types_in api);

fn execute_window(
    kind: &str,
    ctx: Context,
    render: impl Fn(&str, &Source) -> Result<String, String>,
    mut send: impl FnMut(&host::HttpRequest) -> Result<host::HttpResponse, String>,
    mut download: impl FnMut(&host::HttpRequest) -> Result<String, String>,
) -> Result<NodeResult, NodeError> {
    let node = NODES
        .iter()
        .find(|n| n.kind == kind)
        .ok_or_else(|| NodeError::Config("Unknown GitLab node".into()))?;
    if ctx.resumed {
        return Err(NodeError::Config(
            "Expected a fresh GitLab invocation".into(),
        ));
    }
    let offset = match ctx.batch {
        Some(batch) => batch.offset,
        None if node.download() => 0,
        None => return Err(NodeError::Config("Expected a batch window".into())),
    };
    let config: Value = serde_json::from_str(&ctx.config)
        .map_err(|_| NodeError::Config("Invalid configuration".into()))?;
    let endpoint = validate(node, &config).map_err(NodeError::Config)?;
    // The v3 host reuses one guest instance for all windows of this execution.
    thread_local! {
        static OUTPUT: Cell<response::Budget> = Cell::default();
    }
    let mut budget = if offset == 0 {
        response::Budget::default()
    } else {
        OUTPUT.get()
    };
    let mut rows = Vec::new();
    for port in ctx.inputs.iter().filter(|p| p.port == "main") {
        let items: Vec<serde::de::IgnoredAny> = serde_json::from_str(&port.items)
            .map_err(|_| NodeError::Config("Invalid input".into()))?;
        if node.download() && items.len() > 16 {
            return Err(NodeError::Config("Download accepts up to 16 items".into()));
        }
        for index in 0..items.len() {
            let source = Source {
                port: "main".into(),
                index: offset + index as u32,
            };
            let req = request(&endpoint, &config, |field| {
                serde_json::from_str(&render(field, &source)?)
                    .map_err(|_| format!("Invalid {field}"))
            });
            let result = match req {
                Err(message) => Err(message),
                Ok(req) if node.download() => download(&req).map(|item| vec![item]),
                Ok(req) => match response::fetch(&endpoint, req, &mut send) {
                    Ok(reply) => Ok(budget.output(endpoint.output, reply)?),
                    Err(message) => Err(message),
                },
            };
            match result {
                Ok(items) => rows.extend(items.into_iter().map(|item| {
                    Outcome::Item(OutputItem {
                        port: "main".into(),
                        item,
                        origin: Some(source.clone()),
                    })
                })),
                Err(message) => {
                    rows.push(Outcome::Failure(ItemError {
                        origin: source,
                        message,
                    }));
                    if !ctx.collect_item_errors {
                        break;
                    }
                }
            }
        }
    }
    OUTPUT.set(budget);
    Ok(NodeResult::Output(rows))
}

struct Endpoint {
    base: Url,
    node: &'static Node,
    method: &'static str,
    route: &'static Route,
    pages: u8,
    output: &'static str,
}

fn fixed<'a>(config: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    match config.get(key) {
        None => Ok(default),
        Some(Value::String(s)) => Ok(s),
        _ => Err(format!("Expected fixed {key}")),
    }
}

fn validate(node: &'static Node, config: &Value) -> Result<Endpoint, String> {
    // Match the host's forge root grammar before URL normalization.
    let raw = config["credential"]["url"]
        .as_str()
        .ok_or("Select a GitLab connection with a base URL")?
        .trim_end_matches('/');
    let base = Url::parse(raw).map_err(|_| "Invalid GitLab instance URL")?;
    if base.scheme() != "https"
        || raw.len() > 2048
        || raw.contains(['@', '?', '#', '\\', '%', '{', '}'])
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || !raw.split_once("://").is_some_and(|(_, rest)| {
            !rest.starts_with('/')
                && rest.split('/').skip(1).all(|s| {
                    !matches!(s, "" | "." | "..")
                        && s.len() <= 255
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
        })
    {
        return Err(
            "Use a fixed HTTPS GitLab instance without credentials, query or fragment".into(),
        );
    }
    let default = &node.resources[0];
    let resource = if node.download() {
        default
    } else {
        let key = fixed(config, "resource", default.id)?;
        node.resources
            .iter()
            .find(|r| r.id == key)
            .ok_or("Select a GitLab resource")?
    };
    // Use the descriptor's one default, never fall back to another resource's first route.
    let id = fixed(config, "operation", default.routes[0].id)?;
    let route = resource
        .routes
        .iter()
        .find(|r| r.id == id)
        .ok_or("Select a valid operation for the GitLab resource")?;
    if route.needs_project() && config["project"].as_str().is_none_or(str::is_empty) {
        return Err("fill in `project`".into());
    }
    let method = if route.method == "CUSTOM" {
        let method = fixed(config, "method", "GET")?;
        ["GET", "POST", "PUT", "PATCH", "DELETE"]
            .into_iter()
            .find(|m| *m == method)
            .ok_or("Unsupported method")?
    } else {
        route.method
    };
    if method != "GET" {
        let confirmed = if route.method == "CUSTOM" {
            config["confirmMethod"] == method
        } else {
            config["confirm"] == true
        };
        if !confirmed {
            return Err(format!("Confirm the GitLab write: {method} {id}"));
        }
    }
    let pages = if route.list {
        fixed(config, "pages", "1")?
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=10).contains(n))
            .ok_or("Expected 1–10 pages")?
    } else {
        1
    };
    let output = if node.download() {
        "response"
    } else {
        let mode = fixed(config, "output", "data")?;
        ["data", "response", "body", "items"]
            .into_iter()
            .find(|m| *m == mode)
            .ok_or("Invalid output mode")?
    };
    Ok(Endpoint {
        base,
        node,
        route,
        method,
        pages,
        output,
    })
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn segment(field: &str, value: Value) -> Result<String, String> {
    let s = match value {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        _ => return Err(format!("Expected {field}")),
    };
    if s.trim().is_empty()
        || matches!(s.as_str(), "." | "..")
        || s.contains('\\')
        || s.chars().any(char::is_control)
    {
        return Err(format!("Invalid {field}"));
    }
    if (field.ends_with("Id") || field.ends_with("Iid")) && s.parse::<u64>().unwrap_or(0) == 0 {
        return Err(format!("Expected positive {field}"));
    }
    Ok(s)
}

fn request(
    endpoint: &Endpoint,
    config: &Value,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<host::HttpRequest, String> {
    let mut url = endpoint.base.clone();
    {
        let mut path = url.path_segments_mut().map_err(|_| "Invalid GitLab URL")?;
        path.pop_if_empty().extend(["api", "v4"]);
        if endpoint.route.needs_project() {
            path.push("projects")
                .push(&segment("project", render("project")?)?);
        }
        for part in endpoint.route.path.split('/').filter(|s| !s.is_empty()) {
            let Some(field) = part.strip_prefix(':') else {
                path.push(part);
                continue;
            };
            let s = segment(field, render(field)?)?;
            if matches!(field, "path" | "artifactPath" | "filePath") {
                let raw = if field == "path" {
                    if s.contains(['?', '#', '%', ':']) {
                        return Err(
                            "Use an unescaped relative API path and separate query pairs".into(),
                        );
                    }
                    s.strip_prefix('/').ok_or("API path must start with /")?
                } else {
                    &s
                };
                if raw.split('/').any(|p| matches!(p, "" | "." | "..")) {
                    return Err(format!("Invalid {field}"));
                }
                if field != "filePath" {
                    path.extend(raw.split('/'));
                    continue;
                }
            }
            path.push(&s);
        }
    }
    let method = endpoint.method;
    if let Some(raw) = config["query"].as_array() {
        let rendered = render("query")?;
        let pairs = rendered
            .as_array()
            .filter(|a| a.len() == raw.len())
            .ok_or("Invalid query pairs")?;
        for (original, pair) in raw.iter().zip(pairs) {
            if original["name"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            {
                url.query_pairs_mut()
                    .append_pair(&text(&pair["name"]), &text(&pair["value"]));
            }
        }
    }
    let mut req = host::HttpRequest {
        url: url.into(),
        method: method.into(),
        headers: vec![],
        body: None,
        timeout_ms: 30000,
        max_response_bytes: if endpoint.node.download() {
            64 * 1024 * 1024
        } else {
            LIMIT
        },
    };
    if method != "GET" && (method != "DELETE" || endpoint.route.id == "request") {
        let value = payload(endpoint.route.id, config, render)?;
        req.body = Some(value.to_string().into_bytes());
        req.headers
            .push(("content-type".into(), "application/json".into()));
    }
    Ok(req)
}

fn payload(
    id: &str,
    config: &Value,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<Value, String> {
    match id {
        "resolveMergeRequestDiscussion" => {
            let mut value = json!({"resolved":true});
            parameters::apply(id, config, &mut value, render)?;
            return Ok(value);
        }
        "closeIssue" | "closeMergeRequest" => return Ok(json!({"state_event":"close"})),
        "reopenIssue" | "reopenMergeRequest" => return Ok(json!({"state_event":"reopen"})),
        _ => {}
    }
    let mut value = match config.get("body") {
        None => json!({}),
        Some(Value::String(_)) => match render("body")? {
            Value::String(s) if s.trim().is_empty() => Value::Null,
            Value::String(s) => serde_json::from_str(&s).map_err(|_| "body is not valid JSON")?,
            v => v,
        },
        _ => return Err("Expected JSON payload template".into()),
    };
    let fields: &[&str] = match id {
        "createIssue" | "updateIssue" => &[
            "title",
            "description",
            "labels",
            "due_date",
            "assignee_ids",
            "milestone_id",
        ],
        "mergeMergeRequest" | "approveMergeRequest" => &["expectedSha"],
        _ => &[],
    };
    for &key in fields {
        if config[key].as_str().is_none_or(str::is_empty) {
            continue;
        }
        let s = text(&render(key)?);
        if s.is_empty() {
            continue;
        }
        let obj = value
            .as_object_mut()
            .ok_or("Structured fields require a JSON object")?;
        let number = |v: &str| {
            v.trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("Invalid {key}"))
        };
        let data = match key {
            "assignee_ids" => json!(s.split(',').map(number).collect::<Result<Vec<_>, _>>()?),
            "milestone_id" => json!(number(&s)?),
            _ => Value::String(s),
        };
        obj.insert(if key == "expectedSha" { "sha" } else { key }.into(), data);
    }
    parameters::apply(id, config, &mut value, render)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn validate(config: &Value) -> Result<Endpoint, String> {
        super::validate(&NODES[0], config)
    }
    #[test]
    fn identifiers_are_single_segments() {
        let config =
            json!({"credential":{"url":"https://gitlab.com"},"project":"app/a/My #1 %2F?"});
        let endpoint = validate(&config).unwrap();
        let req = request(&endpoint, &config, |key| Ok(config[key].clone())).unwrap();
        assert_eq!(
            req.url,
            "https://gitlab.com/api/v4/projects/app%2Fa%2FMy%20%231%20%252F%3F/issues"
        );
        assert!(req.body.is_none());
        for id in ["", ".", ".."] {
            assert!(request(&endpoint, &config, |_| Ok(json!(id))).is_err());
        }
    }
    #[test]
    fn preserve_query_order_and_typed_payload() {
        let config = json!({"credential":{"url":"https://git.example/gitlab/"},"project":"42","operation":"createIssue","confirm":true,"body":"{{ $json.data }}","query":[{"name":"labels","value":"a"},{"name":"labels","value":"b"}]});
        let req = request(&validate(&config).unwrap(), &config, |key| {
            Ok(if key == "body" {
                json!({"title":"Bug"})
            } else {
                config[key].clone()
            })
        })
        .unwrap();
        assert_eq!(
            req.url,
            "https://git.example/gitlab/api/v4/projects/42/issues?labels=a&labels=b"
        );
        assert_eq!(req.body.unwrap(), br#"{"title":"Bug"}"#);
    }
    #[test]
    fn reject_unsafe_instances() {
        assert!(validate(&json!({"project":"42","baseUrl":"https://gitlab.com"})).is_err());
        for base in [
            "http://git.example",
            "https://{{ $json.host }}",
            "https://user@git.example",
            "https://git.example/x/../y",
            "https://git.example/?q",
            "https://git.example/#x",
        ] {
            assert!(validate(&json!({"project":"42","credential":{"url":base}})).is_err());
        }
    }
    #[test]
    fn preserve_page_and_repeated_headers() {
        let item = response::envelope(
            host::HttpResponse {
                status: 200,
                headers: vec![("x".into(), "a".into()), ("x".into(), "b".into())],
                body: br#"[{"iid":1}]"#.to_vec(),
            },
            "issues",
        )
        .unwrap();
        assert_eq!(item["headers"]["x"], "a, b");
        assert_eq!(item["body"][0]["iid"], 1);
    }
}
