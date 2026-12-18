use super::*;

pub(super) fn definition(v: &Value) -> Result<(Flow, Graph)> {
    let f: Flow = serde_json::from_value(v["flow"].clone())?;
    if let Some(calendar) = &f.schedule {
        ensure!(f.minutes == 0, "日历定时不能同时设置间隔");
        calendar.next(now())?;
    }
    ensure!(
        !f.name.trim().is_empty() && f.name.len() <= 180 && f.minutes <= 1440,
        "工作流名称或周期无效"
    );
    ensure!(
        matches!(f.mode.as_str(), "new" | "return" | "both")
            && matches!(f.source.as_str(), "jira" | "tapd"),
        "不支持的扫描规则"
    );
    if !f.project.is_empty() {
        key(&f.source, &f.project)?;
    }
    let mut g: Graph = serde_json::from_value(v["graph"].clone())?;
    g.validate(false)?;
    if g.has("issue") {
        migrate_issue_nodes(&f, &mut g);
        g.validate(false)?;
    }
    Ok((f, g))
}

// Build the whole batch before persisting so a bad dependency leaves no partial import.
pub(super) fn import(bundle: &Value, s: &Service) -> Result<Vec<Work>> {
    ensure!(
        bundle["format"] == "SuperWorkflow" && bundle["version"] == 1,
        "不支持的工作流文件格式或版本"
    );
    let entries = bundle["workflows"].as_array().context("缺少工作流列表")?;
    ensure!(!entries.is_empty(), "工作流列表为空");
    let mut ids = BTreeMap::new();
    for entry in entries {
        let old = field(entry, "uid")?;
        ensure!(
            !old.trim().is_empty() && old.len() <= 128 && ids.insert(old, uid()).is_none(),
            "文件中工作流 ID 无效或重复"
        );
    }
    let mut works = Vec::new();
    // Files list the main workflow first. Append it last for selection after creation.
    for entry in entries.iter().rev() {
        ensure!(
            entry["flow"]["name"].is_string() && entry["flow"]["project"].is_string(),
            "工作流配置不完整"
        );
        let (mut flow, mut graph) = definition(entry)?;
        if !flow.project.is_empty() && s.data.bound(&flow, &s.root).is_err() {
            flow.project.clear();
        }
        for node in &mut graph.nodes {
            node.cwd.clear();
            if node.kind == "workflow" {
                // Never resolve a foreign ID against an existing local workflow.
                node.text = schema::parse_workflow_call(&node.text)
                    .ok()
                    .and_then(|call| ids.get(call.workflow_uid.as_str()))
                    .map(|target| json!({"workflowUid": target}).to_string())
                    .unwrap_or_default();
            }
        }
        let event_cursor = if flow.project.is_empty() {
            0
        } else {
            s.store.latest_event_id(&flow.source, &flow.project)?
        };
        works.push(Work {
            uid: ids[field(entry, "uid")?].clone(),
            flow,
            graph,
            event_cursor,
            revision: 1,
            ..Default::default()
        });
    }
    Ok(works)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_scan_is_migrated_before_save_or_import() -> Result<()> {
        let (_, graph) = definition(&json!({
            "flow":{"name":"旧流程","project":""},
            "graph":{"nodes":[
                {"id":"scan","kind":"issue","x":150,"y":0},
                {"id":"next","kind":"note","x":600,"y":0}
            ],"edges":[{"source":"scan","target":"next","port":"out"}]}
        }))?;
        assert!(!graph.has("issue"));
        assert_eq!(graph.node("scan")?.kind, "pull");
        let query = graph.next("scan", "out").unwrap();
        assert_eq!(graph.node(&query)?.kind, "query");
        assert_eq!(graph.next(&query, "out").as_deref(), Some("next"));
        Ok(())
    }

    #[tokio::test]
    async fn imports_are_isolated_and_atomic() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut s = Service {
            root: temp.path().canonicalize()?,
            data: Data::default(),
            store: store::Store::memory()?,
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        };
        s.data.works.push(Work {
            uid: "local".into(),
            ..Default::default()
        });
        let mut request = json!({"op":"import","uid":"local","bundle":{
            "format":"SuperWorkflow","version":1,"workflows":[
                {"uid":"root","flow":{"name":"主流程","project":"123","minutes":15},
                 "enabled":true,"running":true,"revision":42,
                 "graph":{"nodes":[
                     {"id":"call","kind":"workflow","x":0,"y":0,"text":"child"},
                     {"id":"missing","kind":"workflow","x":10,"y":30,"text":"local"}
                 ],"edges":[]}},
                {"uid":"child","flow":{"name":"子流程","project":""},
                 "graph":{"nodes":[{"id":"cmd","kind":"bash","x":0,"y":0,"cwd":"/foreign","text":"pwd"}],"edges":[]}}
            ]
        }});
        for _ in 0..2 {
            action(&mut s, request.clone()).await?;
            let root = s.data.works.last().unwrap();
            let child = &s.data.works[s.data.works.len() - 2];
            assert!(!root.enabled && !root.running && root.revision == 1);
            assert!(root.flow.project.is_empty());
            assert_eq!(root.flow.minutes, 15);
            assert_eq!(
                schema::parse_workflow_call(&root.graph.nodes[0].text)?.workflow_uid,
                child.uid
            );
            assert!(root.graph.nodes[1].text.is_empty());
            assert!(child.graph.nodes[0].cwd.is_empty());
            assert_eq!(child.graph.nodes[0].text, "pwd");
        }
        assert_eq!(s.data.works.len(), 5);
        assert_eq!(s.data.works[0].uid, "local");
        assert_ne!(s.data.works[1].uid, s.data.works[3].uid);
        assert_ne!(s.data.works[2].uid, s.data.works[4].uid);
        for (path, bad) in [
            ("/bundle/version", json!(2)),
            ("/bundle/workflows/0/uid", json!("child")),
            ("/bundle/workflows/0/graph/nodes/0/kind", json!("unknown")),
            ("/bundle/workflows/0/flow/minutes", json!(1441)),
        ] {
            let mut invalid = request.clone();
            *invalid.pointer_mut(path).unwrap() = bad;
            assert!(action(&mut s, invalid).await.is_err());
            assert_eq!(s.data.works.len(), 5);
        }
        let project = s.root.join("project");
        fs::create_dir(&project)?;
        s.data
            .projects
            .insert("tapd/123".into(), project.to_string_lossy().into_owned());
        request["bundle"]["workflows"][0]["flow"]["name"] = json!("绑定项目");
        action(&mut s, request).await?;
        assert_eq!(s.data.works.last().unwrap().flow.project, "123");
        Ok(())
    }
}
