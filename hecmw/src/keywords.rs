//! Embedded keyword metadata for MSH and CNT import/export auditing.
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

struct Registry {
    parameters: HashMap<String, HashSet<String>>,
    special: HashMap<String, String>,
    unsupported: HashMap<String, String>,
    aliases: HashMap<String, String>,
    blocked: HashMap<String, String>,
}
fn registry() -> &'static Registry {
    static DB: OnceLock<Registry> = OnceLock::new();
    DB.get_or_init(|| {
        let doc = toml_edit::Document::parse(include_str!("keywords.toml"))
            .expect("embedded keyword registry");
        let table = |scope: &str, name: &str| {
            doc[scope][name]
                .as_table()
                .expect("keyword table")
                .iter()
                .map(|(key, value)| {
                    (
                        if scope == "msh" {
                            format!("!{key}")
                        } else {
                            key.to_owned()
                        },
                        value.as_str().expect("keyword string").to_owned(),
                    )
                })
                .collect::<HashMap<_, _>>()
        };
        let mut aliases = table("msh", "aliases");
        for canonical in aliases.values_mut() {
            canonical.insert(0, '!');
        }
        Registry {
            aliases,
            blocked: table("msh", "blocked"),
            parameters: doc["cnt"]["parameters"]
                .as_table()
                .expect("CNT parameters")
                .iter()
                .map(|(key, values)| {
                    let mut keys = HashSet::new();
                    for v in values.as_array().expect("parameter list") {
                        assert!(
                            keys.insert(v.as_str().expect("parameter name").to_owned()),
                            "Duplicate parameter for {key}"
                        );
                    }
                    (key.to_owned(), keys)
                })
                .collect(),
            special: table("cnt", "special"),
            unsupported: table("cnt", "blocked"),
        }
    })
}

pub(crate) fn mesh_keyword(header: &str) -> String {
    let key = header
        .split(',')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    registry().aliases.get(&key).cloned().unwrap_or(key)
}
pub(crate) fn blocked_reason(key: &str) -> Option<&'static str> {
    registry().blocked.get(key).map(String::as_str)
}

pub(crate) fn cnt_parameters(name: &str) -> Result<&'static HashSet<String>, &'static str> {
    let db = registry();
    if let Some(reason) = db.unsupported.get(name).or_else(|| db.special.get(name)) {
        return Err(reason);
    }
    db.parameters
        .get(name)
        .ok_or("Unsupported CNT keyword; its settings would be omitted on export")
}

#[test]
fn cnt_categories_are_disjoint_and_unknown_cards_are_blocked() {
    let db = registry();
    for key in db.parameters.keys().chain(db.special.keys()).chain(db.unsupported.keys()) {
        assert_eq!(key, &key.to_ascii_uppercase());
        assert!(!key.starts_with('!'));
        assert_eq!(
            usize::from(db.parameters.contains_key(key))
                + usize::from(db.special.contains_key(key))
                + usize::from(db.unsupported.contains_key(key)),
            1, "{key}"
        );
    }
    assert!(cnt_parameters("WRITE").unwrap().contains("UTABLE"));
    assert!(cnt_parameters("SECTION").is_err());
    assert!(cnt_parameters("UNKNOWN_TEST_CARD").is_err());
}
