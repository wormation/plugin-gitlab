use crate::{Capability, Descriptor, Value, json};
use wormation_plugin_sdk::forms::{self, Field, dependent_option, option};

pub struct Node {
    pub kind: &'static str,
    name: &'static str,
    description: &'static str,
    pub resources: &'static [Resource],
}

pub struct Resource {
    pub id: &'static str,
    label: &'static str,
    pub routes: &'static [Route],
}

pub struct Route {
    pub id: &'static str,
    label: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub list: bool,
}

impl Route {
    // A leading slash is relative to /api/v4. Other paths are relative to a project.
    pub fn needs_project(&self) -> bool {
        !self.path.starts_with('/')
    }

    pub fn fields(&self) -> impl Iterator<Item = &'static str> {
        self.path.split('/').filter_map(|s| s.strip_prefix(':'))
    }

    pub fn payload(&self) -> bool {
        matches!(self.method, "POST" | "PUT" | "PATCH" | "CUSTOM")
            && !matches!(
                self.id,
                "closeIssue"
                    | "reopenIssue"
                    | "closeMergeRequest"
                    | "reopenMergeRequest"
                    | "resolveMergeRequestDiscussion"
            )
    }
}

// LIST marks GET routes that return a pageable array.
macro_rules! routes {
    ($($method:ident $id:ident $label:literal $path:literal;)*) => {
        &[$(Route {
            id: stringify!($id), label: $label, path: $path,
            method: routes!(@verb $method), list: routes!(@list $method),
        }),*]
    };
    (@verb LIST) => {"GET"};
    (@verb $method:ident) => {stringify!($method)};
    (@list LIST) => {true};
    (@list $method:ident) => {false};
}

pub const NODES: &[Node] = &[
    Node {
        kind: "gitlab.api",
        name: "GitLab",
        description: "Manage issues, merge requests, projects, repositories and CI/CD or call the GitLab REST API.",
        resources: REST,
    },
    Node {
        kind: "gitlab.download",
        name: "GitLab Binary Download",
        description: "Download raw files, repository archives or CI artifacts to worker storage.",
        resources: DOWNLOAD,
    },
];

