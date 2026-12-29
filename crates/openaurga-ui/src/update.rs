//! Finds out whether GitHub has a newer version of this program.

pub const HOST: &str = "api.github.com";
/// Newest first. Includes pre-releases, which GitHub's "latest" address leaves out.
pub const PATH: &str = "/repos/yotoprules/OpenAurga/releases?per_page=10";

/// What a check found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Release {
    Newer(String),
    UpToDate,
    /// Nothing has been published yet.
    None,
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

/// Compares GitHub's list of releases with the running version. `Err` if it isn't such a list.
pub fn compare(list: &str, running: &str) -> Result<Release, String> {
    if !list.trim_start().starts_with('[') {
        return Err("GitHub sent something unexpected.".into());
    }
    // Quotes inside a release's own text are escaped, so this only finds the real field.
    let compact: String = list.chars().filter(|c| !c.is_whitespace()).collect();
    let tags = compact.split("\"tag_name\":\"").skip(1).filter_map(|rest| rest.split('"').next());
    let newest = tags.filter_map(|t| numbers(t.strip_prefix('v')?)).max();
    Ok(match newest {
        None => Release::None,
        Some(n) if Some(n) > numbers(running) => Release::Newer(n.map(|p| p.to_string()).join(".")),
        Some(_) => Release::UpToDate,
    })
}

/// The page with the downloads of a version.
pub fn page(version: &str) -> String {
    format!("https://github.com/yotoprules/OpenAurga/releases/tag/v{version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        let list = r#"[{"tag_name": "v0.3.1", "body": "says \"tag_name\": \"v9.0.0\" in text"}, {"tag_name":"v0.10.0"}, {"tag_name":"test"}]"#;
        assert_eq!(compare(list, "0.3.0"), Ok(Release::Newer("0.10.0".into())));
        assert_eq!(compare(list, "0.10.0"), Ok(Release::UpToDate));
        assert_eq!(compare(list, "1.0.0"), Ok(Release::UpToDate));
        assert_eq!(compare(" [ ]", "0.3.0"), Ok(Release::None));
        assert!(compare("{\"message\":\"Not Found\"}", "0.3.0").is_err());
        for bad in ["1.2", "1.2.3.4", "1.2.x", ""] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
    }
}
