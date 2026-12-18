use super::*;
use chrono::{Local, TimeZone};

fn window(mode: &str, at: i64) -> Result<(i64, i64)> {
    let today = Local
        .timestamp_opt(at, 0)
        .single()
        .context("无效时间")?
        .date_naive();
    let midnight = |date: chrono::NaiveDate| {
        Local
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .map(|v| v.timestamp())
            .context("无法计算当地零点")
    };
    match mode {
        "yesterday" => Ok((
            midnight(today.pred_opt().context("日期超界")?)?,
            midnight(today)?,
        )),
        "week" => Ok((at - 7 * 86400, at)),
        "" | "today" => Ok((midnight(today)?, at + 1)),
        _ => bail!("不支持的统计周期"),
    }
}

pub fn collect(db: &store::Store, f: &Flow, mode: &str, at: i64) -> Result<Value> {
    let (from, to) = window(mode, at)?;
    let mut stats = db.daily_stats(&f.source, &f.project, from, to, &f.actionable)?;
    let format = |t| {
        Local
            .timestamp_opt(t, 0)
            .unwrap()
            .format("%Y-%m-%d %H:%M")
            .to_string()
    };
    stats["period"] = json!(if mode == "yesterday" {
        format(from)[..10].to_owned()
    } else {
        format!("{} 至 {}", format(from), format(at))
    });
    let rows = db.project_issues(&f.source, &f.project)?;
    let mut open: Vec<_> = rows
        .iter()
        .filter(|r| f.actionable.contains(&r.status))
        .collect();
    stats["open"] = json!(open.len());
    stats["unassigned"] = json!(open.iter().filter(|r| r.owner.trim().is_empty()).count());
    stats["stale"] = json!(
        open.iter()
            .filter(|r| r.modified_at > 0 && r.modified_at <= at - 7 * 86400)
            .count()
    );
    let urgent = |v: &str| {
        v.eq_ignore_ascii_case("urgent")
            || v.eq_ignore_ascii_case("highest")
            || matches!(v, "紧急" | "最高")
    };
    open.retain(|r| {
        urgent(&r.priority) || r.priority.eq_ignore_ascii_case("high") || r.priority == "高"
    });
    open.sort_by_key(|r| (!urgent(&r.priority), r.created_at, r.id.as_str()));
    stats["priority"] = json!(open.len());
    stats["urgent"] = json!(open.iter().filter(|r| urgent(&r.priority)).count());
    stats["priorityIds"] = json!(if open.is_empty() {
        "无".into()
    } else {
        open.iter()
            .take(8)
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>()
            .join("、")
    });
    Ok(stats)
}

#[test]
fn periods_and_backlog() -> Result<()> {
    let at = Local
        .with_ymd_and_hms(2026, 12, 18, 17, 30, 0)
        .unwrap()
        .timestamp();
    let (from, to) = window("yesterday", at)?;
    assert_eq!(to, window("today", at)?.0);
    assert_eq!(window("week", at)?, (at - 604800, at));
    let db = store::Store::memory()?;
    let f = Flow::default();
    let row = |id: &str, status: &str, priority: &str, created| boards::Row {
        id: id.into(),
        status: status.into(),
        priority: priority.into(),
        created,
        modified: created,
        issue_type: "bug".into(),
        title: "sample".into(),
        description: String::new(),
        owner: String::new(),
        reporter: String::new(),
        url: String::new(),
        severity: String::new(),
    };
    db.sync_project(
        &f.source,
        &f.project,
        &[
            row("1", "new", "high", from),
            row("2", "reopened", "urgent", to),
            row("3", "resolved", "high", from - 1),
        ],
        at as u64,
    )?;
    let result = collect(&db, &f, "yesterday", at)?;
    assert_eq!(result["period"], "2026-12-17");
    assert_eq!(result["newBugs"], 1);
    assert_eq!(result["open"], 2);
    assert_eq!(result["priorityIds"], "2、1");
    db.sync_project(
        "jira",
        "DEMO",
        &[
            row("DEMO-1", "new", "High", from),
            row("DEMO-2", "new", "Highest", to),
            row("DEMO-3", "new", "Medium", from),
        ],
        at as u64,
    )?;
    let jira = Flow {
        source: "jira".into(),
        project: "DEMO".into(),
        ..f
    };
    let result = collect(&db, &jira, "today", at)?;
    assert_eq!(result["priority"], 2);
    assert_eq!(result["urgent"], 1);
    assert_eq!(result["priorityIds"], "DEMO-2、DEMO-1");
    Ok(())
}
