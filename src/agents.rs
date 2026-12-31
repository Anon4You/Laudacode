//! Modular multi-agent layer.
//!
//! The main agent can delegate focused work to named specialists ("the
//! team"). Each sub-agent gets its own conversation, a restricted toolset,
//! and streams its activity into the same transcript (tagged with its name),
//! while approvals still route through the user.

use crate::api::{FunctionDef, ToolDef};
use serde::Deserialize;
use serde_json::json;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Definition of one specialist the orchestrator can spawn.
#[derive(Debug, Clone, Copy)]
pub struct AgentSpec {
    pub name: &'static str,
    /// One-line capability description shown to the model and `/agents`.
    pub description: &'static str,
    /// Extra system-prompt guidance injected for this role.
    pub prompt: &'static str,
    /// Tools this role may use. Everything else is refused.
    pub allowed: &'static [&'static str],
    /// Read-only roles cannot mutate state even in FULL AUTO.
    pub read_only: bool,
}

/// Built-in team. Keep roles orthogonal — narrow tools, sharp prompts.
pub static TEAM: &[AgentSpec] = &[
    AgentSpec {
        name: "planner",
        description: "Breaks a feature into concrete ordered implementation steps",
        prompt: "You are the PLANNER. Produce a concise, ordered implementation plan: \
                 exact files to touch, functions to add/change, risks, and a test strategy. \
                 Do NOT write full implementations.",
        allowed: &[
            "list_dir",
            "read_file",
            "grep",
            "glob",
            "find_symbol",
            "outline_symbols",
            "ast_query",
            "semantic_search",
            "fetch_url",
            "web_search",
        ],
        read_only: true,
    },
    AgentSpec {
        name: "researcher",
        description: "Explores the codebase / web docs and reports findings",
        prompt: "You are the RESEARCHER. Answer the question with precise references \
                 (file:line) or fetched documentation excerpts. Be exhaustive about \
                 relevant facts, brief about everything else.",
        allowed: &[
            "list_dir",
            "read_file",
            "grep",
            "glob",
            "find_symbol",
            "outline_symbols",
            "ast_query",
            "semantic_search",
            "fetch_url",
            "web_search",
            "browser_inspect",
        ],
        read_only: true,
    },
    AgentSpec {
        name: "coder",
        description: "Implements a focused change with apply_patch/edit_file",
        prompt: "You are the CODER. Implement exactly the assigned change. Inspect before \
                 editing, keep diffs minimal, follow existing style, and verify imports. \
                 Summarize what you changed in bullets.",
        allowed: &[
            "list_dir",
            "read_file",
            "grep",
            "glob",
            "apply_patch",
            "edit_file",
            "write_file",
        ],
        read_only: false,
    },
    AgentSpec {
        name: "reviewer",
        description: "Reviews recent changes for bugs, style and edge cases",
        prompt: "You are the REVIEWER. Examine the specified code/diff and report findings \
                 as: CRITICAL / WARNING / NIT lines with file:line references. If clean, \
                 say so explicitly.",
        allowed: &[
            "list_dir",
            "read_file",
            "grep",
            "glob",
            "find_symbol",
            "outline_symbols",
            "ast_query",
            "semantic_search",
        ],
        read_only: true,
    },
    AgentSpec {
        name: "tester",
        description: "Runs builds/tests and diagnoses failures",
        prompt: "You are the TESTER. Run the relevant build/test commands, capture output, \
                 diagnose failures precisely, and suggest (but do not apply) fixes.",
        allowed: &["list_dir", "read_file", "grep", "glob", "run_command"],
        read_only: false,
    },
];

pub fn get(name: &str) -> Option<&'static AgentSpec> {
    TEAM.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

// ---------------------------------------------------------------------------
// Config-defined roles ([agents.<name>] in config.toml)
// ---------------------------------------------------------------------------

/// Runtime role: built-in specs converted to owned form, plus user agents.
#[derive(Debug, Clone)]
pub struct Role {
    pub name: String,
    pub description: String,
    pub prompt: String,
    pub allowed: Vec<String>,
    pub read_only: bool,
}

impl Role {
    fn from_spec(s: &AgentSpec) -> Self {
        Self {
            name: s.name.to_string(),
            description: s.description.to_string(),
            prompt: s.prompt.to_string(),
            allowed: s.allowed.iter().map(|s| s.to_string()).collect(),
            read_only: s.read_only,
        }
    }
}

static CUSTOM_ROLES: std::sync::OnceLock<std::sync::RwLock<Vec<Role>>> = std::sync::OnceLock::new();

