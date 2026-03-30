use std::path::PathBuf;

use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct ComposeFile {
    pub version: Option<String>,
    pub services: IndexMap<String, Service>,
    pub networks: Option<IndexMap<String, serde_yaml::Value>>,
    pub volumes: Option<IndexMap<String, serde_yaml::Value>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Service {
    pub image: Option<String>,
    pub container_name: Option<String>,
    pub ports: Option<Vec<String>>,
    pub environment: Option<EnvList>,
    pub env_file: Option<Vec<String>>,
    pub volumes: Option<Vec<String>>,
    pub depends_on: Option<DependsOn>,
    pub networks: Option<Vec<String>>,
    pub restart: Option<String>,
    pub command: Option<StringOrList>,
    pub healthcheck: Option<Healthcheck>,
}

impl Service {
    pub fn container_name_or(&self, service_key: &str) -> String {
        self.container_name
            .clone()
            .unwrap_or_else(|| service_key.to_string())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Healthcheck {
    pub test: Vec<String>,
    pub interval: Option<String>,
    pub timeout: Option<String>,
    pub retries: Option<u32>,
    pub start_period: Option<String>,
}

// Handles both list ["KEY=VALUE"] and map {KEY: VALUE} formats
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum EnvList {
    List(Vec<String>),
    Map(IndexMap<String, String>),
}

impl EnvList {
    pub fn to_pairs(&self) -> Vec<(String, String)> {
        match self {
            EnvList::List(list) => list
                .iter()
                .filter_map(|s| {
                    let (k, v) = s.split_once('=')?;
                    Some((k.to_string(), v.to_string()))
                })
                .collect(),
            EnvList::Map(map) => map
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }
}

// Handles both list ["db"] and map {db: {condition: ...}} formats
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DependsOn {
    List(Vec<String>),
    Map(IndexMap<String, serde_yaml::Value>),
}

impl DependsOn {
    pub fn service_names(&self) -> Vec<String> {
        match self {
            DependsOn::List(list) => list.clone(),
            DependsOn::Map(map) => map.keys().cloned().collect(),
        }
    }
}

// Handles both string and list command formats
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum StringOrList {
    String(String),
    List(Vec<String>),
}

impl StringOrList {
    pub fn to_string_arg(&self) -> String {
        match self {
            StringOrList::String(s) => s.clone(),
            StringOrList::List(parts) => parts.join(" "),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedPort {
    pub host_port: u16,
    pub container_port: u16,
    pub protocol: String,
}

impl ParsedPort {
    pub fn parse_all(ports: &Option<Vec<String>>) -> anyhow::Result<Vec<Self>> {
        ports
            .as_ref()
            .map(|ps| ps.iter().map(|p| Self::parse(p)).collect::<anyhow::Result<Vec<_>>>())
            .transpose()
            .map(|v| v.unwrap_or_default())
    }

    pub fn parse(s: &str) -> anyhow::Result<Self> {
        let (port_part, protocol) = if let Some((p, proto)) = s.rsplit_once('/') {
            (p, proto.to_string())
        } else {
            (s, "tcp".to_string())
        };

        let (host, container) = port_part
            .split_once(':')
            .ok_or_else(|| anyhow::anyhow!("invalid port format: {s}"))?;

        Ok(ParsedPort {
            host_port: host.parse().map_err(|_| {
                anyhow::anyhow!("invalid host port '{host}' in: {s}")
            })?,
            container_port: container.parse().map_err(|_| {
                anyhow::anyhow!("invalid container port '{container}' in: {s}")
            })?,
            protocol,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ParsedVolume {
    pub host_path: PathBuf,
    pub container_path: String,
    pub read_only: bool,
}

impl ParsedVolume {
    pub fn parse_all(volumes: &Option<Vec<String>>) -> anyhow::Result<Vec<Self>> {
        volumes
            .as_ref()
            .map(|vs| vs.iter().map(|v| Self::parse(v)).collect::<anyhow::Result<Vec<_>>>())
            .transpose()
            .map(|v| v.unwrap_or_default())
    }

    pub fn parse(s: &str) -> anyhow::Result<Self> {
        let parts: Vec<&str> = s.splitn(3, ':').collect();
        match parts.len() {
            2 => Ok(ParsedVolume {
                host_path: PathBuf::from(parts[0]),
                container_path: parts[1].to_string(),
                read_only: false,
            }),
            3 => Ok(ParsedVolume {
                host_path: PathBuf::from(parts[0]),
                container_path: parts[1].to_string(),
                read_only: parts[2] == "ro",
            }),
            _ => anyhow::bail!("invalid volume format: {s}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- ParsedPort tests ---

    #[test]
    fn test_parse_port_basic() {
        let p = ParsedPort::parse("8080:80").unwrap();
        assert_eq!(p.host_port, 8080);
        assert_eq!(p.container_port, 80);
        assert_eq!(p.protocol, "tcp");
    }

    #[test]
    fn test_parse_port_udp() {
        let p = ParsedPort::parse("5353:53/udp").unwrap();
        assert_eq!(p.host_port, 5353);
        assert_eq!(p.container_port, 53);
        assert_eq!(p.protocol, "udp");
    }

    #[test]
    fn test_parse_port_invalid_no_colon() {
        assert!(ParsedPort::parse("8080").is_err());
    }

    #[test]
    fn test_parse_port_invalid_not_number() {
        assert!(ParsedPort::parse("abc:80").is_err());
    }

    // --- ParsedVolume tests ---

    #[test]
    fn test_parse_volume_basic() {
        let v = ParsedVolume::parse("./data:/var/lib/data").unwrap();
        assert_eq!(v.host_path, PathBuf::from("./data"));
        assert_eq!(v.container_path, "/var/lib/data");
        assert!(!v.read_only);
    }

    #[test]
    fn test_parse_volume_read_only() {
        let v = ParsedVolume::parse("./data:/var/lib/data:ro").unwrap();
        assert!(v.read_only);
    }

    #[test]
    fn test_parse_volume_invalid() {
        assert!(ParsedVolume::parse("nopath").is_err());
    }
}
