//! Embedded keyword metadata shared by MSH import and export auditing.
use std::{collections::HashMap, sync::OnceLock};

struct Registry {
    aliases: HashMap<String, String>,
    blocked: HashMap<String, String>,
}
fn registry() -> &'static Registry {
    static DB: OnceLock<Registry> = OnceLock::new();
    DB.get_or_init(|| {
        let doc = toml_edit::Document::parse(include_str!("keywords.toml"))
            .expect("embedded keyword registry");
        let table = |name: &str| {
            doc["msh"][name]
                .as_table()
                .expect("keyword table")
                .iter()
                .map(|(key, value)| {
                    (
                        format!("!{key}"),
                        value.as_str().expect("keyword string").to_owned(),
                    )
                })
                .collect::<HashMap<_, _>>()
        };
        let mut aliases = table("aliases");
        for canonical in aliases.values_mut() {
            canonical.insert(0, '!');
        }
        Registry {
            aliases,
            blocked: table("blocked"),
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