const REST: &[Resource] = &[
    Resource {
        id: "issues",
        label: "Issues",
        routes: routes! {
            LIST issues "List issues" "issues";
            GET getIssue "Get issue" "issues/:issueIid";
            POST createIssue "Create issue" "issues";
            PUT updateIssue "Update issue" "issues/:issueIid";
            PUT closeIssue "Close issue" "issues/:issueIid";
            PUT reopenIssue "Reopen issue" "issues/:issueIid";
            POST moveIssue "Move issue" "issues/:issueIid/move";
            DELETE deleteIssue "Delete issue" "issues/:issueIid";
            LIST issueNotes "List comments" "issues/:issueIid/notes";
            POST createIssueNote "Add comment" "issues/:issueIid/notes";
            PUT updateIssueNote "Update comment" "issues/:issueIid/notes/:noteId";
            DELETE deleteIssueNote "Delete comment" "issues/:issueIid/notes/:noteId";
            LIST issueLinks "List linked issues" "issues/:issueIid/links";
            POST createIssueLink "Link issue" "issues/:issueIid/links";
            POST subscribeIssue "Subscribe to issue" "issues/:issueIid/subscribe";
            POST unsubscribeIssue "Unsubscribe from issue" "issues/:issueIid/unsubscribe";
            GET issueTimeStats "Get time statistics" "issues/:issueIid/time_stats";
            POST addSpentTime "Add spent time" "issues/:issueIid/add_spent_time";
            POST setTimeEstimate "Set time estimate" "issues/:issueIid/time_estimate";
        },
    },
    Resource {
        id: "merge_requests",
        label: "Merge Requests",
        routes: routes! {
            LIST pullRequests "List merge requests" "merge_requests";
            GET getMergeRequest "Get merge request" "merge_requests/:mergeRequestIid";
            POST createMergeRequest "Create merge request" "merge_requests";
            PUT updateMergeRequest "Update merge request" "merge_requests/:mergeRequestIid";
            PUT closeMergeRequest "Close merge request" "merge_requests/:mergeRequestIid";
            PUT reopenMergeRequest "Reopen merge request" "merge_requests/:mergeRequestIid";
            PUT mergeMergeRequest "Merge" "merge_requests/:mergeRequestIid/merge";
            PUT rebaseMergeRequest "Rebase" "merge_requests/:mergeRequestIid/rebase";
            POST approveMergeRequest "Approve" "merge_requests/:mergeRequestIid/approve";
            POST unapproveMergeRequest "Revoke approval" "merge_requests/:mergeRequestIid/unapprove";
            GET mergeRequestApprovals "Get approval state" "merge_requests/:mergeRequestIid/approval_state";
            LIST mergeRequestDiffs "List diffs" "merge_requests/:mergeRequestIid/diffs";
            LIST mergeRequestCommits "List commits" "merge_requests/:mergeRequestIid/commits";
            LIST mergeRequestPipelines "List pipelines" "merge_requests/:mergeRequestIid/pipelines";
            LIST mergeRequestIssues "List issues closed by merge" "merge_requests/:mergeRequestIid/closes_issues";
            LIST mergeRequestNotes "List comments" "merge_requests/:mergeRequestIid/notes";
            POST createMergeRequestNote "Add comment" "merge_requests/:mergeRequestIid/notes";
            PUT updateMergeRequestNote "Update comment" "merge_requests/:mergeRequestIid/notes/:noteId";
            LIST mergeRequestDiscussions "List discussions" "merge_requests/:mergeRequestIid/discussions";
            POST createMergeRequestDiscussion "Start discussion" "merge_requests/:mergeRequestIid/discussions";
            POST replyMergeRequestDiscussion "Reply to discussion" "merge_requests/:mergeRequestIid/discussions/:discussion/notes";
            PUT resolveMergeRequestDiscussion "Resolve discussion" "merge_requests/:mergeRequestIid/discussions/:discussion";
        },
    },
    Resource {
        id: "project",
        label: "Projects & Groups",
        routes: routes! {
            LIST projects "Projects · List or search" "/projects";
            GET getProject "Projects · Get" "";
            POST createProject "Projects · Create" "/projects";
            PUT updateProject "Projects · Update" "";
            POST archiveProject "Projects · Archive" "archive";
            POST unarchiveProject "Projects · Unarchive" "unarchive";
            LIST projectEvents "Projects · List events" "events";
            LIST members "Project members · List direct members" "members";
            GET getMember "Project members · Get" "members/:userId";
            POST addMember "Project members · Add" "members";
            PUT updateMember "Project members · Update" "members/:userId";
            DELETE removeMember "Project members · Remove" "members/:userId";
            LIST groups "Groups · List or search" "/groups";
            GET getGroup "Groups · Get" "/groups/:group";
            LIST groupProjects "Groups · List projects" "/groups/:group/projects";
            LIST groupMembers "Group members · List direct members" "/groups/:group/members";
            GET getGroupMember "Group members · Get" "/groups/:group/members/:userId";
            POST addGroupMember "Group members · Add" "/groups/:group/members";
            PUT updateGroupMember "Group members · Update" "/groups/:group/members/:userId";
            DELETE removeGroupMember "Group members · Remove" "/groups/:group/members/:userId";
            GET currentUser "Users · Get current user" "/user";
            GET getUser "Users · Get" "/users/:userId";
            LIST users "Users · List or search" "/users";
            LIST labels "Labels · List" "labels";
            POST createLabel "Labels · Create" "labels";
            PUT updateLabel "Labels · Update" "labels/:labelId";
            DELETE deleteLabel "Labels · Delete" "labels/:labelId";
            LIST milestones "Milestones · List" "milestones";
            GET getMilestone "Milestones · Get" "milestones/:milestoneId";
            POST createMilestone "Milestones · Create" "milestones";
            PUT updateMilestone "Milestones · Update" "milestones/:milestoneId";
            LIST boards "Boards · List" "boards";
            LIST boardLists "Boards · Lists" "boards/:boardId/lists";
        },
    },
    Resource {
        id: "repository",
        label: "Repository",
        routes: routes! {
            LIST tree "Repository · Tree" "repository/tree";
            GET compare "Repository · Compare (query: from, to)" "repository/compare";
            LIST contributors "Repository · Contributors" "repository/contributors";
            GET getFile "Files · Get (query: ref)" "repository/files/:filePath";
            POST createFile "Files · Create" "repository/files/:filePath";
            PUT updateFile "Files · Update" "repository/files/:filePath";
            DELETE deleteFile "Files · Delete (query: branch, commit_message)" "repository/files/:filePath";
            LIST branches "Branches · List" "repository/branches";
            GET getBranch "Branches · Get" "repository/branches/:branch";
            POST createBranch "Branches · Create" "repository/branches";
            DELETE deleteBranch "Branches · Delete" "repository/branches/:branch";
            LIST protectedBranches "Protected branches · List" "protected_branches";
            GET getProtectedBranch "Protected branches · Get" "protected_branches/:branch";
            POST protectBranch "Protected branches · Protect" "protected_branches";
            DELETE unprotectBranch "Protected branches · Unprotect" "protected_branches/:branch";
            LIST commits "Commits · List" "repository/commits";
            GET getCommit "Commits · Get" "repository/commits/:sha";
            POST createCommit "Commits · Create" "repository/commits";
            LIST commitDiff "Commits · Diff" "repository/commits/:sha/diff";
            POST cherryPick "Commits · Cherry-pick" "repository/commits/:sha/cherry_pick";
            POST revertCommit "Commits · Revert" "repository/commits/:sha/revert";
            LIST commitStatuses "Commits · List statuses" "repository/commits/:sha/statuses";
            POST createCommitStatus "Commits · Set status" "statuses/:sha";
            LIST tags "Tags · List" "repository/tags";
            GET getTag "Tags · Get" "repository/tags/:tag";
            POST createTag "Tags · Create" "repository/tags";
            DELETE deleteTag "Tags · Delete" "repository/tags/:tag";
            LIST releases "Releases · List" "releases";
            GET getRelease "Releases · Get" "releases/:tag";
            POST createRelease "Releases · Create" "releases";
            PUT updateRelease "Releases · Update" "releases/:tag";
            DELETE deleteRelease "Releases · Delete" "releases/:tag";
            LIST releaseLinks "Releases · List links" "releases/:tag/assets/links";
            POST createReleaseLink "Releases · Add link" "releases/:tag/assets/links";
            DELETE deleteReleaseLink "Releases · Delete link" "releases/:tag/assets/links/:linkId";
        },
    },
    Resource {
        id: "cicd",
        label: "CI/CD",
        routes: routes! {
            LIST pipelines "Pipelines · List" "pipelines";
            GET getPipeline "Pipelines · Get" "pipelines/:pipelineId";
            POST createPipeline "Pipelines · Run" "pipeline";
            POST retryPipeline "Pipelines · Retry" "pipelines/:pipelineId/retry";
            POST cancelPipeline "Pipelines · Cancel" "pipelines/:pipelineId/cancel";
            LIST pipelineJobs "Pipelines · Jobs" "pipelines/:pipelineId/jobs";
            LIST pipelineBridges "Pipelines · Downstream bridges" "pipelines/:pipelineId/bridges";
            GET pipelineTestReport "Pipelines · Test report" "pipelines/:pipelineId/test_report";
            GET pipelineTestSummary "Pipelines · Test summary" "pipelines/:pipelineId/test_report_summary";
            POST lintCi "Pipelines · Validate configuration" "ci/lint";
            LIST jobs "Jobs · List" "jobs";
            GET getJob "Jobs · Get" "jobs/:jobId";
            POST playJob "Jobs · Run manual job" "jobs/:jobId/play";
            POST retryJob "Jobs · Retry" "jobs/:jobId/retry";
            POST cancelJob "Jobs · Cancel" "jobs/:jobId/cancel";
            GET jobTrace "Jobs · Get log as text" "jobs/:jobId/trace";
            LIST environments "Environments · List" "environments";
            GET getEnvironment "Environments · Get" "environments/:environmentId";
            POST createEnvironment "Environments · Create" "environments";
            POST stopEnvironment "Environments · Stop" "environments/:environmentId/stop";
            LIST deployments "Deployments · List" "deployments";
            GET getDeployment "Deployments · Get" "deployments/:deploymentId";
            POST approveDeployment "Deployments · Set approval status" "deployments/:deploymentId/approval";
            LIST schedules "Schedules · List" "pipeline_schedules";
            GET getSchedule "Schedules · Get" "pipeline_schedules/:scheduleId";
            POST createSchedule "Schedules · Create" "pipeline_schedules";
            PUT updateSchedule "Schedules · Update" "pipeline_schedules/:scheduleId";
            POST playSchedule "Schedules · Run" "pipeline_schedules/:scheduleId/play";
            DELETE deleteSchedule "Schedules · Delete" "pipeline_schedules/:scheduleId";
        },
    },
    Resource {
        id: "api",
        label: "Custom Request & Search",
        routes: routes! {
            CUSTOM request "Custom REST request" "/:path";
            LIST search "Global search (query: scope, search)" "/search";
        },
    },
];

