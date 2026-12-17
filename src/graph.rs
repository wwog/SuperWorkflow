use super::*;
use std::collections::HashSet;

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
    #[serde(default, skip_serializing_if = "NodePolicy::is_empty")]
    pub policy: NodePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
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
                policy: NodePolicy::default(),
                timeout: None,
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
    pub fn node(&self, id: &str) -> Result<&Node> {
        self.nodes.iter().find(|n| n.id == id).context("节点不存在")
    }
    pub fn next(&self, id: &str, port: &str) -> Option<String> {
        self.edges
            .iter()
            .find(|e| e.source == id && e.port == port)
            .map(|e| e.target.clone())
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
    pub fn validate(&self, run: bool) -> Result<()> {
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
                matches!(
                    n.kind.as_str(),
                    "timer"
                        | "send"
                        | "issue"
                        | "condition"
                        | "check"
                        | "approval"
                        | "transition"
                        | "repair"
                        | "record"
                        | "skip"
                        | "note"
                        | "prompt"
                        | "bash"
                ) && !n.id.is_empty()
                    && ids.insert(&n.id)
                    && n.text.len() < 8000
                    && n.owner.len() <= 128
                    && n.x.abs() < 100000.
                    && n.y.abs() < 100000.,
                "节点类型、标识或内容无效"
            );
        }
        for k in ["timer", "issue", "repair"] {
            ensure!(
                self.nodes.iter().filter(|n| n.kind == k).count() <= 1,
                "每条工作流最多有一个触发器、一个缺陷来源和一个修复节点"
            );
        }
        let mut ports = HashSet::new();
        for e in &self.edges {
            let n = self.node(&e.source)?;
            ensure!(
                self.node(&e.target)?.kind != "timer" && ports.insert((&e.source, &e.port)),
                "触发器不接受输入，每个输出端口只能连接一次"
            );
            ensure!(
                match n.kind.as_str() {
                    "condition" | "check" => matches!(e.port.as_str(), "yes" | "no"),
                    "repair" => matches!(e.port.as_str(), "yes" | "no" | "out"),
                    "bash" => matches!(e.port.as_str(), "yes" | "no"),
                    "approval" => e.port == "yes",
                    "skip" => false,
                    _ => e.port == "out",
                },
                "无效的输出端口"
            );
        }
        let mut indegree: BTreeMap<_, usize> = self.nodes.iter().map(|n| (&n.id, 0)).collect();
        for e in &self.edges {
            *indegree.get_mut(&e.target).unwrap() += 1;
        }
        let mut pending: Vec<_> = indegree
            .iter()
            .filter(|(_, v)| **v == 0)
            .map(|(&id, _)| id)
            .collect();
        if run {
            ensure!(
                pending.len() == 1 && *pending[0] == self.start()? && self.nodes.len() > 1,
                "请连接所有节点，并保留一个触发器"
            );
        }
        let mut seen = 0;
        let mut sourced = BTreeMap::new();
        let mut contextual = BTreeMap::new();
        while let Some(id) = pending.pop() {
            seen += 1;
            let n = self.node(id)?;
            let input = sourced.get(id).copied().unwrap_or(false);
            let context = contextual.get(id).copied().unwrap_or(false);
            if run
                && matches!(
                    n.kind.as_str(),
                    "condition" | "transition" | "repair" | "prompt"
                )
            {
                ensure!(
                    input,
                    "判断、流转、提示词与修复节点的每条输入路径都需要先读取缺陷"
                );
            }
            if run && n.kind == "send" {
                ensure!(context, "发送节点的每条输入路径都需要先读取缺陷或执行自检");
            }
            if run && matches!(n.kind.as_str(), "condition" | "approval" | "bash") {
                ensure!(
                    self.next(id, "yes").is_some(),
                    if n.kind == "bash" {
                        "请连接 Bash 节点的成功出口"
                    } else {
                        "请连接条件或审批节点的「是」出口"
                    }
                );
            }
            for e in self.edges.iter().filter(|e| &e.source == id) {
                let ok = input || n.kind == "issue";
                sourced
                    .entry(&e.target)
                    .and_modify(|x| *x &= ok)
                    .or_insert(ok);
                let has_context = context || matches!(n.kind.as_str(), "issue" | "check");
                contextual
                    .entry(&e.target)
                    .and_modify(|x| *x &= has_context)
                    .or_insert(has_context);
                let count = indegree.get_mut(&e.target).unwrap();
                *count -= 1;
                if *count == 0 {
                    pending.push(&e.target)
                }
            }
        }
        ensure!(seen == self.nodes.len(), "不能形成循环连线");
        Ok(())
    }
}

