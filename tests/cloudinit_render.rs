use bazzctl::compose::types::*;
use bazzctl::vm::cloudinit::CloudInitData;

#[test]
fn test_cloudinit_data_from_service() {
    let service = Service {
        image: Some("nginx:latest".to_string()),
        container_name: Some("my-web".to_string()),
        ports: Some(vec!["8080:80".to_string()]),
        environment: Some(EnvList::List(vec!["FOO=bar".to_string()])),
        env_file: None,
        volumes: Some(vec!["./data:/var/lib/data:ro".to_string()]),
        depends_on: None,
        networks: None,
        restart: Some("always".to_string()),
        command: Some(StringOrList::String("nginx -g 'daemon off;'".to_string())),
        healthcheck: None,
    };

    let data =
        CloudInitData::from_service("test-id", "web", &service, "ssh-ed25519 AAAA...").unwrap();

    assert_eq!(data.id, "test-id");
    assert_eq!(data.name, "web");
    assert_eq!(data.image, "nginx:latest");
    assert_eq!(data.container_name, "my-web");
    assert_eq!(data.restart, "always");
    assert_eq!(data.environment, vec![("FOO".to_string(), "bar".to_string())]);
    assert_eq!(data.ports.len(), 1);
    assert_eq!(data.ports[0].host_port, 8080);
    assert_eq!(data.ports[0].container_port, 80);
    assert_eq!(data.volumes.len(), 1);
    assert!(data.volumes[0].read_only);
    assert_eq!(data.command, Some("nginx -g 'daemon off;'".to_string()));
}

#[test]
fn test_cloudinit_data_defaults() {
    let service = Service {
        image: Some("redis:alpine".to_string()),
        container_name: None,
        ports: None,
        environment: None,
        env_file: None,
        volumes: None,
        depends_on: None,
        networks: None,
        restart: None,
        command: None,
        healthcheck: None,
    };

    let data =
        CloudInitData::from_service("id2", "cache", &service, "ssh-ed25519 BBB...").unwrap();

    assert_eq!(data.container_name, "cache"); // falls back to service key
    assert_eq!(data.restart, "no");
    assert!(data.environment.is_empty());
    assert!(data.ports.is_empty());
    assert!(data.volumes.is_empty());
    assert!(data.command.is_none());
}

#[test]
fn test_cloudinit_data_env_map_format() {
    let mut map = indexmap::IndexMap::new();
    map.insert("DB_HOST".to_string(), "localhost".to_string());
    map.insert("DB_PORT".to_string(), "5432".to_string());

    let service = Service {
        image: Some("app".to_string()),
        container_name: None,
        ports: None,
        environment: Some(EnvList::Map(map)),
        env_file: None,
        volumes: None,
        depends_on: None,
        networks: None,
        restart: None,
        command: None,
        healthcheck: None,
    };

    let data = CloudInitData::from_service("id3", "app", &service, "key").unwrap();
    assert_eq!(data.environment.len(), 2);
    assert_eq!(data.environment[0], ("DB_HOST".to_string(), "localhost".to_string()));
}