const DOWNLOAD: &[Resource] = &[Resource {
    id: "download",
    label: "Binary Download",
    routes: routes! {
        GET rawFile "Raw file (query: ref)" "repository/files/:filePath/raw";
        GET archive "Repository archive" "repository/archive.zip";
        GET downloadArtifacts "Job artifacts" "jobs/:jobId/artifacts";
        GET downloadArtifact "Individual artifact" "jobs/:jobId/artifacts/:artifactPath";
    },
}];

const INPUTS: &[(&str, &str)] = &[
    ("issueIid", "Issue IID"),
    ("mergeRequestIid", "Merge request IID"),
    ("noteId", "Comment ID"),
    ("discussion", "Discussion ID"),
    ("userId", "User ID"),
    ("labelId", "Label ID"),
    ("milestoneId", "Milestone ID"),
    ("boardId", "Board ID"),
    ("filePath", "File path"),
    ("branch", "Branch name"),
    ("sha", "Commit SHA or ref"),
    ("tag", "Tag name"),
    ("linkId", "Link ID"),
    ("pipelineId", "Pipeline ID"),
    ("jobId", "Job ID"),
    ("environmentId", "Environment ID"),
    ("deploymentId", "Deployment ID"),
    ("scheduleId", "Schedule ID"),
    ("group", "Group ID or path"),
    ("path", "Path under /api/v4 (e.g. /projects/42)"),
    ("artifactPath", "Artifact path"),
];

