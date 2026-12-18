use super::*;
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Contract {
    pub name: String,
    pub entry: bool,
    #[allow(dead_code)]
    pub hidden: bool,
    unique: bool,
    pub requires: BTreeSet<String>,
    pub provides: BTreeSet<String>,
    ports: BTreeMap<String, String>,
    required: Option<String>,
    legacy: Vec<String>,
}

pub static CONTRACTS: LazyLock<BTreeMap<String, Contract>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../web/workflow/contracts.json"))
        .expect("invalid node contracts")
});

fn context_provider(key: &str) -> &str {
    match key {
        "issues" => "query",
        _ => key,
    }
}

pub type Contexts<'a> = BTreeMap<&'a str, NodeContext>;

#[derive(Default, Debug, Serialize)]
pub struct NodeContext {
    pub input: BTreeSet<String>,
    pub output: BTreeSet<String>,
    // Missing inputs are reported against the consuming node, even when the
    // user connects a new branch several steps before it.
    needs: BTreeMap<String, String>,
    #[serde(skip)]
    pub order: usize,
    reachable: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct NodePolicy {
    pub tmm_approval: bool,
    pub tmm_chat: String,
    pub tmm_allowed: Vec<String>,
    pub blacklist: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_approval: Option<bool>,
}

impl NodePolicy {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.tmm_chat.is_empty()
                || self.tmm_chat.starts_with("g_")
                || self.tmm_chat.starts_with("s_"),
            "Agent 节点的 TMM 目标会话格式无效"
        );
        ensure!(
            self.tmm_allowed.len() <= 200
                && self
                    .tmm_allowed
                    .iter()
                    .all(|x| { !x.trim().is_empty() && x.len() <= 128 && !x.contains(',') }),
            "Agent 审批允许用户格式无效"
        );
        ensure!(
            self.blacklist.len() <= 50
                && self
                    .blacklist
                    .iter()
                    .all(|x| !x.trim().is_empty() && x.len() <= 200),
            "黑名单指令不能为空或超过 200 字节，最多 50 条"
        );
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub owner: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effort: String,
    #[serde(default, skip_serializing_if = "NodePolicy::is_empty")]
    pub policy: NodePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
}

impl Node {
    pub fn sync_source(&self) -> Option<&'static str> {
        match self.kind.as_str() {
            "tapdSync" => Some("tapd"),
            "jiraSync" => Some("jira"),
            _ => None,
        }
    }
}

