//! The desktop app refuses a command unless it's in all three lists: the handler
//! (lib.rs), the manifest (build.rs) and the page's permissions (capabilities).
use std::collections::BTreeSet;

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let at = text.find(from).unwrap() + from.len();
    &text[at..at + text[at..].find(to).unwrap()]
}

#[test]
fn the_page_may_call_every_command() {
    let handled: BTreeSet<String> =
        between(include_str!("../src/lib.rs"), "generate_handler![", "]")
            .lines()
            .map(|l| l.split("//").next().unwrap())
            .flat_map(|l| l.split(','))
            .filter_map(|c| c.trim().rsplit("::").next().map(str::to_string))
            .filter(|c| !c.is_empty())
            .collect();
    let declared: BTreeSet<String> = between(include_str!("../build.rs"), "&[&str] = &[", "]")
        .split(',')
        .map(|c| c.trim().trim_matches('"').to_string())
        .filter(|c| !c.is_empty())
        .collect();
    let allowed: serde_json::Value =
        serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
    let allowed: BTreeSet<String> = allowed["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str()?.strip_prefix("allow-"))
        .map(|p| p.replace('-', "_"))
        .collect();
    assert!(handled.len() > 90, "found only {handled:?}");
    assert_eq!(handled, declared, "build.rs");
    assert_eq!(handled, allowed, "capabilities/default.json");
}