impl Node {
    pub fn download(&self) -> bool {
        self.kind == "gitlab.download"
    }

    pub fn routes(&self) -> impl Iterator<Item = &'static Route> {
        self.resources.iter().flat_map(|resource| resource.routes)
    }

    pub fn descriptor(&self) -> Descriptor {
        let mut fields = Vec::new();
        let default = &self.resources[0];
        let operation = if self.download() {
            Field::operation(self.routes().map(|r| option(r.id, r.label)).collect())
        } else {
            let resources = self
                .resources
                .iter()
                .map(|r| option(r.id, r.label))
                .collect();
            fields.push(
                Field::resource(resources)
                    .required(true)
                    .searchable()
                    .default_value(default.id)
                    .render(),
            );
            let options = self
                .resources
                .iter()
                .flat_map(|resource| {
                    resource.routes.iter().map(move |route| {
                        dependent_option(route.id, route.label, &[resource.id], &[])
                    })
                })
                .collect();
            Field::operation(options).depends_on("resource")
        };
        fields.push(
            operation
                .required(true)
                .searchable()
                .default_value(default.routes[0].id)
                .render(),
        );
        if !self.download() {
            let methods = ["GET", "POST", "PUT", "PATCH", "DELETE"].map(|v| option(v, v));
            fields.push(
                Field::select("method", "Method", methods.into())
                    .default_value("GET")
                    .runtime_expression(false)
                    .when("operation", &["request"])
                    .render(),
            );
        }
        let project_ops: Vec<_> = self
            .routes()
            .filter(|r| r.needs_project())
            .map(|r| r.id)
            .collect();
        if !project_ops.is_empty() {
            let mut field = json!({"name":"project","label":"Project ID or group/project path","type":"string","expression":true,"required":true});
            if project_ops.len() != self.routes().count() {
                field["showIf"] = json!({"operation":project_ops});
            }
            fields.push(field);
        }
        for &(name, label) in INPUTS {
            let ids: Vec<_> = self
                .routes()
                .filter(|r| r.fields().any(|f| f == name))
                .map(|r| r.id)
                .collect();
            if !ids.is_empty() {
                fields.push(json!({"name":name,"label":label,"type":"string","expression":true,"required":true,"showIf":{"operation":ids}}));
            }
        }
        fields.push(Field::query_parameters("query").templates().render());
        let mut schema = json!({});
        let mut requires = vec![Capability::Http, Capability::Expressions];
        if self.download() {
            requires.push(Capability::BinaryDownload);
            schema["downloadEnvelope"] = json!(true);
        } else {
            requires.push(Capability::Batch);
            schema["httpBodyMiB"] = json!(10);
            schema["pagedReads"] = json!(true);
            let payloads: Vec<_> = self
                .routes()
                .filter(|r| r.payload())
                .map(|r| r.id)
                .collect();
            let lists: Vec<_> = self.routes().filter(|r| r.list).map(|r| r.id).collect();
            fields.push(json!({"name":"body","label":"JSON payload (ignored for GET)","type":"code","expression":true,"default":"{}","showIf":{"operation":payloads}}));
            for (name, label) in [
                ("title", "Title"),
                ("description", "Description"),
                ("labels", "Labels (comma-separated)"),
                ("due_date", "Due date (YYYY-MM-DD)"),
                ("assignee_ids", "Assignee IDs (comma-separated)"),
                ("milestone_id", "Milestone ID"),
            ] {
                fields.push(json!({"name":name,"label":label,"type":"string","expression":true,"showIf":{"operation":["createIssue","updateIssue"]}}));
            }
            fields.push(json!({"name":"expectedSha","label":"Expected commit SHA","type":"string","expression":true,"showIf":{"operation":["mergeMergeRequest","approveMergeRequest"]}}));
            crate::parameters::controls(&mut fields);
            let writes: Vec<_> = self
                .routes()
                .filter(|r| !matches!(r.method, "GET" | "CUSTOM"))
                .map(|r| r.id)
                .collect();
            fields.push(json!({"name":"confirm","label":"Confirm this GitLab write","type":"boolean","default":false,"runtimeExpression":false,"confirmationFor":"operation","showIf":{"operation":writes}}));
            let methods = ["POST", "PUT", "PATCH", "DELETE"];
            let mut confirm = Field::select(
                "confirmMethod",
                "Confirm custom request method",
                methods.map(|v| option(v, v)).into(),
            )
            .runtime_expression(false)
            .required(true)
            .when("operation", &["request"])
            .when("method", &methods)
            .render();
            confirm["confirmationFor"] = json!("operation");
            fields.push(confirm);
            fields.push(json!({"name":"pages","label":"Maximum pages (1–10)","type":"string","default":"1","runtimeExpression":false,"showIf":{"operation":lists}}));
            fields.push(json!({
                "name":"output","label":"Output","type":"select","default":"data","runtimeExpression":false,
                "options":[
                    option("data", "Data (one item per record)"),
                    option("response", "Full response"),
                    option("body", "Body (wrap arrays and scalars)"),
                    option("items", "Individual array items (legacy)")
                ]
            }));
        }
        schema["fields"] = Value::Array(fields);
        Descriptor {
            kind: self.kind.into(),
            display_name: self.name.into(),
            description: self.description.into(),
            category: "GitLab".into(),
            icon: "brand:gitlab".into(),
            inputs: vec!["main".into()],
            outputs: vec!["main".into()],
            dynamic_outputs: false,
            automatic_retry: false,
            requires,
            config_schema: forms::schema(schema)
                .expect("valid route catalogue")
                .to_string(),
        }
    }
}