/// Install user-defined specialists (called once at startup from App build).
/// Names collide with built-ins are ignored.
pub fn install_custom(agents: &std::collections::BTreeMap<String, crate::config::CustomAgent>) {
    let lock = CUSTOM_ROLES.get_or_init(|| std::sync::RwLock::new(Vec::new()));
    let mut list = lock.write().unwrap_or_else(|p| p.into_inner());
    list.clear();
    for (name, cfg) in agents {
        if get(name).is_some() {
            continue; // built-ins win
        }
        let sanitized = match crate::config::sanitize_name(name) {
            Ok(n) => n,
            Err(_) => continue,
        };
        let allowed: Vec<String> = if cfg.tools.is_empty() {
            // Sensible default for user roles: read-only exploration.
            ["list_dir", "read_file", "grep", "glob"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            cfg.tools.clone()
        };
        list.push(Role {
            name: sanitized,
            description: if cfg.description.is_empty() {
                "custom agent".into()
            } else {
                cfg.description.clone()
            },
            prompt: cfg.prompt.clone(),
            allowed,
            read_only: cfg.read_only || cfg.tools.is_empty(),
        });
    }
}

pub fn all_roles() -> Vec<Role> {
    let mut out: Vec<Role> = TEAM.iter().map(Role::from_spec).collect();
    if let Some(lock) = CUSTOM_ROLES.get() {
        out.extend(
            lock.read()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .cloned(),
        );
    }
    out
}

/// Case-insensitive lookup across built-ins and custom roles.
pub fn find_role(name: &str) -> Option<Role> {
    all_roles()
        .into_iter()
        .find(|r| r.name.eq_ignore_ascii_case(name))
}

// ---------------------------------------------------------------------------
// delegate tool schema + argument parsing
// ---------------------------------------------------------------------------

/// The orchestrator-facing tool definition. One call may spawn several
/// specialists that run concurrently.
pub fn delegate_tool_def(plan_mode: bool) -> ToolDef {
    // In Plan mode only read-only specialists are offered.
    let names: Vec<String> = all_roles()
        .into_iter()
        .filter(|r| !plan_mode || r.read_only)
        .map(|r| r.name)
        .collect();
    ToolDef {
        r#type: "function",
        function: FunctionDef {
            name: Cow::Borrowed("delegate"),
            description: Cow::Borrowed(
                "Delegate work to specialist sub-agent(s). Each runs in its own \
                          context with a restricted toolset and reports back. Use for \
                          independent research/planning/coding/testing chunks — up to 4 at \
                          once. Their final reports arrive as your tool result.",
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 4,
                        "items": {
                            "type": "object",
                            "properties": {
                                "agent": {
                                    "type": "string",
                                    "enum": names,
                                    "description": "Specialist to spawn"
                                },
                                "task": {
                                    "type": "string",
                                    "description": "Precise, self-contained instructions"
                                }
                            },
                            "required": ["agent", "task"]
                        }
                    }
                },
                "required": ["tasks"]
            }),
        },
    }
}

/// Background sub-agent tools. Jobs run on their own thread + runtime so the
/// orchestrator can keep inspecting or editing; interactive approvals cannot
/// be shown asynchronously, so any action that would prompt is declined.
pub fn async_delegate_tool_defs(plan_mode: bool) -> Vec<ToolDef> {
    let names: Vec<String> = all_roles()
        .into_iter()
        .filter(|r| !plan_mode || r.read_only)
        .map(|r| r.name)
        .collect();
    vec![
        ToolDef {
            r#type: "function",
            function: FunctionDef {
                name: Cow::Borrowed("async_delegate"),
                description: Cow::Borrowed(
                    "Start specialist sub-agent(s) in the background and return immediately \
                     with job ids (job_N). Poll with poll_subagent and stop with cancel_subagent. \
                     Background jobs cannot show interactive approval prompts: anything requiring \
                     approval is automatically declined (safe reads and auto-approved edits still \
                     run). Use synchronous delegate when a task needs shell commands or prompts. \
                     Not available while [limits] max_tokens/max_cost_usd ceilings are configured.",
                ),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "tasks": {
                            "type": "array",
                            "minItems": 1,
                            "maxItems": 4,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "agent": {
                                        "type": "string",
                                        "enum": names,
                                        "description": "Specialist to spawn"
                                    },
                                    "task": {
                                        "type": "string",
                                        "description": "Precise, self-contained instructions"
                                    }
                                },
                                "required": ["agent", "task"]
                            }
                        }
                    },
                    "required": ["tasks"]
                }),
            },
        },
        ToolDef {
            r#type: "function",
            function: FunctionDef {
                name: Cow::Borrowed("poll_subagent"),
                description: Cow::Borrowed("Check a background sub-agent job. Returns status (running/done/failed/cancelled), progress log tail, and the final report once finished. Completed jobs are reconciled into token usage, undo snapshots and post-edit hooks on first poll."),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "job_id": {"type": "string", "description": "Job id returned by async_delegate (e.g. job_1)"}
                    },
                    "required": ["job_id"]
                }),
            },
        },
        ToolDef {
            r#type: "function",
            function: FunctionDef {
                name: Cow::Borrowed("cancel_subagent"),
                description: Cow::Borrowed("Request cancellation of a running background sub-agent job. Cooperative cancellation stops it at the next round/stream step; poll with poll_subagent to confirm."),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "job_id": {"type": "string", "description": "Job id returned by async_delegate (e.g. job_1)"}
                    },
                    "required": ["job_id"]
                }),
            },
        },
    ]
}