impl NodePolicy {
    pub fn is_empty(&self) -> bool {
        !self.tmm_approval
            && self.tmm_chat.is_empty()
            && self.tmm_allowed.is_empty()
            && self.blacklist.is_empty()
            && self.merge_approval.is_none()
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Edge {
    pub source: String,
    pub target: String,
    pub port: String,
}
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
impl Graph {
    pub fn legacy(layout: &Value) -> Self {
        let mut g = Self::default();
        for (i, (kind, x, y)) in [
            ("timer", 0, 40),
            ("issue", 333, 8),
            ("condition", 715, 40),
            ("record", 1050, 0),
            ("skip", 1050, 184),
        ]
        .into_iter()
        .enumerate()
        {
            g.nodes.push(Node {
                id: kind.into(),
                kind: kind.into(),
                x: layout[i][0].as_f64().unwrap_or(x as f64),
                y: layout[i][1].as_f64().unwrap_or(y as f64),
                text: String::new(),
                owner: String::new(),
                agent: String::new(),
                model: String::new(),
                effort: String::new(),
                policy: NodePolicy::default(),
                timeout: None,
                parallel: false,
                cwd: String::new(),
            });
        }
        for (source, target, port) in [
            ("timer", "issue", "out"),
            ("issue", "condition", "out"),
            ("condition", "record", "yes"),
            ("condition", "skip", "no"),
        ] {
            g.edges.push(Edge {
                source: source.into(),
                target: target.into(),
                port: port.into(),
            });
        }
        g
    }
    pub fn has(&self, k: &str) -> bool {
        self.nodes.iter().any(|n| n.kind == k)
    }
    pub fn sends_to_im(&self) -> bool {
        self.has("send") || self.has("sendMessage")
    }
    pub fn uses_agent_defaults(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| n.kind == "repair" && n.model.trim().is_empty())
    }
    pub fn node(&self, id: &str) -> Result<&Node> {
        self.nodes.iter().find(|n| n.id == id).context("节点不存在")
    }
    pub fn next(&self, id: &str, port: &str) -> Option<String> {
        self.edges
            .iter()
            .find(|e| e.source == id && e.port == port)
            .map(|e| e.target.clone())
    }
    // Follow only paths leading to the requested input. An iterator's done
    // outlet also depends on the work performed by its each branch.
    pub fn upstream_scope(&self, target: &str) -> Result<BTreeSet<String>> {
        self.node(target)?;
        let mut scope = BTreeSet::new();
        let mut stack = vec![target.to_owned()];
        let mut bodies = vec![];
        while let Some(id) = stack.pop() {
            if !scope.insert(id.clone()) {
                continue;
            }
            for edge in self.edges.iter().filter(|edge| edge.target == id) {
                stack.push(edge.source.clone());
                if edge.port == "done" && let Some(body) = self.next(&edge.source, "each") {
                    bodies.push(body);
                }
            }
        }
        ensure!(scope.contains(&self.start()?), "触发器无法到达所选节点");
        while let Some(id) = bodies.pop() {
            if scope.insert(id.clone()) {
                bodies.extend(self.edges.iter().filter(|e| e.source == id).map(|e| e.target.clone()));
            }
        }
        scope.remove(target);
        Ok(scope)
    }

    pub fn start(&self) -> Result<String> {
        Ok(self
            .nodes
            .iter()
            .find(|n| n.kind == "timer")
            .context("请添加触发器")?
            .id
            .clone())
    }
    pub fn validate(&self, run: bool) -> Result<Contexts<'_>> {
        ensure!(
            self.nodes.len() <= 80 && self.edges.len() <= 100,
            "节点或连线过多"
        );
        let mut ids = HashSet::new();
        for n in &self.nodes {
            ensure!(
                n.cwd.is_empty() || n.kind == "bash",
                "仅 Bash 节点可指定工作目录"
            );
            ensure!(
                (n.agent.is_empty() && n.model.is_empty() && n.effort.is_empty())
                    || n.kind == "repair",
                "仅 Agent 开发节点可配置 Agent、模型与思考程度"
            );
            ensure!(
                n.agent.is_empty() || n.agent == "codex",
                "不支持的 Agent 工具"
            );
            ensure!(
                n.agent.len() <= 64 && n.model.len() <= 256 && n.effort.len() <= 32,
                "Agent、模型或思考程度配置无效"
            );
            if n.kind == "repair" {
                n.policy.validate()?;
            }
            if n.kind == "bash"
                && let Some(timeout) = n.timeout
            {
                ensure!(
                    (1..=bash::MAX_TIMEOUT_SECS).contains(&timeout),
                    "Bash 节点超时时间需为 1 到 {} 秒",
                    bash::MAX_TIMEOUT_SECS
                );
            }
            ensure!(
                CONTRACTS.contains_key(&n.kind)
                    && !n.id.is_empty()
                    && ids.insert(&n.id)
                    && n.text.len() < 8000
                    && n.owner.len() <= 128
                    && n.x.abs() < 100000.
                    && n.y.abs() < 100000.,
                "节点类型、标识或内容无效"
            );
        }
        for (kind, contract) in CONTRACTS.iter().filter(|(_, c)| c.unique) {
            ensure!(
                self.nodes.iter().filter(|n| n.kind == *kind).count() <= 1,
                "每条工作流最多有一个「{}」节点",
                contract.name
            );
        }
        let mut ports = HashSet::new();
        for e in &self.edges {
            let contract = &CONTRACTS[&self.node(&e.source)?.kind];
            ensure!(
                !CONTRACTS[&self.node(&e.target)?.kind].entry && ports.insert((&e.source, &e.port)),
                "触发器不接受输入，每个输出端口只能连接一次"
            );
            ensure!(
                contract.ports.contains_key(&e.port) || contract.legacy.contains(&e.port),
                "无效的输出端口"
            );
        }
        let contexts = self.contexts()?;
        if run {
            self.ensure_ready(&contexts)?;
        }
        Ok(contexts)
    }

