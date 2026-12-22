//! Shared strict interpretation for the reader and compatibility guard.
use super::KeywordHeader;

pub(super) struct WriteFlags {
    pub res: bool,
    pub vis: bool,
    pub log: bool,
    pub utable: bool,
    pub frequency: u32,
}

pub(super) fn parse(h: &KeywordHeader) -> Result<WriteFlags, &'static str> {
    let allowed = crate::keywords::cnt_parameters("WRITE")?;
    if h.params.keys().any(|key| !allowed.contains(key)) {
        return Err("Unsupported WRITE parameter");
    }
    let res = h.params.contains_key("RESULT");
    let vis = h.params.contains_key("VISUAL");
    let log = h.params.contains_key("LOG");
    let utable = h.params.contains_key("UTABLE");
    if (!res && !vis && !log && !utable)
        || ["RESULT", "VISUAL", "LOG", "UTABLE"]
            .iter()
            .any(|key| h.params.get(*key).is_some_and(|v| !v.is_empty()))
    {
        return Err("WRITE requires a bare RESULT, LOG, UTABLE or VISUAL flag");
    }
    let frequency = match h.params.get("FREQUENCY") {
        Some(value) => value
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0 && *v <= i32::MAX as u32)
            .ok_or("WRITE FREQUENCY must be an integer between 1 and 2147483647")?,
        None => 1,
    };
    Ok(WriteFlags {
        res,
        vis,
        log,
        utable,
        frequency,
    })
}

#[cfg(test)]
#[path = "write_settings_tests.rs"]
mod tests;
