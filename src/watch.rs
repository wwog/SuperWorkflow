use super::*;
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Watch {
    pub seen: BTreeMap<String, String>,
    pub queue: VecDeque<Event>,
    pub checked: u64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub status: String,
    pub reason: String,
}
impl Watch {
    pub fn sample(&mut self, f: &Flow, rows: Vec<boards::Row>, started: u64) -> Result<()> {
        let mut ids = HashSet::new();
        for r in &rows {
            ensure!(
                ids.insert(&r.id) && f.accepts_id(&r.id) && !r.status.is_empty(),
                "重复或无效的缺陷记录，未推进扫描基线"
            );
        }
        for r in rows {
            let previous = self.seen.insert(r.id.clone(), r.status.clone());
            let is_target = |s: &str| f.actionable.iter().any(|x| x == s);
            let added = previous.is_none() && r.created >= started as i64;
            let returned = previous.is_some_and(|old| !is_target(&old) && is_target(&r.status))
                && r.modified >= started as i64;
            if !f.matches(&r.title, &r.status) {
                self.queue.retain(|e| e.id != r.id);
                continue;
            }
            let reason = if added && f.mode != "return" {
                "新增"
            } else if returned && f.mode != "new" {
                "重新进入待处理"
            } else {
                continue;
            };
            self.queue.retain(|e| e.id != r.id);
            self.queue.push_back(Event {
                id: r.id,
                status: r.status,
                reason: reason.into(),
            });
        }
        self.checked = now();
        Ok(())
    }
}
impl Flow {
    pub fn matches(&self, title: &str, status: &str) -> bool {
        (self.statuses.is_empty() || self.statuses.iter().any(|s| s == status))
            && title
                .to_lowercase()
                .contains(&self.title.trim().to_lowercase())
    }
    pub fn accepts_id(&self, id: &str) -> bool {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        id.len() <= 64
            && if self.source == "tapd" {
                digits(id)
            } else {
                id.strip_prefix(&format!("{}-", self.project))
                    .is_some_and(digits)
            }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, status: &str, t: i64) -> boards::Row {
        boards::Row {
            title: "sample".into(),
            id: id.into(),
            status: status.into(),
            created: t,
            modified: 120,
        }
    }
    #[test]
    fn events_are_per_issue_and_project() {
        for (mode, expected) in [("new", 1), ("return", 1), ("both", 2)] {
            let f = Flow {
                mode: mode.into(),
                ..Default::default()
            };
            let mut w = Watch::default();
            w.sample(&f, vec![row("10", "new", 80), row("20", "closed", 50)], 100)
                .unwrap();
            assert!(w.queue.is_empty());
            for _ in 0..2 {
                w.sample(
                    &f,
                    vec![
                        row("10", "new", 80),
                        row("20", "reopened", 50),
                        row("30", "new", 110),
                    ],
                    100,
                )
                .unwrap();
            }
            assert_eq!(w.queue.len(), expected);
            let mut w: Watch = serde_json::from_value(json!(w)).unwrap();
            w.queue.clear();
            w.sample(&f, vec![row("20", "new", 50), row("30", "new", 110)], 100)
                .unwrap();
            assert!(w.queue.is_empty());
            assert!(
                w.sample(
                    &f,
                    vec![row("30", "closed", 110), row("30", "new", 110)],
                    100
                )
                .is_err()
            );
            assert_eq!(w.seen["30"], "new");
        }
    }
}

#[cfg(test)]
mod boundary {
    use super::*;
    #[test]
    fn editing_a_rule_or_restarting_does_not_replay_old_items() {
        let mut watch = Watch::default();
        let mut f = Flow {
            mode: "both".into(),
            ..Default::default()
        };
        let run = |w: &mut Watch, f: &Flow, status: &str, modified: i64, start: u64| {
            w.sample(
                f,
                vec![boards::Row {
                    title: "test".into(),
                    id: "1".into(),
                    status: status.into(),
                    created: 110,
                    modified,
                }],
                start,
            )
            .unwrap();
            w.queue.drain(..).count()
        };
        assert_eq!(run(&mut watch, &f, "new", 110, 100), 1);
        f.mode = "new".into();
        assert_eq!(run(&mut watch, &f, "new", 140, 100), 0);
        f.mode = "both".into();
        assert_eq!(run(&mut watch, &f, "closed", 150, 100), 0);
        assert_eq!(run(&mut watch, &f, "reopened", 160, 200), 0);
        assert_eq!(run(&mut watch, &f, "closed", 209, 200), 0);
        assert_eq!(run(&mut watch, &f, "reopened", 213, 200), 1);
    }
}

#[test]
fn both_boards_filter_without_replaying_renames() {
    for (source, id) in [("tapd", "123"), ("jira", "APP-1")] {
        let mut w = Watch::default();
        let f = Flow {
            source: source.into(),
            project: "APP".into(),
            title: "Login".into(),
            statuses: vec!["new".into()],
            ..Default::default()
        };
        let row = |title: &str, status: &str| boards::Row {
            id: id.into(),
            title: title.into(),
            status: status.into(),
            created: 120,
            modified: 125,
        };
        w.sample(&f, vec![row("other", "new")], 100).unwrap();
        w.sample(&f, vec![row("login", "new")], 100).unwrap();
        assert!(w.queue.is_empty());
        w = Watch::default();
        w.sample(&f, vec![row("LOGIN 1", "closed")], 100).unwrap();
        assert!(w.queue.is_empty());
        w = Watch::default();
        for _ in 0..2 {
            w.sample(&f, vec![row("LOGIN 2", "new")], 100).unwrap();
        }
        assert_eq!(w.queue.len(), 1);
    }
}