#[derive(Debug, Deserialize)]
struct JobIdArgs {
    #[serde(alias = "id")]
    job_id: String,
}

pub fn parse_job_id(arguments: &str, tool: &str) -> anyhow::Result<String> {
    let parsed: JobIdArgs = serde_json::from_str(arguments)
        .map_err(|e| anyhow::anyhow!("invalid {tool} arguments: {e}"))?;
    let id = parsed.job_id.trim().to_string();
    anyhow::ensure!(!id.is_empty(), "{tool} needs a job_id");
    Ok(id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JobStatus {
    #[default]
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn label(self) -> &'static str {
        match self {
            JobStatus::Running => "running",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Default)]
pub struct JobShared {
    pub status: JobStatus,
    pub log: String,
    pub result: Option<SubAgentResult>,
}

const JOB_LOG_LIMIT: usize = 8 * 1024;

fn push_job_log(log: &mut String, chunk: &str) {
    if chunk.is_empty() {
        return;
    }
    log.push_str(chunk);
    if log.len() > JOB_LOG_LIMIT {
        let mut cut = log.len() - JOB_LOG_LIMIT;
        while cut < log.len() && !log.is_char_boundary(cut) {
            cut += 1;
        }
        *log = format!("[log trimmed]\n{}", &log[cut..]);
        // Avoid growing the trim marker on every append.
        if log.len() > JOB_LOG_LIMIT + 64 {
            let excess = log.len() - JOB_LOG_LIMIT;
            let mut cut = excess;
            while cut < log.len() && !log.is_char_boundary(cut) {
                cut += 1;
            }
            *log = log[cut..].to_string();
        }
    }
}

/// UI used inside a background job: records progress in the job log and
/// declines every interactive prompt (the main transcript cannot prompt).
struct JobUi {
    state: Arc<Mutex<JobShared>>,
    prefix: String,
}

impl JobUi {
    fn write(&mut self, text: &str) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        push_job_log(&mut st.log, text);
    }
}

impl UiSink for JobUi {
    fn on_event(&mut self, ev: AgentEvent) {
        let line = match ev {
            AgentEvent::Content(s) => s,
            AgentEvent::Reasoning(_) => return,
            AgentEvent::ToolStart { name, summary } => {
                format!("\n{}· {name}: {summary}\n", self.prefix)
            }
            AgentEvent::ToolOutput { .. } => return,
            AgentEvent::ToolDone {
                name, ok, preview, ..
            } => {
                let mark = if ok { "✓" } else { "✗" };
                let preview: String = preview.lines().next().unwrap_or("").chars().take(160).collect();
                format!("{}· {mark} {name}: {preview}\n", self.prefix)
            }
            AgentEvent::ToolEdit { name, files } => {
                let names: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
                format!("{}· {name} edited {}\n", self.prefix, names.join(", "))
            }
            AgentEvent::Notice(msg) => format!("\n{}! {msg}\n", self.prefix),
            AgentEvent::Usage(_) | AgentEvent::ContextEstimate(_) | AgentEvent::Todo(_) => return,
        };
        self.write(&line);
    }

    fn approve(&mut self, action: &crate::tools::Action, _danger: crate::tools::Danger) -> bool {
        self.write(&format!(
            "\n[approval declined — background job cannot prompt: {}]\n",
            action.describe()
        ));
        false
    }

    fn approve_mcp(&mut self, name: &str, _summary: &str) -> bool {
        self.write(&format!(
            "\n[approval declined — background job cannot prompt for MCP tool {name}]\n"
        ));
        false
    }

    fn fork(&mut self, prefix: &str) -> Box<dyn UiSink> {
        Box::new(JobUi {
            state: Arc::clone(&self.state),
            prefix: format!("{}[{prefix}] ", self.prefix),
        })
    }
}

/// One background sub-agent job owned by an Agent.
pub struct AsyncJob {
    pub id: String,
    pub agent: String,
    pub task: String,
    pub cancel: Arc<AtomicBool>,
    pub state: Arc<Mutex<JobShared>>,
    /// Token usage already charged to the parent.
    pub usage_applied: (u64, u64),
    /// Whether report/undo/hooks have been reconciled into the parent.
    pub result_applied: bool,
    pub cancelling: bool,
}

impl AsyncJob {
    pub fn status(&self) -> JobStatus {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .status
    }

    pub fn log_snapshot(&self) -> String {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .log
            .clone()
    }

    pub fn result_clone(&self) -> Option<SubAgentResult> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .result
            .clone()
    }

    pub fn is_finished(&self) -> bool {
        self.status() != JobStatus::Running
    }
}

static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

