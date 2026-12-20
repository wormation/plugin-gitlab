use crate::{Endpoint, LIMIT, NodeError, Url, Value, host, json};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
use std::io::{self, Write};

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
) -> Result<Value, String> {
    let mut collected = Vec::new();
    let mut first = None;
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
                if page == 1 {
                    first = Some(item);
                }
                continue;
            }
            // Only the current page controls continuation. Preserve page one's
            // status, headers and rate limits for the combined response.
            item = first.unwrap_or(item);
            item["body"] = Value::Array(collected);
            item["pagesFetched"] = json!(page);
        }
        return Ok(item);
    }
    Err("Invalid page count".into())
}

const MAX_ITEMS: usize = 100_000;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const BYTE_ERROR: &str = "GitLab data output exceeds 16 MiB";

#[derive(Clone, Copy, Default)]
pub struct Budget {
    items: usize,
    bytes: usize,
}

impl Budget {
    pub fn output(&mut self, mode: &str, mut reply: Value) -> Result<Vec<String>, NodeError> {
        if mode == "response" {
            return Ok(vec![reply.to_string()]);
        }
        let body = reply["body"].take();
        let rows = match body {
            Value::Array(rows) if mode != "body" => rows,
            Value::Null if mode == "data" => vec![json!({})],
            other => vec![other],
        };
        // Keep the pre-v4 modes on their existing host limits.
        if mode == "data" && rows.len() > MAX_ITEMS - self.items {
            return Err(NodeError::Execution(
                "GitLab data output exceeds 100,000 items".into(),
            ));
        }
        rows.into_iter()
            .map(|row| {
                if mode != "data" {
                    return Ok(if row.is_object() {
                        row.to_string()
                    } else {
                        format!(r#"{{"body":{row}}}"#)
                    });
                }
                let row = if row.is_object() {
                    row
                } else {
                    Value::Object([("value".into(), row)].into_iter().collect())
                };
                // Account for [] and inter-item commas, even between windows.
                let separator = usize::from(self.items != 0);
                let mut writer = RowWriter {
                    bytes: Vec::new(),
                    limit: (MAX_BYTES - 2 - self.bytes).saturating_sub(separator),
                };
                serde_json::to_writer(&mut writer, &row)
                    .map_err(|_| NodeError::Execution(BYTE_ERROR.into()))?;
                self.items += 1;
                self.bytes += separator + writer.bytes.len();
                Ok(String::from_utf8(writer.bytes).expect("JSON is UTF-8"))
            })
            .collect()
    }
}

// Bound escaped text during serialization, before allocating oversized output.
struct RowWriter {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for RowWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.bytes.len() {
            return Err(io::Error::other(BYTE_ERROR));
        }
        self.bytes.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