    fn ensure_ready(&self, contexts: &Contexts) -> Result<()> {
        self.start()?;
        for n in &self.nodes {
            if let Some(error) = self.connection_errors(n, &contexts[n.id.as_str()]).first() {
                bail!("{}：{error}", CONTRACTS[&n.kind].name);
            }
        }
        Ok(())
    }

    // Each execution follows a single branch. At a join only the intersection
    // of all incoming outputs is guaranteed, regardless of node storage order.
    pub fn contexts(&self) -> Result<Contexts<'_>> {
        let mut remaining: BTreeMap<_, usize> =
            self.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
        for e in &self.edges {
            *remaining.get_mut(e.target.as_str()).context("节点不存在")? += 1;
        }
        let mut ready: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| remaining[n.id.as_str()] == 0)
            .collect();
        let mut result: BTreeMap<&str, NodeContext> = BTreeMap::new();
        let mut ordered = Vec::new();
        while let Some(n) = ready.pop() {
            let contract = CONTRACTS.get(&n.kind).context("未知节点类型")?;
            let mut parents = self.edges.iter().filter(|e| e.target == n.id).map(|e| {
                let parent = &result[e.source.as_str()];
                let source = self.node(&e.source).expect("validated edge source");
                let mut output = parent.output.clone();
                if source.kind == "iterator" && e.port == "done" {
                    output.remove("iteration");
                    output.insert("iterationSummary".into());
                }
                (output, parent.reachable)
            });
            let mut ctx = NodeContext::default();
            if let Some(first) = parents.next() {
                ctx.input = first.0;
                ctx.reachable = first.1;
                for parent in parents {
                    ctx.input.retain(|key| parent.0.contains(key));
                    ctx.reachable &= parent.1;
                }
            } else {
                ctx.reachable = contract.entry;
            }
            ctx.output = ctx.input.union(&contract.provides).cloned().collect();
            ctx.order = ordered.len();
            ordered.push(n);
            result.insert(n.id.as_str(), ctx);
            for e in self.edges.iter().filter(|e| e.source == n.id) {
                let count = remaining.get_mut(e.target.as_str()).unwrap();
                *count -= 1;
                if *count == 0 {
                    ready.push(self.node(&e.target)?);
                }
            }
        }
        ensure!(result.len() == self.nodes.len(), "不能形成循环连线");
        // Propagate downstream requirements back to each input, stopping at
        // the step that provides the data. This also covers indirect bypasses.
        for n in ordered.into_iter().rev() {
            let contract = &CONTRACTS[&n.kind];
            let mut needs = BTreeMap::new();
            for e in self.edges.iter().filter(|e| e.source == n.id) {
                for (key, consumer) in &result[e.target.as_str()].needs {
                    if !contract.provides.contains(key) {
                        needs.insert(key.clone(), consumer.clone());
                    }
                }
            }
            for key in &contract.requires {
                needs.insert(key.clone(), n.kind.clone());
            }
            result.get_mut(n.id.as_str()).unwrap().needs = needs;
        }
        Ok(result)
    }

    fn connection_errors(&self, n: &Node, ctx: &NodeContext) -> Vec<String> {
        let mut errors = Vec::new();
        let contract = &CONTRACTS[&n.kind];
        if !ctx.reachable {
            errors.push(if self.edges.iter().any(|e| e.target == n.id) {
                "上游未连接触发器".into()
            } else {
                "请连接前置节点".into()
            });
        } else {
            for kind in contract.requires.difference(&ctx.input) {
                let provider = context_provider(kind);
                errors.push(format!(
                    "每条上游路径都需先经过「{}」",
                    CONTRACTS[provider].name
                ));
            }
        }
        if let Some(port) = &contract.required
            && self.next(&n.id, port).is_none()
        {
            errors.push(format!("请连接「{}」出口", contract.ports[port]));
        }
        errors
    }
}

pub struct Report<'a> {
    pub contexts: Contexts<'a>,
    pub errors: BTreeMap<String, Vec<Value>>,
    pub ready: Result<()>,
}

fn workflow_call_targets(graph: &Graph) -> Vec<String> {
    graph
        .nodes
        .iter()
        .filter(|node| node.kind == "workflow")
        .filter_map(|node| schema::parse_workflow_call(&node.text).ok())
        .map(|config| config.workflow_uid)
        .collect()
}

