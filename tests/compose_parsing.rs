use bazzctl::compose::parser::load_compose;
use bazzctl::compose::types::*;
use std::io::Write;

fn write_temp_compose(content: &str) -> tempfile::NamedTempFile {
    let mut f = tempfile::NamedTempFile::new().unwrap();
    f.write_all(content.as_bytes()).unwrap();
    f.flush().unwrap();
    f
}

#[test]
fn test_parse_minimal_compose() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx:latest
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    assert_eq!(compose.services.len(), 1);
    assert_eq!(
        compose.services["web"].image.as_deref(),
        Some("nginx:latest")
    );
}

#[test]
fn test_parse_multiple_services() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    ports:
      - "8080:80"
  db:
    image: postgres:15
    environment:
      - POSTGRES_PASSWORD=secret
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    assert_eq!(compose.services.len(), 2);
    assert!(compose.services.contains_key("web"));
    assert!(compose.services.contains_key("db"));
}

#[test]
fn test_parse_environment_map_format() {
    let f = write_temp_compose(
        r#"
services:
  app:
    image: app
    environment:
      KEY1: value1
      KEY2: value2
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let env = compose.services["app"].environment.as_ref().unwrap();
    let pairs = env.to_pairs();
    assert_eq!(pairs.len(), 2);
}

#[test]
fn test_parse_depends_on_list() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    depends_on:
      - db
  db:
    image: postgres
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let deps = compose.services["web"]
        .depends_on
        .as_ref()
        .unwrap()
        .service_names();
    assert_eq!(deps, vec!["db"]);
}

#[test]
fn test_parse_depends_on_map() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    depends_on:
      db:
        condition: service_started
  db:
    image: postgres
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let deps = compose.services["web"]
        .depends_on
        .as_ref()
        .unwrap()
        .service_names();
    assert_eq!(deps, vec!["db"]);
}

#[test]
fn test_parse_command_string() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    command: "nginx -g 'daemon off;'"
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let cmd = compose.services["web"].command.as_ref().unwrap();
    assert_eq!(cmd.to_string_arg(), "nginx -g 'daemon off;'");
}

#[test]
fn test_parse_command_list() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    command: ["nginx", "-g", "daemon off;"]
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let cmd = compose.services["web"].command.as_ref().unwrap();
    assert_eq!(cmd.to_string_arg(), "nginx -g daemon off;");
}

#[test]
fn test_parse_unsupported_fields_ignored() {
    let f = write_temp_compose(
        r#"
services:
  web:
    image: nginx
    build: ./web
    deploy:
      replicas: 3
    secrets:
      - my_secret
"#,
    );
    // Should parse without error — unsupported fields silently ignored
    let compose = load_compose(f.path()).unwrap();
    assert_eq!(compose.services.len(), 1);
}

#[test]
fn test_reject_missing_image() {
    let f = write_temp_compose(
        r#"
services:
  web:
    ports:
      - "8080:80"
"#,
    );
    assert!(load_compose(f.path()).is_err());
}

#[test]
fn test_reject_duplicate_host_port() {
    let f = write_temp_compose(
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
    let err = load_compose(f.path()).unwrap_err();
    assert!(err.to_string().contains("8080"));
}

#[test]
fn test_parse_healthcheck() {
    let f = write_temp_compose(
        r#"
services:
  db:
    image: postgres
    healthcheck:
      test: ["CMD", "pg_isready"]
      interval: 10s
      timeout: 5s
      retries: 3
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    let hc = compose.services["db"].healthcheck.as_ref().unwrap();
    assert_eq!(hc.test, vec!["CMD", "pg_isready"]);
    assert_eq!(hc.interval.as_deref(), Some("10s"));
    assert_eq!(hc.retries, Some(3));
}

#[test]
fn test_parse_version_field_ignored() {
    let f = write_temp_compose(
        r#"
version: "3.8"
services:
  web:
    image: nginx
"#,
    );
    let compose = load_compose(f.path()).unwrap();
    assert_eq!(compose.version.as_deref(), Some("3.8"));
}
