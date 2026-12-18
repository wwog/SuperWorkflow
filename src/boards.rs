use super::*;
use chrono::{DateTime, FixedOffset, NaiveDateTime};
use providers::{fetch, http, https};
const GET: reqwest::Method = reqwest::Method::GET;
const POST: reqwest::Method = reqwest::Method::POST;

fn jira(b: &Binding, route: &str) -> Result<String> {
    Ok(format!("{}/rest/api/3/{route}", https(&b.url)?))
}
async fn tapd(b: &Binding, p: &str, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    let v = fetch(
        http(GET, format!("https://api.tapd.cn/{path}"), b)?
            .query(&[("workspace_id", p)])
            .query(query),
    )
    .await?;
    ensure!(
        v["status"] == 1 || v["status"] == "1",
        "TAPD 拒绝查询，请检查项目与权限"
    );
    Ok(v["data"].clone())
}
pub async fn projects(b: &Binding) -> Result<Value> {
    let seed = b
        .info
        .split_whitespace()
        .find(|x| x.bytes().all(|c| c.is_ascii_digit()))
        .unwrap_or("45336192");
    let info = tapd(b, seed, "workspaces/get_workspace_info", &[]).await?;
    let ws = &info["Workspace"];
    let mut list = BTreeMap::new();
    list.insert(seed.to_string(), field(ws, "name")?.to_owned());
    if let Some(company) = ws["company_id"].as_str() {
        for page in 1..=25 {
            let Ok(data) = tapd(
                b,
                company,
                "workspaces/sub_workspaces",
                &[("limit", "200"), ("page", &page.to_string())],
            )
            .await
            else {
                break;
            };
            let Some(rows) = data.as_array() else { break };
            let before = list.len();
            for row in rows {
                let w = &row["Workspace"];
                if let (Some(id), Some(name)) = (w["id"].as_str(), w["name"].as_str()) {
                    list.insert(id.to_string(), name.to_string());
                }
            }
            if rows.len() < 200 || before == list.len() {
                break;
            }
        }
    }
    Ok(
        json!({"projects":list.into_iter().map(|(key,name)|json!({"key":key,"name":name})).collect::<Vec<_>>()}),
    )
}
pub async fn assets(b: &Binding, p: &str, id: &str) -> Result<Value> {
    let data = tapd(
        b,
        p,
        "attachments",
        &[("type", "bug"), ("entry_id", id), ("limit", "200")],
    )
    .await?;
    Ok(json!(
        data.as_array()
            .context("附件格式错误")?
            .iter()
            .map(|a| &a["Attachment"]["filename"])
            .collect::<Vec<_>>()
    ))
}
pub async fn meta(source: &str, b: &Binding, p: &str) -> Result<Value> {
    if source == "jira" && p.is_empty() {
        let mut list = vec![];
        loop {
            let v = fetch(
                http(GET, jira(b, "project/search")?, b)?
                    .query(&[("startAt", list.len()), ("maxResults", 50)]),
            )
            .await?;
            let page = v["values"].as_array().context("Jira 项目列表无效")?;
            for row in page {
                list.push(json!({"key":row["key"],"name":row["name"]}));
            }
            if page.is_empty()
                || v["isLast"] == true
                || v["total"]
                    .as_u64()
                    .is_some_and(|count| count <= list.len() as u64)
            {
                break;
            }
            ensure!(list.len() < 5000, "项目数量超限");
        }
        return Ok(json!({"projects":list}));
    }
    key(source, p)?;
    if source == "tapd" {
        let q = &[("system", "bug")];
        let map = tapd(b, p, "workflows/status_map", q).await?;
        let rules = tapd(b, p, "workflows/all_transitions", q).await?;
        let states: Vec<_> = map
            .as_object()
            .context("缺少状态映射")?
            .iter()
            .map(|(id, name)| json!({"id":id,"label":name}))
            .collect();
        let links:Vec<_>=rules.as_array().context("工作流规则不可用")?.iter().filter(|r|r["StepPrevious"]!=r["StepNext"]).map(|r|json!({"from":r["StepPrevious"],"to":r["StepNext"],"required":r["Appendfield"].as_array().into_iter().flatten().filter(|f|f["Notnull"]=="yes").map(|f|&f["FieldName"]).collect::<Vec<_>>()})).collect();
        let mut users = Vec::new();
        let mut users_error = None;
        let mut users_complete = false;
        for page in 1..=25 {
            let page_text = page.to_string();
            match tapd(
                b,
                p,
                "workspaces/users",
                &[
                    ("fields", "user,role_id,email,tof_id"),
                    ("limit", "200"),
                    ("page", &page_text),
                ],
            )
            .await
            {
                Ok(data) => {
                    let rows = data.as_array().map_or(0, Vec::len);
                    let before = users.len();
                    merge_members(&mut users, tapd_members(&data));
                    if rows < 200 {
                        users_complete = true;
                        break;
                    }
                    if users.len() == before {
                        users_error = Some("成员分页未继续返回新数据".into());
                        break;
                    }
                }
                Err(error) => {
                    users_error = Some(error.to_string());
                    break;
                }
            }
        }
        if !users_complete && users_error.is_none() {
            users_error = Some("项目成员超过 5000 人，列表已截断".into());
        }
        Ok(json!({
            "types":[{"id":"bug","name":"缺陷","states":states}],
            "links":links,
            "users":users,
            "usersError":users_error,
        }))
    } else {
        let v = fetch(http(GET, jira(b, &format!("project/{p}/statuses"))?, b)?).await?;
        let types:Vec<_>=v.as_array().context("项目状态不可用")?.iter().filter(|x|x["subtask"]!=true).map(|t|{
            let states:Vec<_>=t["statuses"].as_array().into_iter().flatten().map(|a|json!({"id":a["name"],"label":a["name"],"category":a["statusCategory"]["key"]})).collect();
            json!({"id":t["id"],"name":t["name"],"states":states})
        }).collect();
        let mut users = Vec::new();
        let mut users_error = None;
        let mut users_complete = false;
        for page in 0..50 {
            let start = (page * 100).to_string();
            match fetch(http(GET, jira(b, "user/assignable/search")?, b)?.query(&[
                ("project", p),
                ("startAt", &start),
                ("maxResults", "100"),
            ]))
            .await
            {
                Ok(data) => {
                    let rows = data.as_array().map_or(0, Vec::len);
                    let before = users.len();
                    merge_members(&mut users, jira_members(&data));
                    if rows < 100 {
                        users_complete = true;
                        break;
                    }
                    if users.len() == before {
                        users_error = Some("成员分页未继续返回新数据".into());
                        break;
                    }
                }
                Err(error) => {
                    users_error = Some(error.to_string());
                    break;
                }
            }
        }
        if !users_complete && users_error.is_none() {
            users_error = Some("项目成员超过 5000 人，列表已截断".into());
        }
        Ok(json!({"types":types,"users":users,"usersError":users_error}))
    }
}

