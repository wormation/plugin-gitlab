use crate::{BASE, Capability, Descriptor, Value, json};

pub struct Node {
    pub kind: &'static str,
    name: &'static str,
    description: &'static str,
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
        kind: "gitlab.project",
        name: "GitLab",
        description: "Manage issues, merge requests, members, labels and milestones.",
        routes: routes! {
            LIST issues "Issues · List" "issues";
            GET getIssue "Issues · Get" "issues/:issueIid";
            POST createIssue "Issues · Create" "issues";
            PUT updateIssue "Issues · Update" "issues/:issueIid";
            PUT closeIssue "Issues · Close" "issues/:issueIid";
            PUT reopenIssue "Issues · Reopen" "issues/:issueIid";
            DELETE deleteIssue "Issues · Delete" "issues/:issueIid";
            LIST issueNotes "Issues · List comments" "issues/:issueIid/notes";
            POST createIssueNote "Issues · Add comment" "issues/:issueIid/notes";
            PUT updateIssueNote "Issues · Update comment" "issues/:issueIid/notes/:noteId";
            DELETE deleteIssueNote "Issues · Delete comment" "issues/:issueIid/notes/:noteId";
            LIST issueLinks "Issues · List links" "issues/:issueIid/links";
            POST createIssueLink "Issues · Link" "issues/:issueIid/links";
            POST moveIssue "Issues · Move" "issues/:issueIid/move";
            POST subscribeIssue "Issues · Subscribe" "issues/:issueIid/subscribe";
            POST unsubscribeIssue "Issues · Unsubscribe" "issues/:issueIid/unsubscribe";
            GET issueTimeStats "Issues · Time statistics" "issues/:issueIid/time_stats";
            POST addSpentTime "Issues · Add spent time" "issues/:issueIid/add_spent_time";
            POST setTimeEstimate "Issues · Set estimate" "issues/:issueIid/time_estimate";
            LIST pullRequests "Merge requests · List" "merge_requests";
            GET getMergeRequest "Merge requests · Get" "merge_requests/:mergeRequestIid";
            POST createMergeRequest "Merge requests · Create" "merge_requests";
            PUT updateMergeRequest "Merge requests · Update" "merge_requests/:mergeRequestIid";
            PUT closeMergeRequest "Merge requests · Close" "merge_requests/:mergeRequestIid";
            PUT reopenMergeRequest "Merge requests · Reopen" "merge_requests/:mergeRequestIid";
            PUT mergeMergeRequest "Merge requests · Merge" "merge_requests/:mergeRequestIid/merge";
            POST approveMergeRequest "Merge requests · Approve" "merge_requests/:mergeRequestIid/approve";
            POST unapproveMergeRequest "Merge requests · Revoke approval" "merge_requests/:mergeRequestIid/unapprove";
            GET mergeRequestApprovals "Merge requests · Approval state" "merge_requests/:mergeRequestIid/approval_state";
            LIST mergeRequestDiffs "Merge requests · Diffs" "merge_requests/:mergeRequestIid/diffs";
            LIST mergeRequestCommits "Merge requests · Commits" "merge_requests/:mergeRequestIid/commits";
            LIST mergeRequestPipelines "Merge requests · Pipelines" "merge_requests/:mergeRequestIid/pipelines";
            LIST mergeRequestNotes "Merge requests · List comments" "merge_requests/:mergeRequestIid/notes";
            POST createMergeRequestNote "Merge requests · Add comment" "merge_requests/:mergeRequestIid/notes";
            PUT updateMergeRequestNote "Merge requests · Update comment" "merge_requests/:mergeRequestIid/notes/:noteId";
            LIST mergeRequestDiscussions "Merge requests · Discussions" "merge_requests/:mergeRequestIid/discussions";
            POST createMergeRequestDiscussion "Merge requests · Start discussion" "merge_requests/:mergeRequestIid/discussions";
            POST replyMergeRequestDiscussion "Merge requests · Reply to discussion" "merge_requests/:mergeRequestIid/discussions/:discussion/notes";
            PUT resolveMergeRequestDiscussion "Merge requests · Resolve discussion" "merge_requests/:mergeRequestIid/discussions/:discussion";
            PUT rebaseMergeRequest "Merge requests · Rebase" "merge_requests/:mergeRequestIid/rebase";
            LIST mergeRequestIssues "Merge requests · Issues closed by merge" "merge_requests/:mergeRequestIid/closes_issues";
            GET getProject "Project · Get" "";
            PUT updateProject "Project · Update" "";
            POST archiveProject "Project · Archive" "archive";
            POST unarchiveProject "Project · Unarchive" "unarchive";
            LIST projectEvents "Project · Events" "events";
            LIST members "Members · List direct members" "members";
            GET getMember "Members · Get" "members/:userId";
            POST addMember "Members · Add" "members";
            PUT updateMember "Members · Update" "members/:userId";
            DELETE removeMember "Members · Remove" "members/:userId";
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
    Node {
        kind: "gitlab.repository",
        name: "GitLab Repository",
        description: "Read and change files, branches, commits, tags and releases.",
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
    Node {
        kind: "gitlab.cicd",
        name: "GitLab CI/CD",
        description: "Run pipelines, inspect jobs and manage deployments and schedules.",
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
    Node {
        kind: "gitlab.api",
        name: "GitLab API",
        description: "Query users, projects and groups or call a custom GitLab REST endpoint.",
        routes: routes! {
            GET currentUser "Users · Current user" "user";
            GET getUser "Users · Get" "users/:userId";
            LIST users "Users · List or search" "users";
            LIST projects "Projects · List or search" "projects";
            POST createProject "Projects · Create" "projects";
            LIST groups "Groups · List or search" "groups";
            GET getGroup "Groups · Get" "groups/:group";
            LIST groupProjects "Groups · Projects" "groups/:group/projects";
            LIST groupMembers "Groups · Members" "groups/:group/members";
            GET getGroupMember "Groups · Get member" "groups/:group/members/:userId";
            POST addGroupMember "Groups · Add member" "groups/:group/members";
            PUT updateGroupMember "Groups · Update member" "groups/:group/members/:userId";
            DELETE removeGroupMember "Groups · Remove member" "groups/:group/members/:userId";
            LIST search "Search (query: scope, search)" "search";
            CUSTOM request "Custom REST request" ":path";
        },
    },
    Node {
        kind: "gitlab.download",
        name: "GitLab Download",
        description: "Download raw files, repository archives or CI artifacts to worker storage.",
        routes: routes! {
            GET rawFile "Raw file (query: ref)" "repository/files/:filePath/raw";
            GET archive "Repository archive" "repository/archive.zip";
            GET downloadArtifacts "Job artifacts" "jobs/:jobId/artifacts";
            GET downloadArtifact "Individual artifact" "jobs/:jobId/artifacts/:artifactPath";
        },
    },
];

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

    pub fn descriptor(&self) -> Descriptor {
        let options: Vec<_> = self
            .routes
            .iter()
            .map(|r| json!({"value":r.id,"label":r.label}))
            .collect();
        let mut fields = vec![
            json!({"name":"operation","label":"Operation","type":"select","default":self.routes[0].id,"options":options,"runtimeExpression":false}),
            json!({"name":"baseUrl","label":"GitLab instance URL","type":"string","default":BASE,"runtimeExpression":false}),
        ];
        if self.kind == "gitlab.api" {
            let methods: Vec<_> = ["GET", "POST", "PUT", "PATCH", "DELETE"]
                .map(|v| json!({"value":v,"label":v}))
                .into();
            fields.push(json!({"name":"method","label":"Method","type":"select","options":methods,"default":"GET","runtimeExpression":false,"showIf":{"operation":["request"]}}));
        } else {
            fields.push(json!({"name":"project","label":"Project ID or group/project path","type":"string","expression":true,"required":true}));
        }
        for &(name, label) in INPUTS {
            let ids: Vec<_> = self
                .routes
                .iter()
                .filter(|r| r.fields().any(|f| f == name))
                .map(|r| r.id)
                .collect();
            if !ids.is_empty() {
                fields.push(json!({"name":name,"label":label,"type":"string","expression":true,"required":true,"showIf":{"operation":ids}}));
            }
        }
        fields.push(json!({"name":"query","label":"Query parameters","type":"keyValue","templateKeyValues":true,"expression":true}));
        let mut schema = json!({"forgeCredential":"gitlabApi","requiredHttpCredential":true});
        let mut requires = vec![Capability::Http, Capability::Expressions];
        if self.download() {
            requires.push(Capability::BinaryDownload);
            schema["downloadEnvelope"] = json!(true);
        } else {
            requires.push(Capability::Batch);
            schema["httpBodyMiB"] = json!(10);
            schema["pagedReads"] = json!(true);
            let writes: Vec<_> = self
                .routes
                .iter()
                .filter(|r| r.payload())
                .map(|r| r.id)
                .collect();
            let lists: Vec<_> = self
                .routes
                .iter()
                .filter(|r| r.list)
                .map(|r| r.id)
                .collect();
            fields.push(json!({"name":"body","label":"JSON payload (ignored for GET)","type":"code","expression":true,"default":"{}","showIf":{"operation":writes}}));
            if self.kind == "gitlab.project" {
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
            }
            fields.push(json!({"name":"pages","label":"Maximum pages (1–10)","type":"string","default":"1","runtimeExpression":false,"showIf":{"operation":lists}}));
            fields.push(json!({"name":"output","label":"Output","type":"select","default":"response","runtimeExpression":false,"options":[{"value":"response","label":"Full response"},{"value":"body","label":"Body (wrap arrays and scalars)"},{"value":"items","label":"Individual array items"}]}));
        }
        crate::parameters::controls(self, &mut fields);
        schema["fields"] = Value::Array(fields);
        Descriptor {
            kind: self.kind.into(),
            display_name: self.name.into(),
            description: self.description.into(),
            category: "Integrations".into(),
            icon: "git-merge".into(),
            inputs: vec!["main".into()],
            outputs: vec!["main".into()],
            dynamic_outputs: false,
            automatic_retry: false,
            requires,
            config_schema: schema.to_string(),
        }
    }
}