/// Spawn one specialist on a dedicated OS thread with its own current-thread
/// runtime. The job returns immediately; callers poll/cancel via `AsyncJob`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_async_job(
    client: ChatClient,
    model: String,
    cwd: PathBuf,
    mode: ApprovalMode,
    permissions: crate::permissions::Permissions,
    sandbox: crate::config::Sandbox,
    agent: String,
    task: String,
    budget: BudgetGuard,
) -> AsyncJob {
    let n = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
    let id = format!("job_{n}");
    let state = Arc::new(Mutex::new(JobShared::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let thread_state = Arc::clone(&state);
    let thread_cancel = Arc::clone(&cancel);
    let thread_agent = agent.clone();
    let thread_task = task.clone();
    let spawn_result = std::thread::Builder::new()
        .name(format!("subagent-{n}"))
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let mut st = thread_state.lock().unwrap_or_else(|p| p.into_inner());
                    st.status = JobStatus::Failed;
                    push_job_log(&mut st.log, &format!("failed to start runtime: {e}\n"));
                    return;
                }
            };
            let ui = Box::new(JobUi {
                state: Arc::clone(&thread_state),
                prefix: String::new(),
            });
            let result = rt.block_on(run_sub_agent(
                &client,
                &model,
                &cwd,
                mode,
                &permissions,
                &sandbox,
                &thread_agent,
                &thread_task,
                ui,
                Some(thread_cancel.as_ref()),
                budget,
            ));
            let status = if thread_cancel.load(Ordering::Relaxed) && !result.ok {
                JobStatus::Cancelled
            } else if result.ok {
                JobStatus::Done
            } else {
                JobStatus::Failed
            };
            let mut st = thread_state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = status;
            st.result = Some(result);
        });
    if let Err(e) = spawn_result {
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.status = JobStatus::Failed;
        push_job_log(&mut st.log, &format!("failed to spawn background thread: {e}\n"));
    }
    AsyncJob {
        id,
        agent,
        task,
        cancel,
        state,
        usage_applied: (0, 0),
        result_applied: false,
        cancelling: false,
    }
}

#[derive(Debug, Deserialize)]
struct DelegateTaskArgs {
    agent: String,
    task: String,
}

#[derive(Debug, Deserialize)]
struct DelegateArgs {
    tasks: Vec<DelegateTaskArgs>,
}

pub fn parse_delegate_args(arguments: &str) -> anyhow::Result<Vec<(String, String)>> {
    let parsed: DelegateArgs = serde_json::from_str(arguments)
        .map_err(|e| anyhow::anyhow!("invalid delegate arguments: {e}"))?;
    anyhow::ensure!(!parsed.tasks.is_empty(), "delegate needs at least one task");
    anyhow::ensure!(
        parsed.tasks.len() <= 4,
        "at most 4 concurrent delegates supported"
    );
    let known: Vec<String> = all_roles().into_iter().map(|r| r.name).collect();
    let mut out = Vec::with_capacity(parsed.tasks.len());
    for t in parsed.tasks {
        let spec = find_role(&t.agent).map(|r| r.name).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown agent '{}' — available: {}",
                t.agent,
                known.join(", ")
            )
        })?;
        anyhow::ensure!(!t.task.trim().is_empty(), "empty task for '{spec}'");
        out.push((spec, t.task));
    }
    Ok(out)
}

/// Filter the standard toolset down to what a role may touch.
pub fn toolset_for(spec: &Role) -> Vec<ToolDef> {
    crate::tools::tool_defs()
        .into_iter()
        .filter(|t| spec.allowed.iter().any(|a| a == t.function.name.as_ref()))
        .collect()
}

// ---------------------------------------------------------------------------
// Sub-agent execution loop
// ---------------------------------------------------------------------------

use crate::agent::{AgentEvent, ApprovalMode, UiSink};
use crate::api::{ChatClient, Message, StreamEvent};

/// Specialists get fewer rounds than the orchestrator.
pub const MAX_SUB_ROUNDS: usize = 10;

fn sub_system_prompt(cwd: &std::path::Path, spec: &Role) -> String {
    format!(
        "You are the '{}' specialist of the Laudacode coding team.\n\
         Working directory: {cwd}\nOS: {os}\n\n{}\n\nRules: stay strictly within your \
         assignment; inspect before editing; keep changes minimal; end with a short \
         report (findings / changes / next steps).",
        spec.name,
        spec.prompt,
        cwd = cwd.display(),
        os = std::env::consts::OS,
    )
}

/// One specialist's report plus the tokens it burned, so the orchestrator can
/// charge the delegation against `[limits]` instead of treating it as free.
#[derive(Debug, Default, Clone)]
pub struct SubAgentResult {
    /// Specialist name this result came from.
    pub agent: String,
    /// False when the sub-agent failed with an error/limit instead of finishing.
    pub ok: bool,
    pub report: String,
    /// (prompt, completion) tokens, including the round that failed — a
    /// sub-agent that errors out still cost money.
    pub usage: (u64, u64),
    /// Pre-images captured before each delegated write, so the parent can add
    /// them to `/undo` and run post-edit hooks/LSP on the touched files.
    pub mutations: Vec<Mutation>,
    /// Files successfully written/edited by the sub-agent.
    pub changed_files: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Mutation {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
}

/// Shared ceiling check for a delegation fan-out. Every sub-agent adds its own
/// round usage here, seeded with the parent's totals, so the aggregate cannot
/// outrun `[limits]` while `join_all` is still running.
#[derive(Clone)]
pub struct BudgetGuard {
    limits: crate::config::Limits,
    model: String,
    pricing: crate::config::Pricing,
    prompt: Arc<AtomicU64>,
    completion: Arc<AtomicU64>,
}

impl BudgetGuard {
    pub fn new(
        limits: &crate::config::Limits,
        model: &str,
        pricing: &crate::config::Pricing,
        prompt: u64,
        completion: u64,
    ) -> Self {
        Self {
            limits: limits.clone(),
            model: model.to_string(),
            pricing: pricing.clone(),
            prompt: Arc::new(AtomicU64::new(prompt)),
            completion: Arc::new(AtomicU64::new(completion)),
        }
    }

