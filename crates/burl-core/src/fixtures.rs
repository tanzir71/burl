use super::catalog::*;
use serde_json::{Value as V, json};
fn check(src: &str, f: impl Fn(&V) -> V) {
    for (i, row) in src.lines().enumerate() {
        let v: V = serde_json::from_str(row).unwrap();
        assert_eq!(f(&v), v["expect"], "line {}: {v}", i + 1);
    }
}
#[test]
fn phrases() {
    check(include_str!("../../../fixtures/match.jsonl"), |v| {
        let line = v["say"].as_str().unwrap();
        assert_eq!(repair_request(line), v["repair"] == true, "{line}");
        match_request(line).unwrap_or_default()
    });
}
#[test]
fn ranking() {
    for line in include_str!("../../../fixtures/shortlist.jsonl").lines() {
        let v: V = serde_json::from_str(line).unwrap();
        let found = shortlist(v["say"].as_str().unwrap());
        assert!(
            found.contains(&v["want"].as_str().unwrap()),
            "{v} {found:?}"
        );
    }
}
#[test]
fn errors() {
    check(include_str!("../../../fixtures/errors.jsonl"), |v| {
        route_error(
            v["out"].as_str().unwrap(),
            v["exit"].as_i64().unwrap() as i32,
            v["os"].as_str().unwrap_or("linux"),
        )
        .map(|(r, slots)| json!({"id":r["id"],"slots":slots}))
        .unwrap_or_default()
    })
}
#[test]
fn answers() {
    check(include_str!("../../../fixtures/answers.jsonl"), |v| {
        crate::answers::read_answer(v["said"].as_str().unwrap())
    });
}
#[test]
fn taste() {
    check(include_str!("../../../fixtures/taste.jsonl"), |v| {
        let ages = |key: &str| serde_json::from_value::<Vec<u32>>(v[key].clone()).unwrap();
        crate::answers::taste(&ages("for"), &ages("against"))
    });
}
#[test]
fn masks() {
    check(include_str!("../../../fixtures/mask.jsonl"), |v| {
        let input = v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<String>();
        let home = v["home"].as_str().unwrap_or("/home/nobody");
        let clean = crate::answers::mask(&input, home).0;
        let (again, hits) = crate::answers::mask(&clean, home);
        assert_eq!(again, clean);
        assert!(hits.is_empty());
        clean.into()
    });
}
#[test]
fn risk() {
    let mut failures = Vec::new();
    for row in include_str!("../../../fixtures/risk.jsonl").lines() {
        let v: V = serde_json::from_str(row).unwrap();
        let ps = v["shell"] == "pwsh";
        let (home, cwd) = if ps {
            (r"C:\Users\me", r"C:\Users\me\code\site")
        } else {
            ("/home/me", "/home/me/code/site")
        };
        let mut gate = crate::risk::Gate::new(ps, v["cwd"].as_str().unwrap_or(cwd), home);
        gate.env = serde_json::from_value(v["env"].clone()).unwrap_or_default();
        gate.exists = serde_json::from_value(v["exists"].clone()).unwrap_or_default();
        let risk = gate.check(v["run"].as_str().unwrap());
        let actual = format!(
            "{:?}{}{}",
            risk.level,
            if risk.network { "N" } else { "" },
            if risk.admin { "P" } else { "" }
        );
        let want = format!(
            "{}{}",
            v["expect"].as_str().unwrap(),
            v["add"].as_str().unwrap_or("")
        );
        if actual != want {
            failures.push(format!("{} got {actual}, expected {want}", v["run"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn projects() {
    check(include_str!("../../../fixtures/project.jsonl"), |v| {
        project(|f| v["files"].as_array().unwrap().iter().any(|a| a == f)).unwrap()["install"]
            .clone()
    });
}
#[test]
fn swaps() {
    for pwsh in [true, false] {
        let gate = crate::risk::Gate::new(pwsh, "/work", "/home");
        check(include_str!("../../../fixtures/swaps.jsonl"), |v| {
            crate::taste::difference(
                &gate,
                v["before"].as_str().unwrap(),
                v["after"].as_str().unwrap(),
            )
            .into()
        });
    }
}

#[test]
fn ten_requests_per_skill() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut groups = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let (mut picked, mut filled, mut with_blanks) = (0, 0, 0);
    for row in include_str!("../../../fixtures/requests.jsonl").lines() {
        let row: V = serde_json::from_str(row).unwrap();
        let text = row["say"].as_str().unwrap();
        assert!(seen.insert(text.to_lowercase()), "duplicate request {text}");
        let want = &row["expect"];
        let id = want["skill"].as_str().unwrap();
        assert!(skill(id).is_some(), "{id}");
        *groups.entry(id.to_owned()).or_insert(0) += 1;
        let got = match_request(text).unwrap_or_default();
        picked += usize::from(got["skill"] == want["skill"]);
        // Don't inflate accuracy with requests that have no values to fill.
        // A missed request or one wrong value fails the entire slot set.
        if want["slots"] != json!({}) {
            with_blanks += 1;
            filled += usize::from(&got == want);
        }
        if &got != want {
            println!("miss {text:?} -> {got}");
        }
    }
    for skill in SKILLS.iter() {
        let id = skill["id"].as_str().unwrap();
        assert_eq!(groups.get(id), Some(&10), "{id}");
    }
    let total = seen.len();
    println!("picked {picked}/{total}, exact values {filled}/{with_blanks}");
    assert!(picked * 100 >= total * 95);
    assert!(with_blanks > 0 && filled * 100 >= with_blanks * 90);
}
