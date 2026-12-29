//! Finds out whether GitHub has a newer version of this program, and downloads it.

use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::sync::Arc;

use openaurga_text::{t, tf};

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
        return Err(tf!("{who} sent something unexpected.", who = "GitHub").into());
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

/// More than any file of a release takes up.
pub const MAX_FILE: usize = 64 << 20;
const FILE_HOST: &str = "github.com";
const SUMS: &str = "SHA256SUMS.txt";

/// Gets a file over HTTPS. Its last argument takes percent.
pub type Fetch<'a> = &'a dyn Fn(&str, &str, &mut dyn FnMut(u8)) -> Result<Vec<u8>, String>;

/// Downloads a file of a release and compares it with the checksum that was published next to it.
pub fn download(version: &str, file: &str, fetch: Fetch, progress: &mut dyn FnMut(u8)) -> Result<Vec<u8>, String> {
    let path = |name: &str| format!("/yotoprules/OpenAurga/releases/download/v{version}/{name}");
    let sums = fetch(FILE_HOST, &path(SUMS), &mut |_| {})?;
    let sum = sum_of(&String::from_utf8_lossy(&sums), file).ok_or_else(|| tf!("version {version} has no checksum for {file}.", version, file))?;
    let data = fetch(FILE_HOST, &path(file), progress)?;
    let got: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if got != sum {
        return Err(t("the download was damaged. Try again.").into());
    }
    Ok(data)
}

/// Finds a file in the output of sha256sum.
fn sum_of(sums: &str, file: &str) -> Option<String> {
    let line = |l: &str| {
        let (sum, name) = l.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == file && sum.len() == 64).then(|| sum.to_lowercase())
    };
    sums.lines().find_map(|l| line(l.trim_end()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Downloading(u8),
    /// From here on it can't be cancelled.
    Installing,
}

/// One update that is under way. Either it is cancelled or it gets installed, never both.
#[derive(Debug, Clone, Default)]
pub struct Going(Arc<AtomicU8>);

impl Going {
    fn decide(&self, how: u8) -> bool {
        self.0.compare_exchange(0, how, SeqCst, SeqCst).is_ok()
    }

    /// Returns false if it is already being installed.
    pub fn cancel(&self) -> bool {
        self.decide(1)
    }

    /// Asked before anything is replaced. Returns false if the user has cancelled.
    pub fn install(&self) -> bool {
        self.decide(2)
    }
}

impl PartialEq for Going {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Going {}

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

    #[test]
    fn only_undamaged_files_get_through() {
        // The checksum of "abc", from the standard.
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let try_with = |sums: String, data: &'static [u8]| {
            let fetch = move |host: &str, path: &str, _: &mut dyn FnMut(u8)| {
                assert_eq!(host, "github.com");
                let name = path.strip_prefix("/yotoprules/OpenAurga/releases/download/v1.2.3/").unwrap();
                Ok(if name == SUMS { sums.clone().into_bytes() } else { data.to_vec() })
            };
            download("1.2.3", "a.exe", &fetch, &mut |_| {})
        };
        assert_eq!(try_with(format!("{}  b.exe\n{sum}  a.exe\n", "0".repeat(64)), b"abc"), Ok(b"abc".to_vec()));
        assert_eq!(try_with(format!("{sum} *a.exe\r\n"), b"abc"), Ok(b"abc".to_vec()));
        for (sums, data) in [
            (format!("{sum}  a.exe"), &b"abd"[..]),
            (format!("{sum}  a.exe"), b""),
            (format!("{sum}  a.exe.txt"), b"abc"),
            ("  a.exe".into(), b"abc"),
            ("Not Found".into(), b"abc"),
        ] {
            assert!(try_with(sums, data).is_err());
        }
    }

    #[test]
    fn an_update_is_cancelled_or_installed() {
        let (a, b) = (Going::default(), Going::default());
        assert!(a.clone().cancel() && !a.install());
        assert!(b.clone().install() && !b.cancel());
        assert!(a == a.clone() && a != b);
    }
}