fn merge_members(users: &mut Vec<Value>, incoming: Vec<Value>) {
    for user in incoming {
        if !users.iter().any(|existing| existing["id"] == user["id"]) {
            users.push(user);
        }
    }
}

fn tapd_members(data: &Value) -> Vec<Value> {
    let mut users = Vec::new();
    for row in data.as_array().into_iter().flatten() {
        let member = &row["UserWorkspace"];
        let Some(name) = member["user"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        if users.iter().any(|user: &Value| user["id"] == name) {
            continue;
        }
        users.push(json!({
            "id": name,
            "label": name,
            "email": member["email"],
            "roleId": member["role_id"],
        }));
    }
    users
}

fn jira_members(data: &Value) -> Vec<Value> {
    let mut users = Vec::new();
    for member in data.as_array().into_iter().flatten() {
        if member["active"] == false {
            continue;
        }
        let Some(id) = member["accountId"]
            .as_str()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if users.iter().any(|user: &Value| user["id"] == id) {
            continue;
        }
        users.push(json!({
            "id": id,
            "label": member["displayName"].as_str().unwrap_or(id),
            "email": member["emailAddress"],
            "accountId": id,
        }));
    }
    users
}

fn seconds(s: &str) -> Result<i64> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z"))
    {
        return Ok(t.timestamp());
    }
    Ok(NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .context("无法解析缺陷时间")?
        .and_local_timezone(FixedOffset::east_opt(8 * 3600).unwrap())
        .single()
        .unwrap()
        .timestamp())
}
#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    pub id: String,
    pub issue_type: String,
    pub status: String,
    pub owner: String,
    pub priority: String,
    pub severity: String,
    pub reporter: String,
    pub description: String,
    pub url: String,
    pub created: i64,
    pub modified: i64,
}
impl Row {
    fn parse(id: &str, v: &Value, issue_type: &str) -> Result<Self> {
        let text = |key: &str| {
            v[key]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        Ok(Self {
            title: field(v, "title")?.into(),
            id: id.into(),
            issue_type: issue_type.into(),
            status: field(v, "status")?.into(),
            owner: text("current_owner"),
            priority: text("priority"),
            severity: text("severity"),
            reporter: text("reporter"),
            description: text("description"),
            url: String::new(),
            created: seconds(field(v, "created")?)?,
            modified: seconds(field(v, "modified")?)?,
        })
    }
}
pub async fn list(f: &Flow, b: &Binding) -> Result<Vec<Row>> {
    let mut rows = vec![];
    let mut token = String::new();
    for page in 1..=500 {
        if f.source == "tapd" {
            let v = tapd(
                b,
                &f.project,
                "bugs",
                &[
                    ("page", &page.to_string()),
                    ("limit", "200"),
                    ("order", "id asc"),
                    (
                        "fields",
                        "id,title,status,created,modified,workspace_id,current_owner,priority,severity,reporter,description",
                    ),
                ],
            )
            .await?;
            let data = v.as_array().context("TAPD 缺陷列表格式无效")?;
            for item in data {
                let bug = &item["Bug"];
                ensure!(bug["workspace_id"] == f.project, "TAPD 项目不一致");
                let mut row = Row::parse(field(bug, "id")?, bug, "bug")?;
                row.url = format!(
                    "https://www.tapd.cn/tapd_fe/{}/bug/detail/{}",
                    f.project, row.id
                );
                rows.push(row);
            }
            if data.len() < 200 {
                return Ok(rows);
            }
        } else {
            let jql = format!("project = \"{}\" ORDER BY created ASC, key ASC", f.project);
            let mut q = http(GET, jira(b, "search/jql")?, b)?.query(&[
                ("jql", &*jql),
                ("maxResults", "100"),
                (
                    "fields",
                    "summary,status,created,updated,issuetype,assignee,reporter,priority,description",
                ),
            ]);
            if !token.is_empty() {
                q = q.query(&[("nextPageToken", &token)]);
            }
            let v = fetch(q).await?;
            for item in v["issues"].as_array().context("Jira 查询结果异常")? {
                let fields = &item["fields"];
                let issue_type = fields["issuetype"]["id"]
                    .as_str()
                    .context("Jira 事项缺少类型编号")?;
                let mut row = Row::parse(
                    field(item, "key")?,
                    &json!({
                        "title": fields["summary"],
                        "created": fields["created"],
                        "modified": fields["updated"],
                        "status": fields["status"]["name"],
                        "current_owner": fields["assignee"]["displayName"],
                        "priority": fields["priority"]["name"],
                        "reporter": fields["reporter"]["displayName"],
                        "description": fields["description"]
                    }),
                    issue_type,
                )?;
                row.url = format!("{}/browse/{}", b.url.trim_end_matches('/'), row.id);
                rows.push(row);
            }
            if v["isLast"] == true {
                return Ok(rows);
            }
            let next = field(&v, "nextPageToken")?;
            ensure!(next != token && !next.is_empty(), "Jira 分页没有前进");
            token = next.into();
        }
    }
    bail!("缺陷分页超限，未提交本次快照")
}

fn deleted_bug_id(row: &Value, project: &str) -> Option<String> {
    let bug = &row["RemovedBug"];
    // TAPD scopes the recycle bin by workspace but may omit workspace_id on each row.
    if bug["type"] != "delete"
        || bug
            .get("workspace_id")
            .is_some_and(|v| !providers::tapd_id_matches(v, project))
    {
        return None;
    }
    match &bug["id"] {
        Value::String(id) if !id.is_empty() => Some(id.clone()),
        id => id.as_u64().map(|v| v.to_string()),
    }
}

pub async fn clean_missing(
    db: &store::Store,
    b: &Binding,
    project: &str,
    missing: &BTreeMap<String, i64>,
) -> Result<usize> {
    if missing.is_empty() {
        return Ok(0);
    }
    let mut deleted = BTreeMap::new();
    for page in 1..=500 {
        let page = page.to_string();
        let mut query = vec![("page", page.as_str()), ("limit", "200")];
        if missing.len() == 1 {
            query.push(("id", missing.first_key_value().unwrap().0.as_str()));
        }
        let data = tapd(b, project, "bugs/get_removed_bugs", &query).await?;
        let rows = data.as_array().context("TAPD 回收站格式无效")?;
        for row in rows {
            if let Some(id) = deleted_bug_id(row, project)
                && let Some(&seen) = missing.get(&id)
            {
                deleted.insert(id, seen);
            }
        }
        if rows.len() < 200 || deleted.len() == missing.len() {
            return db.remove_tapd_issues(project, &deleted);
        }
    }
    bail!("TAPD 回收站分页超限")
}

/// None means a confirmed deletion. Inaccessible or ambiguous issues remain errors.
pub async fn lookup_issue(
    db: &store::Store,
    source: &str,
    b: &Binding,
    project: &str,
    id: &str,
) -> Result<Option<Value>> {
    if let Some(bug) = providers::issue(source, b, project, id).await? {
        return Ok(Some(bug));
    }
    ensure!(source == "tapd", "未找到此项目的指定事项");
    let local = db
        .get_issue(source, project, id)?
        .context("本地已没有该事项，请重新查询")?;
    let missing = BTreeMap::from([(id.to_owned(), local.last_seen_at)]);
    ensure!(
        clean_missing(db, b, project, &missing).await? > 0,
        "未找到缺陷或没有访问权限，未能确认删除，未清理本地记录"
    );
    Ok(None)
}

pub async fn issue(
    db: &store::Store,
    source: &str,
    b: &Binding,
    project: &str,
    id: &str,
) -> Result<Value> {
    lookup_issue(db, source, b, project, id)
        .await?
        .context("缺陷已在 TAPD 删除，已清理本地记录")
}

// The local snapshot stores an unassigned owner as "", both APIs may return null.
pub fn same_issue_core(left: &Value, right: &Value) -> bool {
    let unassigned = |v: &Value| v.is_null() || v == "";
    ["id", "title", "status"].iter().all(|key| left[*key] == right[*key])
        && (left["owner"] == right["owner"]
            || (unassigned(&left["owner"]) && unassigned(&right["owner"])))
}

pub async fn transition(
    db: &store::Store,
    f: &Flow,
    b: &Binding,
    bug: &Value,
    target: &str,
    owner: &str,
) -> Result<Value> {
    let target = target.trim();
    let owner = owner.trim();
    ensure!(!target.is_empty(), "缺少目标状态");
    let current = issue(db, &f.source, b, &f.project, &f.id).await?;
    ensure!(
        same_issue_core(&current, bug),
        "缺陷已变化，取消状态流转"
    );
    let status_changed = current["status"] != target;
    let owner_changed =
        !owner.is_empty() && current["owner"].as_str().unwrap_or_default() != owner;
    if !status_changed && !owner_changed {
        return Ok(current);
    }
    if f.source == "tapd" {
        if status_changed {
            let info = meta("tapd", b, &f.project).await?;
            let link = info["links"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["from"] == bug["status"] && x["to"] == target)
                .context("TAPD 不允许直接流转到该状态")?;
            ensure!(
                link["required"] == json!([]),
                "TAPD 需要补填 {}，请在看板处理",
                link["required"]
            );
        }
        let mut form: Vec<(&str, &str)> = vec![
            ("workspace_id", f.project.as_str()),
            ("id", f.id.as_str()),
        ];
        if status_changed {
            form.push(("status", target));
        }
        if owner_changed {
            form.push(("current_owner", owner));
        }
        let v = fetch(http(POST, "https://api.tapd.cn/bugs".into(), b)?.form(&form)).await?;
        ensure!(
            v["status"] == 1 || v["status"] == "1",
            "TAPD 未接受状态或处理人更新"
        );
    } else {
        if status_changed {
            let url = jira(b, &format!("issue/{}/transitions", f.id))?;
            let v =
                fetch(http(GET, url.clone(), b)?.query(&[("expand", "transitions.fields")])).await?;
            let options: Vec<_> = v["transitions"]
                .as_array()
                .context("缺少 Jira 转换列表")?
                .iter()
                .filter(|x| x["to"]["name"] == target && x["isAvailable"] != false)
                .collect();
            ensure!(
                options.len() == 1,
                "没有唯一可用的 Jira 转换，请在看板处理"
            );
            let tr = options[0];
            ensure!(
                !tr["fields"]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values())
                    .any(|x| x["required"] == true && x["hasDefaultValue"] != true),
                "Jira 要求额外字段，请在看板处理"
            );
            let r = http(POST, url, b)?
                .json(&json!({"transition":{"id":field(tr,"id")?}}))
                .send()
                .await?;
            ensure!(r.status().is_success(), "Jira 未接受转换 {}", r.status());
        }
        if owner_changed {
            let url = jira(b, &format!("issue/{}/assignee", f.id))?;
            let r = http(reqwest::Method::PUT, url, b)?
                .json(&json!({"accountId":owner}))
                .send()
                .await?;
            ensure!(
                r.status().is_success(),
                "Jira 未接受处理人更新 {}",
                r.status()
            );
        }
    }
    let result = issue(db, &f.source, b, &f.project, &f.id).await?;
    if status_changed {
        ensure!(result["status"] == target, "未能确认目标状态，请在看板核对");
    }
    if owner_changed && f.source == "tapd" {
        ensure!(
            result["owner"].as_str().unwrap_or_default() == owner,
            "未能确认处理人更新，请检查 TAPD 用户名"
        );
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_tapd_deletions_in_the_same_workspace_are_eligible() {
        let mut row = json!({"RemovedBug":{"id":1145336192001011673u64,"type":"delete"}});
        assert_eq!(
            deleted_bug_id(&row, "1").as_deref(),
            Some("1145336192001011673")
        );
        row["RemovedBug"]["workspace_id"] = json!("2");
        assert_eq!(deleted_bug_id(&row, "1"), None);
        row["RemovedBug"]["workspace_id"] = json!(1);
        row["RemovedBug"]["id"] = json!("42");
        assert_eq!(deleted_bug_id(&row, "1").as_deref(), Some("42"));
        for kind in ["merge", "move", ""] {
            row["RemovedBug"]["type"] = json!(kind);
            assert_eq!(deleted_bug_id(&row, "1"), None);
        }
        assert_eq!(
            deleted_bug_id(&json!({"RemovedBug":{"type":"delete"}}), "1"),
            None
        );
    }

    #[test]
    fn date_normalization() {
        assert_eq!(
            seconds("2026-12-15 15:30:00").unwrap(),
            seconds("2026-12-15T07:30:00.000+0000").unwrap()
        );
    }
    #[test]
    fn project_members_are_normalized() {
        let tapd = tapd_members(&json!([
            {"UserWorkspace":{"user":"郭俊宏","email":null,"role_id":["1"]}},
            {"UserWorkspace":{"user":"郭俊宏","email":null,"role_id":["1"]}},
            {"UserWorkspace":{"user":"吉鑫","email":"jixin@example.invalid"}}
        ]));
        assert_eq!(tapd.len(), 2);
        assert_eq!(tapd[0]["id"], "郭俊宏");
        assert_eq!(tapd[1]["label"], "吉鑫");

        let jira = jira_members(&json!([
            {"accountId":"acc-1","displayName":"Charlotte","active":true},
            {"accountId":"acc-2","displayName":"Inactive","active":false},
            {"accountId":"acc-1","displayName":"Charlotte","active":true}
        ]));
        assert_eq!(jira.len(), 1);
        assert_eq!(jira[0]["id"], "acc-1");
        assert_eq!(jira[0]["label"], "Charlotte");
    }
    #[tokio::test]
    #[ignore = "requires user-bound TAPD and Jira read access"]
    async fn read_only_check() {
        let cfg = Data::load(
            serde_json::from_slice(&fs::read(DB).unwrap()).unwrap(),
            None,
        )
        .unwrap();
        let f = Flow {
            id: "1145336192001011673".into(),
            ..Default::default()
        };
        let rows = list(&f, &cfg.apps["tapd"]).await.unwrap();
        println!("tapd snapshot {}", rows.len());
        assert!(rows.iter().any(|row| row.id == f.id));
        let projects = meta("jira", &cfg.apps["jira"], "").await.unwrap();
        println!(
            "jira projects {}",
            projects["projects"].as_array().unwrap().len()
        );
        let modes = meta("tapd", &cfg.apps["tapd"], &f.project).await.unwrap();
        println!("tapd rules {}", modes["links"].as_array().unwrap().len());
        let detail = providers::issue("tapd", &cfg.apps["tapd"], &f.project, &f.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail["issueId"], f.id);
    }
}
