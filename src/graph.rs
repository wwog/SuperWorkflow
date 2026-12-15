use super::*;
use std::collections::HashSet;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub text: String,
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
                matches!(
                    n.kind.as_str(),
                    "timer"
                        | "issue"
                        | "condition"
                        | "approval"
                        | "repair"
                        | "record"
                        | "skip"
                        | "note"
                        | "prompt"
                ) && !n.id.is_empty()
                    && ids.insert(&n.id)
                    && n.text.len() < 8000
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
                    "condition" => matches!(e.port.as_str(), "yes" | "no"),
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
        while let Some(id) = pending.pop() {
            seen += 1;
            let n = self.node(id)?;
            let input = sourced.get(id).copied().unwrap_or(false);
            if run && matches!(n.kind.as_str(), "condition" | "repair" | "prompt") {
                ensure!(
                    input,
                    "判断、提示词与修复节点的每条输入路径都需要先读取缺陷"
                );
            }
            if run && matches!(n.kind.as_str(), "condition" | "approval") {
                ensure!(
                    self.next(id, "yes").is_some(),
                    "请连接条件或审批节点的「是」出口"
                );
            }
            for e in self.edges.iter().filter(|e| &e.source == id) {
                let ok = input || n.kind == "issue";
                sourced
                    .entry(&e.target)
                    .and_modify(|x| *x &= ok)
                    .or_insert(ok);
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