    pub fn add(&self, prompt: u64, completion: u64) {
        self.prompt.fetch_add(prompt, Ordering::Relaxed);
        self.completion.fetch_add(completion, Ordering::Relaxed);
    }

    /// A real ceiling is configured, so a concurrent fan-out could put more
    /// than one round in flight before any of them records its spend.
    pub fn has_ceiling(&self) -> bool {
        self.limits.max_tokens.is_some() || self.limits.max_cost_usd.is_some()
    }

    pub fn exceeded(&self) -> Option<String> {
        crate::budget::exceeded(
            &self.limits,
            &self.model,
            &self.pricing,
            self.prompt.load(Ordering::Relaxed),
            self.completion.load(Ordering::Relaxed),
        )
    }
}

/// Run one specialist to completion. Events stream through `ui` (already
/// prefixed by the caller's fork) so the main transcript shows sub-activity.
#[allow(clippy::too_many_arguments)]
pub async fn run_sub_agent(
    client: &ChatClient,
    model: &str,
    cwd: &std::path::Path,
    mode: ApprovalMode,
    permissions: &crate::permissions::Permissions,
    sandbox: &crate::config::Sandbox,
    spec_name: &str,
    task: &str,
    mut ui: Box<dyn UiSink>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    budget: BudgetGuard,
) -> SubAgentResult {
    let Some(spec) = find_role(spec_name) else {
        return SubAgentResult {
            agent: spec_name.to_string(),
            ok: false,
            report: format!("error: unknown agent '{spec_name}'"),
            usage: (0, 0),
            mutations: Vec::new(),
            changed_files: Vec::new(),
        };
    };
    let messages = vec![
        Message::system(sub_system_prompt(cwd, &spec)),
        Message::user(task.to_string()),
    ];
    // Accumulated across rounds; owned here so it survives an `Err` return.
    let mut usage = (0u64, 0u64);
    let mut mutations = Vec::new();
    let mut changed_files = Vec::new();
    let (report, ok) = match run_loop(
        client,
        model,
        cwd,
        mode,
        permissions,
        sandbox,
        &spec,
        messages,
        &mut ui,
        &mut usage,
        &budget,
        cancel,
        &mut mutations,
        &mut changed_files,
    )
    .await
    {
        Ok(report) => (report, true),
        Err(e) => (format!("[{spec_name} failed] {e:#}"), false),
    };
    SubAgentResult {
        agent: spec_name.to_string(),
        ok,
        report,
        usage,
        mutations,
        changed_files,
    }
}

/// Apply the orchestrator's permission/secret/role gate to one sub-agent tool.
/// `Err` means blocked outright; `Ok(false)` means the user declined a prompt.
fn check_action(
    action: &crate::tools::Action,
    spec: &Role,
    mode: ApprovalMode,
    permissions: &crate::permissions::Permissions,
    cwd: &std::path::Path,
    ui: &mut dyn UiSink,
) -> Result<bool, String> {
    use crate::permissions::Rule;
    use crate::tools::Danger;

    if !action.is_read_only() && (spec.read_only || mode == ApprovalMode::Suggest) {
        return Err(format!(
            "Blocked: '{}' would mutate state for the read-only {} role in this mode.",
            action.describe(),
            spec.name
        ));
    }

    let mut forced_ask = false;
    let mut rule_allows = false;
    let inputs = crate::agent::permission_inputs(action, cwd);
    for (tool, input) in &inputs {
        match permissions.resolve(tool, input) {
            Some(Rule::Deny) => {
                return Err(format!(
                    "Blocked by permission rule: {tool} '{input}' is denied in config."
                ))
            }
            Some(Rule::Ask) => forced_ask = true,
            Some(Rule::Allow) => rule_allows = true,
            None => {}
        }
    }
    let reads: Vec<String> = inputs
        .iter()
        .filter(|(tool, _)| *tool == "read")
        .map(|(_, input)| input.clone())
        .collect();
    if let Some(p) = permissions.secret_blocked(&reads) {
        return Err(format!(
            "Blocked: '{p}' is a protected secrets file (like .env* or \
             Laudacode's key store). Allow it explicitly in [permission.read] \
             if you really mean it."
        ));
    }

    let danger = action.danger(cwd);
    let full_auto_ok = mode == ApprovalMode::FullAuto && !action.asks_in_full_auto(cwd);
    Ok(if forced_ask {
        ui.approve(action, danger)
    } else if rule_allows && (danger != Danger::High || full_auto_ok) {
        true
    } else {
        match danger {
            Danger::Safe => true,
            Danger::High if full_auto_ok => true,
            // Edits follow BUILD; shell commands and process control need FULL AUTO.
            Danger::Moderate => {
                !spec.read_only
                    && if action.mutates_files() {
                        mode != ApprovalMode::Suggest
                    } else {
                        mode == ApprovalMode::FullAuto || ui.approve(action, danger)
                    }
            }
            Danger::High => ui.approve(action, danger),
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_loop(
    client: &ChatClient,
    model: &str,
    cwd: &std::path::Path,
    mode: ApprovalMode,
    permissions: &crate::permissions::Permissions,
    sandbox: &crate::config::Sandbox,
    spec: &Role,
    mut messages: Vec<Message>,
    ui: &mut Box<dyn UiSink>,
    usage: &mut (u64, u64),
    budget: &BudgetGuard,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mutations: &mut Vec<Mutation>,
    changed_files: &mut Vec<PathBuf>,
) -> anyhow::Result<String> {
    let tools = toolset_for(spec);
    for _round in 0..MAX_SUB_ROUNDS {
        if crate::agent::is_cancelled(cancel) {
            anyhow::bail!("interrupted by user");
        }
        if let Some(reason) = budget.exceeded() {
            anyhow::bail!(reason);
        }
        let turn = client
            .stream_chat(
                model,
                &messages,
                &tools,
                |ev| match ev {
                    StreamEvent::Content(s) => ui.on_event(AgentEvent::Content(s)),
                    StreamEvent::Reasoning(s) => ui.on_event(AgentEvent::Reasoning(s)),
                    StreamEvent::Usage(u) => ui.on_event(AgentEvent::Usage(u)),
                    StreamEvent::Notice(s) => ui.on_event(AgentEvent::Notice(s)),
                },
                cancel,
            )
            .await?;
        if let Some(u) = turn.usage {
            let prompt = u.billable_prompt();
            usage.0 = usage.0.saturating_add(prompt);
            usage.1 = usage.1.saturating_add(u.completion_tokens);
            budget.add(prompt, u.completion_tokens);
        }
        if let Some(reason) = budget.exceeded() {
            anyhow::bail!(reason);
        }
        if turn.tool_calls.is_empty() {
            if turn.content.trim().is_empty() {
                anyhow::bail!("empty reply");
            }
            return Ok(turn.content);
        }
        messages.push(crate::api::Message::assistant_with_tools(
            turn.tool_calls.clone(),
            if turn.content.is_empty() {
                None
            } else {
                Some(turn.content)
            },
        ));
        for tc in turn.tool_calls {
            if crate::agent::is_cancelled(cancel) {
                anyhow::bail!("interrupted by user");
            }
            // tool_name() strips provider namespaces (Gemini `default_api:`).
            let tool_name = tc.tool_name().to_string();
            // Toolset restriction is enforced again at execution time.
            if !spec.allowed.iter().any(|a| a == &tool_name) {
                messages.push(Message::tool_result(
                    &tc.id,
                    format!("blocked: '{tool_name}' is outside the {} role", spec.name),
                ));
                continue;
            }
            let action = crate::tools::parse_tool_action(&tool_name, &tc.function.arguments)
                .map_err(|e| e.context("parsing sub-agent tool call"))?;
            ui.on_event(AgentEvent::ToolStart {
                name: format!("{}/{tool_name}", spec.name),
                summary: action.describe(),
            });
            // Same policy as the orchestrator, including permission rules and
            // the secrets guard: a delegated specialist must not be a bypass.
            let result = match check_action(&action, spec, mode, permissions, cwd, ui.as_mut()) {
                Err(reason) => reason,
                Ok(false) => "User DECLINED this action.".to_string(),
                Ok(true) => {
                    if action.mutates_files() {
                        mutations.extend(
                            crate::agent::mutation_snapshots(cwd, &action)
                                .into_iter()
                                .map(|(path, before)| Mutation { path, before }),
                        );
                    }
                    let filter = |p: &std::path::Path| {
                        crate::agent::read_path_allowed(permissions, cwd, p)
                    };
                    let outcome = match &action {
                        crate::tools::Action::RunCommand { command } => {
                            crate::tools::run_shell_cancellable_with_sandbox(
                                command, cwd, cancel, sandbox,
                            )
                            .await
                            .map(|out| (out, Vec::new()))
                        }
                        crate::tools::Action::SemanticSearch { query, top_k } => {
                            crate::semantic::search(
                                client,
                                cwd,
                                query,
                                *top_k,
                                Some(&filter),
                                cancel,
                            )
                            .await
                            .map(|out| (out, Vec::new()))
                        }
                        _ => action
                            .perform_with_diff_filtered(cwd, cancel, Some(&filter))
                            .await,
                    };
                    match outcome {
                        Ok((out, files)) => {
                            if action.mutates_files() {
                                for p in crate::agent::mutation_paths(cwd, &action) {
                                    if !changed_files.contains(&p) {
                                        changed_files.push(p);
                                    }
                                }
                            }
                            if !files.is_empty() {
                                ui.on_event(AgentEvent::ToolEdit {
                                    name: format!("{}/{tool_name}", spec.name),
                                    files,
                                });
                            }
                            out
                        }
                        Err(e) => format!("Command failed: {e:#}"),
                    }
                }
            };
            ui.on_event(AgentEvent::ToolDone {
                name: format!("{}/{tool_name}", spec.name),
                ok: !result.starts_with("Command failed")
                    && !result.contains("DECLINED")
                    && !result.starts_with("blocked"),
                preview: result.chars().take(160).collect(),
                output: result.chars().take(8000).collect(),
            });
            messages.push(Message::tool_result(&tc.id, result));
        }
    }
    anyhow::bail!("sub-agent hit its round limit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_names_are_unique_and_known_tools_only() {
        let mut seen = std::collections::HashSet::new();
        for s in TEAM {
            assert!(seen.insert(s.name), "duplicate spec {}", s.name);
            let known: Vec<String> = crate::tools::tool_defs()
                .iter()
                .map(|t| t.function.name.to_string())
                .collect();
            for a in s.allowed {
                assert!(
                    known.iter().any(|k| k == a),
                    "{} allows unknown tool {}",
                    s.name,
                    a
                );
            }
        }
    }

    #[test]
    fn delegate_args_validate_names_counts_and_tasks() {
        let ok = parse_delegate_args(
            r#"{"tasks":[{"agent":"researcher","task":"find callers of foo"},{"agent":"coder","task":"fix it"}]}"#,
        )
        .unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!(ok[0].0, "researcher");

        assert!(
            get("RESEARCHER").is_some(),
            "name lookup is case-insensitive"
        );
        assert!(get("nope").is_none());

        let err = parse_delegate_args(r#"{"tasks":[{"agent":"ghost","task":"x"}]}"#)
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown agent 'ghost'"), "{err}");

        let empty = parse_delegate_args(r#"{"tasks":[{"agent":"planner","task":"  "}]}"#);
        assert!(empty.is_err());

        let too_many = parse_delegate_args(
            r#"{"tasks":[{"agent":"planner","task":"1"},{"agent":"planner","task":"2"},{"agent":"planner","task":"3"},{"agent":"planner","task":"4"},{"agent":"planner","task":"5"}]}"#,
        );
        assert!(too_many.is_err());
    }

    struct NoApprove;
    impl UiSink for NoApprove {
        fn on_event(&mut self, _: AgentEvent) {}
        fn approve(&mut self, _: &crate::tools::Action, _: crate::tools::Danger) -> bool {
            false
        }
        fn fork(&mut self, _: &str) -> Box<dyn UiSink> {
            Box::new(NoApprove)
        }
    }

    #[test]
    fn sub_agent_gate_cannot_bypass_rules_secrets_or_high() {
        let dir = std::env::temp_dir().join(format!("lc-subgate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let coder = find_role("coder").unwrap();
        let mut ui = NoApprove;
        let read_env = crate::tools::Action::ReadFile {
            path: ".env".into(),
            offset: None,
            limit: None,
        };

        let denied = crate::permissions::Permissions {
            read: Some(crate::permissions::PatternMap::from([(
                ".env".to_string(),
                crate::permissions::Rule::Deny,
            )])),
            ..Default::default()
        };
        let err = check_action(
            &read_env,
            &coder,
            ApprovalMode::FullAuto,
            &denied,
            &dir,
            &mut ui,
        )
        .unwrap_err();
        assert!(err.contains("denied"), "{err}");

        let err = check_action(
            &read_env,
            &coder,
            ApprovalMode::FullAuto,
            &crate::permissions::Permissions::default(),
            &dir,
            &mut ui,
        )
        .unwrap_err();
        assert!(err.contains("secrets file"), "{err}");

        let outside = crate::tools::Action::WriteFile {
            path: "../escape.txt".into(),
            content: "x".into(),
        };
        let allow_edits = crate::permissions::Permissions {
            edit: Some(crate::permissions::PatternMap::from([(
                "*".to_string(),
                crate::permissions::Rule::Allow,
            )])),
            ..Default::default()
        };
        assert_eq!(
            check_action(
                &outside,
                &coder,
                ApprovalMode::FullAuto,
                &allow_edits,
                &dir,
                &mut ui,
            ),
            Ok(false),
            "an allow rule must not bypass a High outside-workspace write"
        );

        let cmd = crate::tools::Action::RunCommand {
            command: "echo hi".into(),
        };
        assert_eq!(
            check_action(
                &cmd,
                &coder,
                ApprovalMode::AutoEdit,
                &crate::permissions::Permissions::default(),
                &dir,
                &mut ui,
            ),
            Ok(false),
            "BUILD must ask before a sub-agent shell command"
        );
        assert_eq!(
            check_action(
                &cmd,
                &coder,
                ApprovalMode::FullAuto,
                &crate::permissions::Permissions::default(),
                &dir,
                &mut ui,
            ),
            Ok(true),
            "FULL AUTO should allow a moderate command"
        );
        let outside_read = crate::tools::Action::ReadFile {
            path: "../outside.txt".into(),
            offset: None,
            limit: None,
        };
        assert_eq!(
            check_action(
                &outside_read,
                &coder,
                ApprovalMode::FullAuto,
                &crate::permissions::Permissions::default(),
                &dir,
                &mut ui,
            ),
            Ok(true),
            "FULL AUTO should auto-approve reads"
        );
        let dangerous = crate::tools::Action::RunCommand {
            command: "rm -rf /".into(),
        };
        assert_eq!(
            check_action(
                &dangerous,
                &coder,
                ApprovalMode::FullAuto,
                &crate::permissions::Permissions::default(),
                &dir,
                &mut ui,
            ),
            Ok(false),
            "FULL AUTO must still ask before a dangerous command"
        );

        let plan_write = crate::tools::Action::WriteFile {
            path: "x".into(),
            content: "x".into(),
        };
        let err = check_action(
            &plan_write,
            &coder,
            ApprovalMode::Suggest,
            &crate::permissions::Permissions::default(),
            &dir,
            &mut ui,
        )
        .unwrap_err();
        assert!(err.contains("read-only"), "{err}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn budget_guard_blocks_aggregate_delegated_spend() {
        let limits = crate::config::Limits {
            max_tokens: Some(100),
            ..Default::default()
        };
        let guard = BudgetGuard::new(
            &limits,
            "unknown-model",
            &crate::config::Pricing::default(),
            60,
            0,
        );
        assert!(guard.exceeded().is_none());
        guard.add(50, 0);
        assert!(guard.exceeded().unwrap().contains("token budget reached"));
    }

    #[test]
    fn toolsets_are_scoped_to_role() {
        let coder = find_role("coder").unwrap();
        let set = toolset_for(&coder);
        let names: Vec<String> = set.iter().map(|t| t.function.name.to_string()).collect();
        assert!(names.iter().any(|n| n == "apply_patch"));
        assert!(
            !names.iter().any(|n| n == "run_command"),
            "coder must not run commands"
        );

        let reviewer = find_role("reviewer").unwrap();
        let names: Vec<String> = toolset_for(&reviewer)
            .iter()
            .map(|t| t.function.name.to_string())
            .collect();
        assert!(names.iter().any(|n| n == "grep"));
        assert!(
            !names.iter().any(|n| n == "write_file"),
            "reviewer is read-only"
        );

        // Plan-mode schema hides mutating specialists from the enum.
        let def = delegate_tool_def(true);
        let raw = serde_json::to_value(&def).unwrap();
        let enums = raw["function"]["parameters"]["properties"]["tasks"]["items"]["properties"]
            ["agent"]["enum"]
            .as_array()
            .unwrap();
        assert!(!enums.iter().any(|v| v == "coder"), "{enums:?}");
        assert!(enums.iter().any(|v| v == "planner"));
    }

    #[test]
    fn async_job_schemas_filter_plan_roles_and_parse_ids() {
        let defs = async_delegate_tool_defs(true);
        let names: Vec<&str> = defs
            .iter()
            .map(|t| t.function.name.as_ref())
            .collect();
        assert_eq!(names, vec!["async_delegate", "poll_subagent", "cancel_subagent"]);
        let raw = serde_json::to_value(&defs[0]).unwrap();
        let enums = raw["function"]["parameters"]["properties"]["tasks"]["items"]["properties"]
            ["agent"]["enum"]
            .as_array()
            .unwrap();
        assert!(!enums.iter().any(|v| v == "coder"), "{enums:?}");
        assert!(enums.iter().any(|v| v == "researcher"));

        let all = serde_json::to_value(&async_delegate_tool_defs(false)[0]).unwrap();
        let all_enums = all["function"]["parameters"]["properties"]["tasks"]["items"]["properties"]
            ["agent"]["enum"]
            .as_array()
            .unwrap();
        assert!(all_enums.iter().any(|v| v == "coder"));

        assert_eq!(
            parse_job_id(r#"{"job_id":" job_3 "}"#, "poll_subagent").unwrap(),
            "job_3"
        );
        assert_eq!(
            parse_job_id(r#"{"id":"job_4"}"#, "cancel_subagent").unwrap(),
            "job_4"
        );
        assert!(parse_job_id(r#"{"job_id":"  "}"#, "poll_subagent").is_err());
        assert!(parse_job_id("not json", "poll_subagent").is_err());
    }

    #[test]
    fn job_log_trims_oldest_bytes_on_char_boundary() {
        let mut log = String::new();
        for i in 0..1000 {
            push_job_log(&mut log, &format!("line-{i}-é\n"));
        }
        assert!(log.len() <= JOB_LOG_LIMIT + 64, "{}", log.len());
        assert!(log.starts_with("[log trimmed]\n"), "{}", &log[..30]);
        assert!(log.is_char_boundary(log.len()));
    }
}
