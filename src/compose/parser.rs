use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use anyhow::{bail, Context, Result};

use super::types::{ComposeFile, ParsedPort};

pub fn load_compose(path: &Path) -> Result<ComposeFile> {
    let contents =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let compose: ComposeFile =
        serde_yaml::from_str(&contents).with_context(|| "failed to parse compose file")?;
    validate(&compose)?;
    Ok(compose)
}

fn validate(compose: &ComposeFile) -> Result<()> {
    for (name, service) in &compose.services {
        if service.image.is_none() {
            bail!(
                "service '{name}' has no 'image' field. \
                 bazzctl requires an image for every service."
            );
        }
    }

    let mut seen_ports: HashMap<u16, String> = HashMap::new();
    for (name, service) in &compose.services {
        if let Some(ports) = &service.ports {
            for port_str in ports {
                let parsed = ParsedPort::parse(port_str)
                    .with_context(|| format!("service '{name}': bad port '{port_str}'"))?;
                if let Some(other) = seen_ports.get(&parsed.host_port) {
                    bail!(
                        "host port {port} is used by both service '{other}' and '{name}'. \
                         Each host port can only be mapped once.",
                        port = parsed.host_port
                    );
                }
                seen_ports.insert(parsed.host_port, name.clone());
            }
        }
    }

    let order = topological_sort(compose)?;
    let total_sorted: usize = order.iter().map(|w| w.len()).sum();
    if total_sorted != compose.services.len() {
        bail!("circular dependency detected in depends_on");
    }

    Ok(())
}

/// Returns services in boot order (dependencies first).
/// Services with no dependency relationship are grouped at the same depth level.
pub fn topological_sort(compose: &ComposeFile) -> Result<Vec<Vec<String>>> {
    let service_names: HashSet<&str> = compose.services.keys().map(|s| s.as_str()).collect();

    // Build adjacency list and in-degree map
    let mut in_degree: HashMap<&str, usize> = HashMap::new();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();

    for name in &service_names {
        in_degree.entry(name).or_insert(0);
    }

    for (name, service) in &compose.services {
        if let Some(deps) = &service.depends_on {
            for dep in deps.service_names() {
                if !service_names.contains(dep.as_str()) {
                    bail!(
                        "service '{name}' depends on '{dep}', which is not defined in the compose file"
                    );
                }
                dependents
                    .entry(compose.services.get_key_value(&dep).unwrap().0.as_str())
                    .or_default()
                    .push(name.as_str());
                *in_degree.entry(name.as_str()).or_insert(0) += 1;
            }
        }
    }

    // Kahn's algorithm — collect by wave (depth level)
    let mut queue: VecDeque<&str> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&name, _)| name)
        .collect();

    let mut waves: Vec<Vec<String>> = Vec::new();
    let mut visited = 0usize;

    while !queue.is_empty() {
        let wave: Vec<&str> = queue.drain(..).collect();
        visited += wave.len();

        for &node in &wave {
            if let Some(deps) = dependents.get(node) {
                for &dep in deps {
                    let deg = in_degree.get_mut(dep).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(dep);
                    }
                }
            }
        }

        waves.push(wave.into_iter().map(|s| s.to_string()).collect());
    }

    if visited != service_names.len() {
        bail!("circular dependency detected in depends_on");
    }

    Ok(waves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_compose(yaml: &str) -> ComposeFile {
        serde_yaml::from_str(yaml).unwrap()
    }

    #[test]
    fn test_toposort_linear_chain() {
        let c = make_compose(
            r#"
services:
  a:
    image: a
    depends_on: [b]
  b:
    image: b
    depends_on: [c]
  c:
    image: c
"#,
        );
        let waves = topological_sort(&c).unwrap();
        assert_eq!(waves.len(), 3);
        assert_eq!(waves[0], vec!["c"]);
        assert_eq!(waves[1], vec!["b"]);
        assert_eq!(waves[2], vec!["a"]);
    }

    #[test]
    fn test_toposort_diamond() {
        let c = make_compose(
            r#"
services:
  a:
    image: a
    depends_on: [b, c]
  b:
    image: b
    depends_on: [d]
  c:
    image: c
    depends_on: [d]
  d:
    image: d
"#,
        );
        let waves = topological_sort(&c).unwrap();
        assert_eq!(waves[0], vec!["d"]);
        // b and c should be in the same wave (order within wave may vary)
        assert_eq!(waves[1].len(), 2);
        assert!(waves[1].contains(&"b".to_string()));
        assert!(waves[1].contains(&"c".to_string()));
        assert_eq!(waves[2], vec!["a"]);
    }

    #[test]
    fn test_toposort_independent() {
        let c = make_compose(
            r#"
services:
  a:
    image: a
  b:
    image: b
  c:
    image: c
"#,
        );
        let waves = topological_sort(&c).unwrap();
        assert_eq!(waves.len(), 1);
        assert_eq!(waves[0].len(), 3);
    }

    #[test]
    fn test_toposort_circular() {
        let c = make_compose(
            r#"
services:
  a:
    image: a
    depends_on: [b]
  b:
    image: b
    depends_on: [a]
"#,
        );
        assert!(topological_sort(&c).is_err());
    }

    #[test]
    fn test_validate_missing_image() {
        let c = make_compose(
            r#"
services:
  web:
    ports:
      - "8080:80"
"#,
        );
        assert!(validate(&c).is_err());
    }

    #[test]
    fn test_validate_duplicate_host_port() {
        let c = make_compose(
            r#"
services:
  web:
    image: nginx
    ports:
      - "8080:80"
  api:
    image: api
    ports:
      - "8080:3000"
"#,
        );
        let err = validate(&c).unwrap_err();
        assert!(err.to_string().contains("8080"));
    }
}
