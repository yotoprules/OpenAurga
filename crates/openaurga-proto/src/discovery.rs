pub fn request(local_port: u16, unix_ms: u128) -> String {
    format!("mdc[{local_port}]={unix_ms}|0")
}

#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub fields: Vec<(String, String)>,
}

impl Reply {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(data);
        let mut rest = text.as_ref();
        let mut fields = Vec::new();
        while let Some((key, after)) = rest.split_once("=\"") {
            let Some((value, after)) = after.split_once('"') else { break };
            fields.push((key.trim().to_string(), value.to_string()));
            rest = after;
        }
        (!fields.is_empty()).then_some(Self { fields })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn major_version(&self) -> Option<u32> {
        self.get("version")?.split('.').next()?.trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_reply() {
        let r = Reply::parse(b"mds=\"Living room\" id=\"ab\"\r\nversion=\"2.1.0.4\" secured=\"1\"").unwrap();
        assert_eq!(r.get("mds"), Some("Living room"));
        assert_eq!(r.get("secured"), Some("1"));
        assert_eq!(r.major_version(), Some(2));
        assert!(Reply::parse(b"hello").is_none());
    }
}
