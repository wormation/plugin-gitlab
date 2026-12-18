use crate::{Endpoint, LIMIT, Url, Value, host, json};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;

pub fn envelope(reply: host::HttpResponse, id: &str) -> Result<Value, String> {
    let status = reply.status;
    let mut headers = BTreeMap::<String, String>::new();
    for (name, value) in reply.headers {
        headers
            .entry(name.to_ascii_lowercase())
            .and_modify(|previous| {
                previous.push_str(", ");
                previous.push_str(&value);
            })
            .or_insert(value);
    }
    if !(200..300).contains(&status) {
        let cause = match status {
            400 => "invalid parameters or payload",
            401 => "check the GitLab credential",
            403 if headers.get("ratelimit-remaining").is_some_and(|s| s == "0") => {
                "rate limit exceeded"
            }
            403 => "check token scope and project permissions",
            404 => "resource missing or hidden from the token",
            409 => "conflicting state or revision",
            422 => "validation failed",
            429 => "rate limit exceeded",
            500..=599 => "GitLab service error",
            _ => "request failed",
        };
        let mut message = format!("GitLab HTTP {status}: {cause}");
        if let Some(delay) = headers
            .get("retry-after")
            .and_then(|v| v.parse::<u32>().ok())
        {
            message.push_str(&format!("; retry after {delay}s"));
        }
        return Err(message);
    }
    let body: Value = if id == "jobTrace" {
        Value::String(String::from_utf8_lossy(&reply.body).into_owned())
    } else if reply.body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&reply.body).map_err(|_| "response is not valid JSON")?
    };
    let mut item = json!({"status":status});
    for key in ["limit", "remaining", "reset"] {
        if let Some(n) = headers
            .get(&format!("ratelimit-{key}"))
            .and_then(|v| v.parse::<u64>().ok())
        {
            item["rateLimit"][key] = json!(n);
        }
    }
    if id == "getFile"
        && body["encoding"] == "base64"
        && let Some(data) = body["content"].as_str()
        && let Ok(bytes) = STANDARD.decode(data)
        && let Ok(text) = String::from_utf8(bytes)
    {
        item["text"] = Value::String(text);
    }
    item["body"] = body;
    item["headers"] = json!(headers);
    Ok(item)
}

pub fn fetch(
    endpoint: &Endpoint,
    mut req: host::HttpRequest,
    mut send: impl FnMut(&host::HttpRequest) -> Result<host::HttpResponse, String>,
) -> Result<Vec<String>, String> {
    let mut collected = Vec::new();
    let mut total = 0;
    for page in 1..=endpoint.pages {
        let reply = send(&req)?;
        total += reply.body.len();
        if total > LIMIT as usize {
            return Err("Combined GitLab pages exceed 10 MiB".into());
        }
        let mut item = envelope(reply, endpoint.route.id)?;
        if endpoint.pages > 1 {
            let Value::Array(values) = item["body"].take() else {
                return Err("Expected a GitLab list response".into());
            };
            collected.extend(values);
            let next = item["headers"]["x-next-page"].as_str().unwrap_or_default();
            if page < endpoint.pages && !next.is_empty() {
                let mut url = Url::parse(&req.url).map_err(|_| "Invalid URL")?;
                let next = next.parse::<u64>().map_err(|_| "Invalid next page")?;
                let mut current = 1;
                let mut params = Vec::new();
                for (key, value) in url.query_pairs() {
                    if key == "page" {
                        current = value.parse().map_err(|_| "Invalid page")?;
                    } else {
                        params.push((key.into_owned(), value.into_owned()));
                    }
                }
                if next <= current {
                    return Err("GitLab pagination did not advance".into());
                }
                url.set_query(None);
                url.query_pairs_mut()
                    .extend_pairs(params)
                    .append_pair("page", &next.to_string());
                req.url = url.into();
                continue;
            }
            item["body"] = Value::Array(collected);
            item["pagesFetched"] = json!(page);
        }
        return match endpoint.output {
            "body" if item["body"].is_object() => Ok(vec![item["body"].to_string()]),
            "body" => Ok(vec![json!({"body":item["body"].take()}).to_string()]),
            "items" => match item["body"].take() {
                Value::Array(rows) => Ok(rows
                    .into_iter()
                    .map(|row| {
                        if row.is_object() {
                            row.to_string()
                        } else {
                            json!({"body":row}).to_string()
                        }
                    })
                    .collect()),
                row if row.is_object() => Ok(vec![row.to_string()]),
                row => Ok(vec![json!({"body":row}).to_string()]),
            },
            _ => Ok(vec![item.to_string()]),
        };
    }
    Err("Invalid page count".into())
}
