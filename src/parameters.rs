//! Optional form controls supplement the raw JSON payload. The same mapping
//! drives visibility and rendering, so hidden values never affect other routes.
use crate::catalog::Node;
use serde_json::{Value, json};

enum Kind {
    Text,
    Flag,
    Array,
    Ids,
}

use Kind::*;

// Field, label, API key, value type, operations
type Parameter = (
    &'static str,
    &'static str,
    &'static str,
    Kind,
    &'static [&'static str],
);
const PARAMS: &[Parameter] = &[
    (
        "sourceBranch",
        "Source branch",
        "source_branch",
        Text,
        &["createMergeRequest"],
    ),
    (
        "targetBranch",
        "Target branch",
        "target_branch",
        Text,
        &["createMergeRequest", "updateMergeRequest"],
    ),
    (
        "mrTitle",
        "Title",
        "title",
        Text,
        &["createMergeRequest", "updateMergeRequest"],
    ),
    (
        "mrDescription",
        "Description",
        "description",
        Text,
        &["createMergeRequest", "updateMergeRequest"],
    ),
    (
        "reviewers",
        "Reviewer IDs (comma-separated)",
        "reviewer_ids",
        Ids,
        &["createMergeRequest", "updateMergeRequest"],
    ),
    (
        "squash",
        "Squash commits",
        "squash",
        Flag,
        &[
            "createMergeRequest",
            "updateMergeRequest",
            "mergeMergeRequest",
        ],
    ),
    (
        "removeSource",
        "Remove source branch",
        "remove_source_branch",
        Flag,
        &["createMergeRequest", "updateMergeRequest"],
    ),
    (
        "removeOnMerge",
        "Remove source branch",
        "should_remove_source_branch",
        Flag,
        &["mergeMergeRequest"],
    ),
    (
        "comment",
        "Comment",
        "body",
        Text,
        &[
            "createIssueNote",
            "updateIssueNote",
            "createMergeRequestNote",
            "updateMergeRequestNote",
            "createMergeRequestDiscussion",
            "replyMergeRequestDiscussion",
        ],
    ),
    (
        "resolved",
        "Resolved",
        "resolved",
        Flag,
        &["resolveMergeRequestDiscussion"],
    ),
    (
        "duration",
        "Duration (e.g. 1h 30m)",
        "duration",
        Text,
        &["addSpentTime", "setTimeEstimate"],
    ),
    (
        "addLabels",
        "Add labels (comma-separated)",
        "add_labels",
        Text,
        &["updateIssue", "updateMergeRequest"],
    ),
    (
        "removeLabels",
        "Remove labels (comma-separated)",
        "remove_labels",
        Text,
        &["updateIssue", "updateMergeRequest"],
    ),
    (
        "ref",
        "Branch, tag or commit",
        "ref",
        Text,
        &[
            "createPipeline",
            "createBranch",
            "createTag",
            "createRelease",
            "createSchedule",
            "updateSchedule",
        ],
    ),
    (
        "variables",
        "Pipeline variables (JSON array)",
        "variables",
        Array,
        &["createPipeline"],
    ),
    (
        "jobVariables",
        "Job variables (JSON array)",
        "job_variables_attributes",
        Array,
        &["playJob"],
    ),
    (
        "writeBranch",
        "Branch",
        "branch",
        Text,
        &[
            "createFile",
            "updateFile",
            "createBranch",
            "createCommit",
            "cherryPick",
            "revertCommit",
        ],
    ),
    (
        "commitMessage",
        "Commit message",
        "commit_message",
        Text,
        &["createFile", "updateFile", "createCommit"],
    ),
    (
        "fileContent",
        "File contents",
        "content",
        Text,
        &["createFile", "updateFile", "lintCi"],
    ),
    (
        "actions",
        "File changes (JSON array)",
        "actions",
        Array,
        &["createCommit"],
    ),
    (
        "tagName",
        "Tag name",
        "tag_name",
        Text,
        &["createTag", "createRelease"],
    ),
    (
        "releaseName",
        "Release name",
        "name",
        Text,
        &["createRelease", "updateRelease"],
    ),
    (
        "releaseNotes",
        "Release notes",
        "description",
        Text,
        &["createRelease", "updateRelease"],
    ),
];

pub fn controls(node: &Node, fields: &mut Vec<Value>) {
    for (name, label, _, kind, ops) in PARAMS {
        let visible: Vec<_> = node
            .routes
            .iter()
            .filter(|r| ops.contains(&r.id))
            .map(|r| r.id)
            .collect();
        if visible.is_empty() {
            continue;
        }
        let mut field = json!({"name":name,"label":label,"type":"string","expression":true,"showIf":{"operation":visible}});
        match kind {
            Flag => {
                field["type"] = json!("select");
                field["default"] = json!("");
                field["options"] = json!([{"value":"","label":"Use default"},{"value":"true","label":"Yes"},{"value":"false","label":"No"}]);
            }
            Array => field["type"] = json!("code"),
            _ => {}
        }
        fields.push(field);
    }
}

pub fn apply(
    operation: &str,
    config: &Value,
    payload: &mut Value,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<(), String> {
    for (name, _, key, kind, ops) in PARAMS {
        if !ops.contains(&operation) || matches!(&config[*name], Value::Null) || config[*name] == ""
        {
            continue;
        }
        let value = render(name)?;
        let invalid = || format!("Invalid {name}");
        let value = match kind {
            Text => Value::String(value.as_str().ok_or_else(invalid)?.into()),
            Flag => match crate::text(&value).as_str() {
                "true" => json!(true),
                "false" => json!(false),
                _ => return Err(invalid()),
            },
            Array => {
                let parsed = match value {
                    Value::String(s) => serde_json::from_str(&s).map_err(|_| invalid())?,
                    other => other,
                };
                if !parsed.is_array() {
                    return Err(invalid());
                }
                parsed
            }
            Ids => {
                let ids = match value {
                    Value::Array(values) => values,
                    Value::String(s) => s.split(',').map(|s| json!(s.trim())).collect(),
                    v => vec![v],
                };
                Value::Array(
                    ids.iter()
                        .map(|id| {
                            crate::text(id)
                                .parse::<u64>()
                                .map(Value::from)
                                .map_err(|_| invalid())
                        })
                        .collect::<Result<_, _>>()?,
                )
            }
        };
        payload
            .as_object_mut()
            .ok_or("Form fields require a JSON object")?
            .insert((*key).into(), value);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_fields_preserve_advanced_options_and_ignore_hidden_values() {
        let config = json!({"sourceBranch":"team/feature","reviewers":"1, 2","squash":"false","variables":"invalid"});
        let mut body = json!({"draft":true});
        apply("createMergeRequest", &config, &mut body, |k| {
            Ok(config[k].clone())
        })
        .unwrap();
        assert_eq!(
            body,
            json!({"draft":true,"source_branch":"team/feature","reviewer_ids":[1,2],"squash":false})
        );
        assert!(
            apply("createPipeline", &config, &mut body, |k| Ok(
                config[k].clone()
            ))
            .is_err()
        );
    }
}
