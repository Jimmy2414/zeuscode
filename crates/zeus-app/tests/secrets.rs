//! 🛡️ Secret guard before a message goes to Claude (H-10).
use zeus_app::model::secrets::looks_secret;

#[test]
fn finds_common_secrets() {
    assert_eq!(looks_secret("mi clave sk-ant-api03-AbCdEf1234567890abcdef1234567890"), Some("Anthropic"));
    assert_eq!(looks_secret("token ghp_1234567890abcdefghijABCDEFGHIJ123456"), Some("GitHub"));
    assert_eq!(looks_secret("AKIAIOSFODNN7EXAMPLE"), Some("AWS"));
    assert_eq!(looks_secret("-----BEGIN RSA PRIVATE KEY-----\nMIIE"), Some("clave privada"));
    assert_eq!(looks_secret("SUPABASE_SERVICE_ROLE_KEY=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoic2VydmljZV9yb2xlIn0.abc"), Some("Supabase service role"));
    assert_eq!(looks_secret("OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz123456"), Some("OpenAI"));
}

#[test]
fn normal_text_passes() {
    assert_eq!(looks_secret("arreglá el login, el token se guarda en una cookie"), None);
    assert_eq!(looks_secret("usá la variable SUPABASE_URL"), None);
    assert_eq!(looks_secret("la anon key es pública"), None);
}
