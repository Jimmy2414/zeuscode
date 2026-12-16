//! 🌐 The API client: .http files, variables from .env, curl's answer.
use std::collections::HashMap;
use zeus_app::model::http_client::*;

const FILE: &str = "@base = http://localhost:3000\n\n### Listar productos\nGET {{base}}/api/products?limit=5\nAuthorization: Bearer {{API_TOKEN}}\n\n### Crear producto\nPOST {{base}}/api/products\nContent-Type: application/json\n\n{\"name\": \"Lomo\"}\n";

#[test]
fn parses_requests_and_file_variables() {
    let (vars, reqs) = parse_http(FILE);
    assert_eq!(vars.get("base").map(String::as_str), Some("http://localhost:3000"));
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].title, "Listar productos");
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].headers, vec![("Authorization".to_string(), "Bearer {{API_TOKEN}}".to_string())]);
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].body.trim(), "{\"name\": \"Lomo\"}");
}

#[test]
fn env_and_substitution() {
    let env = parse_env("# comentario\nAPI_TOKEN=abc123\nQUOTED=\"hola mundo\"\nexport X=1\n");
    assert_eq!(env.get("API_TOKEN").map(String::as_str), Some("abc123"));
    assert_eq!(env.get("QUOTED").map(String::as_str), Some("hola mundo"));
    assert_eq!(env.get("X").map(String::as_str), Some("1"));
    let mut vars = HashMap::new();
    vars.insert("base".to_string(), "http://x".to_string());
    assert_eq!(substitute("{{base}}/a?t={{missing}}", &vars), "http://x/a?t={{missing}}");
}

#[test]
fn curl_answer_is_split() {
    let raw = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Id: 7\r\n\r\n{\"id\":7,\"name\":\"Lomo\"}";
    let r = parse_response(raw);
    assert_eq!(r.status, 201);
    assert_eq!(r.reason, "Created");
    assert!(r.headers.iter().any(|(k, v)| k == "X-Id" && v == "7"));
    assert_eq!(pretty_body(&r.body), "{\n  \"id\": 7,\n  \"name\": \"Lomo\"\n}");
    assert_eq!(pretty_body("texto plano"), "texto plano");
}