impl Data {
    // Draft validation is deliberately non-fatal: report every missing prerequisite at its node.
    pub fn problems(&self, w: &Work, root: &Path) -> BTreeMap<String, Vec<Value>> {
        let g = &w.graph;
        let f = &w.flow;
        let mut issues = BTreeMap::new();
        let mut reached = HashSet::new();
        let mut sourced = HashSet::new();
        let mut contextual = HashSet::new();
        for _ in 0..g.nodes.len() {
            for n in &g.nodes {
                let inputs: Vec<_> = g.edges.iter().filter(|e| e.target == n.id).collect();
                if n.kind == "timer"
                    || (!inputs.is_empty() && inputs.iter().all(|e| reached.contains(&e.source)))
                {
                    reached.insert(n.id.clone());
                    if n.kind == "issue"
                        || (!inputs.is_empty()
                            && inputs.iter().all(|e| sourced.contains(&e.source)))
                    {
                        sourced.insert(n.id.clone());
                    }
                    if matches!(n.kind.as_str(), "issue" | "check")
                        || (!inputs.is_empty()
                            && inputs.iter().all(|e| contextual.contains(&e.source)))
                    {
                        contextual.insert(n.id.clone());
                    }
                }
            }
        }
        for n in &g.nodes {
            let mut errors = vec![];
            let mut add = |message: &str, to: &str| errors.push(json!({"message":message,"to":to}));
            if !reached.contains(&n.id) {
                add(
                    if g.edges.iter().any(|e| e.target == n.id) {
                        "上游未连接触发器"
                    } else {
                        "请连接前置节点"
                    },
                    "",
                );
            } else if matches!(
                n.kind.as_str(),
                "condition" | "transition" | "repair" | "prompt"
            ) && !sourced.contains(&n.id)
            {
                add("请先连接缺陷扫描节点", "");
            }
            match n.kind.as_str() {
                "timer" if g.next(&n.id, "out").is_none() => add("请连接下一步", ""),
                "condition" if g.next(&n.id, "yes").is_none() => add("请连接「是」分支", ""),
                "approval" if g.next(&n.id, "yes").is_none() => add("请连接审批通过后的步骤", ""),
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
                "send" => {
                    if !contextual.contains(&n.id) {
                        add("请先连接缺陷扫描或自检节点", "");
                    }
                    if let Some(b) = self.apps.get("im") {
                        if let Err(e) = cards::model(&n.text, &b.account) {
                            add(&e.to_string(), "edit");
                        }
                    } else {
                        add("未连接 TMM，去连接", "im");
                    }
                }
                "repair" | "prompt" => {
                    if self.apps.get("codex").is_none_or(|b| b.model.is_empty()) {
                        add("请绑定 Codex CLI 并验证模型", "codex");
                    }
                    if n.kind == "repair" && n.policy.tmm_approval {
                        let fallback = g
                            .nodes
                            .iter()
                            .filter(|item| item.kind == "send")
                            .filter_map(|item| {
                                cards::model(&item.text, &self.apps.get("im")?.account).ok()
                            })
                            .find_map(|model| (!model.chat.is_empty()).then_some(model.chat));
                        let chat = if n.policy.tmm_chat.is_empty() {
                            fallback.as_deref()
                        } else {
                            Some(n.policy.tmm_chat.as_str())
                        };
                        if chat.is_none() {
                            add("开启 TMM 审批后请选择审批会话", "edit");
                        }
                        if !self.apps.contains_key("im") {
                            add("未连接 TMM，去连接", "im");
                        }
                    }
                }
                "transition" if n.text.trim().is_empty() => add("请选择目标状态", "edit"),
                "note" if n.text.trim().is_empty() => add("请填写备注内容", "edit"),
                "bash" => {
                    if n.text.trim().is_empty() {
                        add("请填写要执行的 Bash 命令", "edit");
                    }
                    if self.command_directory(f, root, &n.cwd).is_err() {
                        add("工作目录无效，请重新选择", "edit");
                    }
                }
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
            if !errors.is_empty() {
                issues.insert(n.id.clone(), errors);
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_requires_issue_input_and_tmm_binding() {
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
        assert!(g.validate(true).is_err());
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
        assert!(serde_json::to_value(&legacy).unwrap().get("owner").is_none());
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
