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
        match_request(v["say"].as_str().unwrap()).unwrap_or_default()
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
        crate::answers::mask(&input, v["home"].as_str().unwrap_or("/home/nobody"))
            .0
            .into()
    });
}
