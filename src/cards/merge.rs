use super::*;

// Count JSON bytes, including escapes. Reserve space for file rows before adding patches.
const PREVIEW_LIMIT: usize = 16 * 1024;
const ROW_LIMIT: usize = 6 * 1024;

pub(super) fn preview(diff: &str, budget: usize) -> Value {
    let mut files = Vec::new();
    let mut patches = Vec::new();
    let mut total = 0;
    let (mut added, mut removed) = (0, 0);
    let mut rows_open = true;
    let mut remaining = ROW_LIMIT.min(budget.saturating_sub(128));
    let mut starts = diff
        .match_indices("diff --git ")
        .map(|(i, _)| i)
        .filter(|&i| i == 0 || diff.as_bytes()[i - 1] == b'\n')
        .chain([diff.len()])
        .peekable();
    while let Some(start) = starts.next() {
        let Some(&end) = starts.peek() else { break };
        let patch = &diff[start..end];
        let mut lines = patch.lines();
        let header = lines.next().unwrap().trim_start_matches("diff --git ");
        let mut path = header.split_once(" b/").map_or(header, |(_, p)| p);
        let (mut plus, mut minus) = (0, 0);
        let mut in_hunk = false;
        for line in lines {
            if line.starts_with("@@ ") {
                in_hunk = true;
            } else if in_hunk {
                plus += usize::from(line.starts_with('+'));
                minus += usize::from(line.starts_with('-'));
            } else if let Some(name) = line
                .strip_prefix("+++ ")
                .or_else(|| line.strip_prefix("--- "))
            {
                let name = name.trim_end_matches('\t');
                if name != "/dev/null" {
                    path = name
                        .strip_prefix("b/")
                        .or_else(|| name.strip_prefix("a/"))
                        .unwrap_or(name);
                }
            }
        }
        total += 1;
        added += plus;
        removed += minus;
        if rows_open {
            let row = json!({"path":path,"added":plus,"removed":minus});
            let size = row.to_string().len() + 1;
            if size > remaining {
                rows_open = false;
            } else {
                remaining -= size;
                files.push(row);
                patches.push(patch);
            }
        }
    }
    let mut result = json!({"total":total,"added":added,"removed":removed,"files":files});
    remaining = budget
        .min(PREVIEW_LIMIT)
        .saturating_sub(result.to_string().len());
    for (file, patch) in result["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(patches)
    {
        let size = r#","diff":"#.len() + serde_json::to_string(patch).unwrap().len();
        if size > remaining {
            break;
        }
        remaining -= size;
        file["diff"] = json!(patch);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_files_only() {
        let first =
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n---old\n+++<button>{issue.title}\n";
        let large = format!(
            "diff --git a/b b/b\n@@ -0 +1 @@\n+{}\n",
            "\"中".repeat(4000)
        );
        let diff = format!("{first}{large}{first}");
        let v = preview(&diff, 24000);
        assert_eq!(v["total"], 3);
        assert_eq!(v["added"], 3);
        assert_eq!(v["removed"], 2);
        assert_eq!(v["files"][0]["diff"], first);
        assert_eq!(v["files"][1]["path"], "b");
        assert!(v["files"][1]["diff"].is_null() && v["files"][2]["diff"].is_null());
        assert!(v.to_string().len() <= PREVIEW_LIMIT);
        let many = preview(&first.repeat(500), 24000);
        assert_eq!(many["total"], 500);
        assert!(many["files"].as_array().unwrap().len() < 500);
        assert!(many.to_string().len() <= PREVIEW_LIMIT);
    }
}

#[test]
fn attachment_respects_wire_budget_and_keeps_code_out_of_html() {
    let html = "<p>缺陷</p>".repeat(900);
    let patch = "diff --git a/中文 b/中文\n@@ -0 +1 @@\n+<button>{issue.title}</button>\n";
    let bytes = super::card_payload(&html, "id", Some(&patch.repeat(200)));
    assert!(bytes.len() <= 24000);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["raw"], html);
    let merge = &body["json"]["merge"];
    assert_eq!(merge["total"], 200);
    assert_eq!(merge["files"][0]["path"], "中文");
    assert_eq!(merge["files"][0]["diff"], patch);
}