fn workflow_reaches(works: &[Work], from: &str, goal: &str) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![from.to_owned()];
    while let Some(uid) = stack.pop() {
        if uid == goal {
            return true;
        }
        if !seen.insert(uid.clone()) {
            continue;
        }
        if let Some(work) = works.iter().find(|work| work.uid == uid) {
            stack.extend(workflow_call_targets(&work.graph));
        }
    }
    false
}

impl Data {
    #[cfg(test)]
    pub fn problems(&self, w: &Work, root: &Path) -> BTreeMap<String, Vec<Value>> {
        self.report(w, root).errors
    }

    // Draft validation is deliberately non-fatal: report every missing prerequisite at its node.
    pub fn report<'a>(&self, w: &'a Work, root: &Path) -> Report<'a> {
        let g = &w.graph;
        let f = &w.flow;
        let mut issues = BTreeMap::new();
        let (contexts, mut ready) = match g.validate(false) {
            Ok(ctx) => {
                let ready = g.ensure_ready(&ctx);
                (ctx, ready)
            }
            Err(err) => (Contexts::new(), Err(err)),
        };
        for n in &g.nodes {
            let mut errors = vec![];
            let mut add = |message: &str, to: &str| errors.push(json!({"message":message,"to":to}));
            if let Some(ctx) = contexts.get(n.id.as_str()) {
                for message in g.connection_errors(n, ctx) {
                    add(&message, "");
                }
            } else {
                add("请检查节点类型和连线", "");
            }
            match n.kind.as_str() {
                "issue" => {
                    if !self.apps.contains_key(&f.source) {
                        add(
                            &format!("未连接 {}，去连接", f.source.to_uppercase()),
                            &f.source,
                        );
                    }
                    if f.mode != "new" && f.actionable.is_empty() {
                        add("请选择待处理状态", "edit");
                    }
                    if f.source == "jira"
                        && (f.issue_type.is_empty()
                            || !f.issue_type.bytes().all(|b| b.is_ascii_digit()))
                    {
                        add("请选择 Jira 缺陷类型", "edit");
                    }
                }
                "tapdSync" | "jiraSync" => {
                    let source = n.sync_source().unwrap();
                    if !self.apps.contains_key(source) {
                        add(&format!("未连接 {}", source.to_uppercase()), source);
                    }
                    if !key(source, &n.text).is_ok_and(|k| self.projects.contains_key(&k)) {
                        add("请选择该来源已绑定的看板项目", "edit");
                    }
                }
                "pull" => {
                    if !self.apps.contains_key(&f.source) {
                        add(
                            &format!("未连接 {}，去连接", f.source.to_uppercase()),
                            &f.source,
                        );
                    }
                    if f.project.is_empty() {
                        add("请选择已绑定的看板项目", "edit");
                    } else if !self
                        .projects
                        .contains_key(&format!("{}/{}", f.source, f.project))
                    {
                        add("项目未绑定，去选择", "project");
                    }
                }
                "stats" => {
                    if !self.projects.contains_key(&format!("{}/{}", f.source, f.project)) {
                        add("请选择已绑定的看板项目", "edit");
                    }
                    if !matches!(n.text.as_str(), "" | "today" | "yesterday" | "week") {
                        add("请选择有效的统计周期", "edit");
                    }
                }
                "query" => {
                    if f.project.is_empty() {
                        add("请选择已绑定的看板项目", "edit");
                    } else if !self
                        .projects
                        .contains_key(&format!("{}/{}", f.source, f.project))
                    {
                        add("项目未绑定，去选择", "project");
                    }
                    match schema::parse_query_config(&n.text) {
                        Ok(config) => {
                            if config.scope.starts_with("pulled_")
                                && !contexts
                                    .get(n.id.as_str())
                                    .is_some_and(|ctx| ctx.input.contains("pull"))
                            {
                                add("选择本次拉取范围时，需先连接事项拉取节点", "edit");
                            }
                        }
                        Err(error) => add(&error.to_string(), "edit"),
                    }
                }
                "send" | "sendMessage" => {
                    if let Some(b) = self.apps.get("im") {
                        let valid = if n.kind == "sendMessage" {
                            messages::model(&n.text, &b.account).map(|_| ())
                        } else {
                            cards::model(&n.text, &b.account).map(|_| ())
                        };
                        if let Err(e) = valid {
                            add(&e.to_string(), "edit");
                        }
                    } else {
                        add("未连接 TMM，去连接", "im");
                    }
                }
                "repair" => {
                    let agent = if n.agent.trim().is_empty() {
                        "codex"
                    } else {
                        n.agent.trim()
                    };
                    let uses_default =
                        n.model.trim().is_empty() && self.apps.get(agent).is_none_or(|b| b.model.is_empty());
                    if uses_default {
                        add("请选择模型，或在应用中设置默认模型", "edit");
                    }
                    if n.policy.tmm_approval {
                        if n.policy.tmm_chat.is_empty() {
                            add("开启 TMM 审批后请选择独立审批会话", "edit");
                        }
                        if !self.apps.contains_key("im") {
                            add("未连接 TMM，去连接", "im");
                        }
                    }
                }
                "transition" if n.text.trim().is_empty() => add("请选择目标状态", "edit"),
                "note" if n.text.trim().is_empty() => add("请填写备注内容", "edit"),
                "ai" | "http" => {
                    if let Err(error) = actions::validate(&n.kind, &n.text) {
                        add(&error.to_string(), "edit");
                    }
                }
                "condition" => {
                    if let Err(error) = schema::validate_rules(&n.text) {
                        add(&error.to_string(), "edit");
                    }
                }
                "bash" => {
                    if n.text.trim().is_empty() {
                        add("请填写要执行的 Bash 命令", "edit");
                    }
                    if self.command_directory(f, root, &n.cwd).is_err() {
                        add("工作目录无效，请重新选择", "edit");
                    }
                }
                "iterator" => {
                    let expr = n.text.trim().trim_matches(|c| c == '{' || c == '}');
                    if !expr.is_empty()
                        && let Err(error) = schema::validate_expr(expr)
                    {
                        add(&error.to_string(), "edit");
                    }
                }
                "set" => {
                    if let Err(error) = schema::parse_assignments(&n.text) {
                        add(&error.to_string(), "edit");
                    }
                }
                "workflow" => match schema::parse_workflow_call(&n.text) {
                    Ok(config) => {
                        if config.workflow_uid == w.uid {
                            add("工作流不能调用自身", "edit");
                        } else if !self
                            .works
                            .iter()
                            .any(|item| item.uid == config.workflow_uid)
                        {
                            add("被调用的工作流不存在", "edit");
                        } else if workflow_reaches(&self.works, &config.workflow_uid, &w.uid) {
                            add("不能形成循环工作流调用", "edit");
                        }
                    }
                    Err(error) => add(&error.to_string(), "edit"),
                },
                _ => {}
            }
            if matches!(n.kind.as_str(), "issue" | "transition" | "repair")
                && self.bound(f, root).is_err()
            {
                if f.project.is_empty() {
                    add("请选择已绑定的看板项目", "edit");
                } else {
                    add("未绑定有效目录，去选择", "project");
                }
            }
            if let Some(first) = errors.first() {
                if ready.is_ok() {
                    ready = Err(anyhow::anyhow!(
                        "{}",
                        first["message"].as_str().unwrap_or("请检查工作流配置")
                    ));
                }
                issues.insert(n.id.clone(), errors);
            }
        }
        Report {
            contexts,
            errors: issues,
            ready,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(nodes: &[(&str, &str)], edges: &[(&str, &str, &str)]) -> Graph {
        Graph {
            nodes: nodes
                .iter()
                .map(|(id, kind)| {
                    serde_json::from_value(json!({"id":id,"kind":kind,"x":0,"y":0})).unwrap()
                })
                .collect(),
            edges: edges
                .iter()
                .map(|&(source, port, target)| Edge {
                    source: source.into(),
                    port: port.into(),
                    target: target.into(),
                })
                .collect(),
        }
    }

    #[test]
    fn iterator_exposes_loop_data_only_on_each_branch() {
        let g = graph(
            &[
                ("t", "timer"),
                ("i", "issue"),
                ("it", "iterator"),
                ("body", "record"),
                ("done", "record"),
            ],
            &[
                ("t", "out", "i"),
                ("i", "out", "it"),
                ("it", "each", "body"),
                ("it", "done", "done"),
            ],
        );
        let contexts = g.contexts().unwrap();
        assert!(!contexts["it"].input.contains("iteration"));
        assert!(contexts["body"].input.contains("iteration"));
        assert!(!contexts["done"].input.contains("iteration"));
    }

    #[test]
    fn contracts_cover_all_ports_and_context_providers() {
        for contract in CONTRACTS.values() {
            if let Some(port) = &contract.required {
                assert!(contract.ports.contains_key(port));
            }
            for key in contract.requires.union(&contract.provides) {
                if !matches!(
                    key.as_str(),
                    "iteration" | "workflowCall" | "card" | "send"
                ) {
                    let provider = context_provider(key);
                    assert!(!CONTRACTS[provider].hidden);
                    assert!(CONTRACTS[provider].provides.contains(key));
                }
            }
        }
    }

    #[test]
    fn every_output_port_can_feed_send_or_bash() {
        for (source, contract) in CONTRACTS.iter() {
            for port in contract.ports.keys() {
                for target in ["send", "sendMessage", "bash"] {
                    let g = graph(
                        &[("from", source), ("to", target)],
                        &[("from", port.as_str(), "to")],
                    );
                    g.validate(false).unwrap();
                }
            }
        }
    }

    #[test]
    fn issue_context_survives_intermediate_nodes_and_joins() {
        let mut g = graph(
            &[
                ("end", "transition"),
                ("s", "send"),
                ("b", "bash"),
                ("i", "issue"),
                ("t", "timer"),
            ],
            &[
                ("t", "out", "i"),
                ("i", "out", "b"),
                ("b", "yes", "s"),
                ("b", "no", "s"),
                ("s", "out", "end"),
            ],
        );
        let contexts = g.validate(true).unwrap();
        assert!(contexts["end"].input.contains("issues"));
        assert!(contexts["end"].input.contains("bash"));
        assert_eq!(contexts["s"].needs["issues"], "transition");
        assert!(contexts["i"].needs.is_empty());

        // A bypass on just one branch removes the guarantee at the join.
        g.edges[0].target = "b".into();
        g.edges[1].target = "s".into();
        g.edges[2].target = "i".into();
        let contexts = g.validate(false).unwrap();
        assert!(!contexts["end"].input.contains("issues"));
        assert!(contexts["end"].input.contains("bash"));
        assert!(
            g.validate(true)
                .unwrap_err()
                .to_string()
                .contains("查库筛选")
        );
        let work = Work {
            graph: g,
            ..Default::default()
        };
        let errors = Data::default().problems(&work, Path::new("."));
        assert!(
            errors["end"][0]["message"]
                .as_str()
                .unwrap()
                .contains("查库筛选")
        );
        let card = json!({"title":"{workflow.name}", "html":"<p>{bash.stdout}</p>"}).to_string();
        let info = schema::preview(&work, Some("s"), None, Some(&card), None).unwrap();
        assert!(info["inputs"]["data"].get("issue").is_none());
        assert!(
            info["inputs"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["availability"] != "issues")
        );
        assert!(info["card"]["html"].as_str().unwrap().contains("检查通过"));
    }

    #[test]
    fn only_issue_consumers_require_a_scan() {
        for kind in ["transition", "repair"] {
            let mut g = graph(
                &[("t", "timer"), ("s", "send"), ("n", kind)],
                &[("t", "out", "s"), ("s", "out", "n")],
            );
            assert!(
                g.validate(true)
                    .unwrap_err()
                    .to_string()
                    .contains("查库筛选")
            );
            g.nodes[2].kind = "send".into();
            g.validate(true).unwrap();
        }
    }

    #[test]
    fn missing_required_exit_blocks_run_and_is_reported_in_draft() {
        let g = graph(
            &[("t", "timer"), ("b", "bash"), ("s", "send")],
            &[("t", "out", "b"), ("b", "no", "s")],
        );
        g.validate(false).unwrap();
        assert!(g.validate(true).unwrap_err().to_string().contains("成功"));
        let w = Work {
            graph: g,
            ..Default::default()
        };
        let report = Data::default().report(&w, Path::new("."));
        assert!(
            report.errors["b"][0]["message"]
                .as_str()
                .unwrap()
                .contains("成功")
        );
        assert!(report.ready.is_err());
    }

    #[test]
    fn send_accepts_trigger_but_still_requires_tmm_binding() {
        let mut g = Graph {
            nodes: vec![
                serde_json::from_value(json!({"id":"t","kind":"timer","x":0,"y":0,"text":""}))
                    .unwrap(),
                serde_json::from_value(json!({"id":"s","kind":"send","x":0,"y":0,"text":"{}"}))
                    .unwrap(),
            ],
            edges: vec![Edge {
                source: "t".into(),
                target: "s".into(),
                port: "out".into(),
            }],
        };
        g.validate(true).unwrap();
        let direct = Work {
            graph: g.clone(),
            ..Default::default()
        };
        let problems = Data::default().problems(&direct, Path::new("."));
        assert_eq!(problems["s"].len(), 1);
        assert_eq!(problems["s"][0]["to"], "im");
        g.nodes.insert(
            1,
            serde_json::from_value(json!({"id":"i","kind":"issue","x":0,"y":0,"text":""})).unwrap(),
        );
        g.edges = vec![
            Edge {
                source: "t".into(),
                target: "i".into(),
                port: "out".into(),
            },
            Edge {
                source: "i".into(),
                target: "s".into(),
                port: "out".into(),
            },
        ];
        g.validate(true).unwrap();
        let work = Work {
            graph: g,
            ..Default::default()
        };
        let mut data = Data::default();
        data.apps.insert(
            "tapd".into(),
            Binding {
                info: "项目 45336192 可访问".into(),
                ..Default::default()
            },
        );
        let issues = data.problems(&work, Path::new("."));
        assert!(
            issues["s"]
                .iter()
                .any(|v| v["message"].as_str().unwrap_or("").contains("TMM"))
        );
        assert!(
            issues["i"]
                .iter()
                .any(|v| v["message"].as_str().unwrap_or("").contains("目录"))
        );
    }

    #[test]
    fn check_node_can_feed_send_without_issue_scan() {
        let g: Graph = serde_json::from_value(json!({
            "nodes": [
                {"id":"t","kind":"timer","x":0,"y":0,"text":""},
                {"id":"c","kind":"check","x":0,"y":0,"text":""},
                {"id":"s","kind":"send","x":0,"y":0,"text":"{}"}
            ],
            "edges": [
                {"source":"t","target":"c","port":"out"},
                {"source":"c","target":"s","port":"no"}
            ]
        }))
        .unwrap();
        g.validate(true).unwrap();
        let work = Work {
            graph: g,
            ..Default::default()
        };
        let data = Data::default();
        let issues = data.problems(&work, Path::new("."));
        assert!(!issues.contains_key("t"));
        assert!(!issues.contains_key("c"));
        assert!(
            issues["s"]
                .iter()
                .any(|v| v["message"].as_str().unwrap_or("").contains("TMM"))
        );
    }

    #[test]
    fn transition_node_round_trips_optional_owner() {
        let node: Node = serde_json::from_value(json!({
            "id":"s","kind":"transition","x":0,"y":0,"text":"resolved","owner":"郭俊宏"
        }))
        .unwrap();
        assert_eq!(node.owner, "郭俊宏");
        let saved = serde_json::to_value(&node).unwrap();
        assert_eq!(saved["owner"], "郭俊宏");
        let legacy: Node = serde_json::from_value(json!({
            "id":"s2","kind":"transition","x":0,"y":0,"text":"resolved"
        }))
        .unwrap();
        assert!(legacy.owner.is_empty());
        assert!(
            serde_json::to_value(&legacy)
                .unwrap()
                .get("owner")
                .is_none()
        );
    }

    #[test]
    fn prompt_node_does_not_require_an_agent_tool() {
        let g = graph(
            &[("t", "timer"), ("i", "issue"), ("p", "prompt"), ("r", "record")],
            &[
                ("t", "out", "i"),
                ("i", "out", "p"),
                ("p", "out", "r"),
            ],
        );
        let work = Work {
            flow: Flow {
                source: "tapd".into(),
                project: "P1".into(),
                ..Default::default()
            },
            graph: g,
            ..Default::default()
        };
        let mut data = Data::default();
        data.apps.insert("tapd".into(), Binding::default());
        let problems = data.problems(&work, Path::new("."));
        assert!(!problems.contains_key("p"));
        assert!(problems.get("p").is_none());
    }

    #[test]
    fn repair_node_uses_its_own_agent_config_before_app_defaults() {
        let build = |agent: &str, model: &str| {
            let mut g = graph(
                &[("t", "timer"), ("i", "issue"), ("r", "repair"), ("d", "record")],
                &[
                    ("t", "out", "i"),
                    ("i", "out", "r"),
                    ("r", "yes", "d"),
                ],
            );
            g.nodes[2].agent = agent.into();
            g.nodes[2].model = model.into();
            g.nodes[2].effort = "high".into();
            let work = Work {
                flow: Flow {
                    source: "tapd".into(),
                    project: "P1".into(),
                    ..Default::default()
                },
                graph: g,
                ..Default::default()
            };
            let mut data = Data::default();
            data.apps.insert("tapd".into(), Binding::default());
            data.problems(&work, Path::new("."))
        };
        let explicit = build("codex", "deepseek-flash");
        assert!(explicit["r"]
            .iter()
            .all(|item| !item["message"].as_str().unwrap_or("").contains("模型")));
        let inherited = build("", "");
        assert!(inherited["r"].iter().any(|item| {
            item["message"]
                .as_str()
                .unwrap_or("")
                .contains("请选择模型")
        }));
        assert!(inherited["r"].iter().all(|item| item["to"] != "codex"));
    }

    #[test]
    fn only_nodes_without_explicit_model_follow_global_defaults() {
        let mut g = graph(
            &[("t", "timer"), ("i", "issue"), ("r", "repair"), ("d", "record")],
            &[
                ("t", "out", "i"),
                ("i", "out", "r"),
                ("r", "yes", "d"),
            ],
        );
        g.nodes[2].model = "deepseek-flash".into();
        assert!(!g.uses_agent_defaults());
        g.nodes[2].model.clear();
        assert!(g.uses_agent_defaults());
    }

    #[test]
    fn agent_config_is_limited_to_repair_nodes() {
        let mut g = graph(&[("t", "timer"), ("p", "prompt")], &[("t", "out", "p")]);
        g.nodes[1].model = "deepseek-flash".into();
        assert!(
            g.validate(false)
                .unwrap_err()
                .to_string()
                .contains("仅 Agent 开发节点")
        );
        let mut g = graph(
            &[("t", "timer"), ("i", "issue"), ("r", "repair")],
            &[("t", "out", "i"), ("i", "out", "r")],
        );
        g.nodes[2].agent = "other".into();
        assert!(
            g.validate(false)
                .unwrap_err()
                .to_string()
                .contains("不支持的 Agent")
        );
    }

    #[test]
    fn bash_node_validates_branches_timeout_and_command() {
        let mut node: Node = serde_json::from_value(json!({
            "id":"sh",
            "kind":"bash",
            "x":0,
            "y":0,
            "text":"printf ok",
            "timeout":60
        }))
        .unwrap();
        assert_eq!(node.timeout, Some(60));
        let mut graph = Graph {
            nodes: vec![
                serde_json::from_value(json!({"id":"t","kind":"timer","x":0,"y":0})).unwrap(),
                node.clone(),
                serde_json::from_value(json!({"id":"r","kind":"record","x":0,"y":0})).unwrap(),
            ],
            edges: vec![
                Edge {
                    source: "t".into(),
                    target: "sh".into(),
                    port: "out".into(),
                },
                Edge {
                    source: "sh".into(),
                    target: "r".into(),
                    port: "yes".into(),
                },
            ],
        };
        graph.validate(true).unwrap();
        node.timeout = Some(601);
        graph.nodes[1] = node;
        assert!(
            graph
                .validate(false)
                .unwrap_err()
                .to_string()
                .contains("超时时间")
        );
        graph.nodes[1].timeout = Some(60);
        graph.nodes[1].text.clear();
        let work = Work {
            graph,
            ..Default::default()
        };
        let issues = Data::default().problems(&work, Path::new("."));
        assert!(
            issues["sh"]
                .iter()
                .any(|item| item["message"].as_str().unwrap_or("").contains("Bash 命令"))
        );
    }
}
