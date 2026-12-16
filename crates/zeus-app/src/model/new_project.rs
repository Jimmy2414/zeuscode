//! "Nuevo proyecto": the questions are asked inside ZeusCode, then the official generator runs with
//! no questions of its own. The exact commands are shown before running, to learn from them.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Next,
    Vite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub kind: Kind,
    pub name: String,
    pub parent: PathBuf,
    pub ts: bool,
    pub tailwind: bool,
    pub eslint: bool,
    /// Next only.
    pub app_router: bool,
    /// Next only.
    pub src_dir: bool,
    /// What Claude builds on top of the generated project (None = just the generator).
    pub template: Template,
}

/// Stage 3 templates: the generator makes the project, then Claude builds the base (by the mode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Template {
    #[default]
    None,
    Landing,
    Crud,
    Ecommerce,
    Api,
}

impl Template {
    pub const ALL: [Template; 5] = [Template::None, Template::Landing, Template::Crud, Template::Ecommerce, Template::Api];

    pub fn key(self) -> &'static str {
        match self {
            Template::None => "newp.tpl_none",
            Template::Landing => "newp.tpl_landing",
            Template::Crud => "newp.tpl_crud",
            Template::Ecommerce => "newp.tpl_ecommerce",
            Template::Api => "newp.tpl_api",
        }
    }
}

/// The request for Claude after the generator, for a template.
pub fn template_prompt(t: Template, name: &str) -> Option<String> {
    let what = match t {
        Template::None => return None,
        Template::Landing => "una landing page: hero, beneficios, testimonios, preguntas frecuentes y un formulario de contacto, responsive y accesible",
        Template::Crud => "un CRUD con login: autenticación con Supabase (email y contraseña), una tabla de ejemplo con listar, crear, editar y borrar, RLS por usuario y una migración con sus GRANT",
        Template::Ecommerce => "un e-commerce simple: catálogo de productos, detalle, carrito guardado en el navegador y un checkout de ejemplo (sin pagos reales), con Supabase para los productos",
        Template::Api => "una API REST: rutas para un recurso de ejemplo (GET, POST, PUT, DELETE) con validación de datos, errores claros y un archivo .zeuscode/requests/api.http para probarla",
    };
    Some(format!(
        "Este proyecto ({name}) se acaba de generar. Armá encima {what}. Usá lo que ya trae el proyecto,          dejá tests para lo principal y un README con cómo correrlo. Contame el plan en una lista corta antes de escribir."
    ))
}

impl Default for NewProject {
    fn default() -> Self {
        NewProject { kind: Kind::Next, name: String::new(), parent: PathBuf::new(), ts: true, tailwind: true, eslint: true, app_router: true, src_dir: false, template: Template::None }
    }
}

impl NewProject {
    pub fn dir(&self) -> PathBuf {
        self.parent.join(&self.name)
    }
}

/// Lowercase letters, digits and `-`, starting with a letter or digit (a valid npm package name).
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `Err` holds the locale key of the message to show.
pub fn validate(p: &NewProject) -> Result<(), &'static str> {
    if !valid_name(&p.name) {
        return Err("newp.invalid_name");
    }
    if !p.parent.is_dir() {
        return Err("newp.no_parent");
    }
    if p.dir().exists() {
        return Err("newp.exists");
    }
    Ok(())
}

/// The shell lines, in order; they run joined with ` && ` from `parent`.
pub fn commands(p: &NewProject) -> Vec<String> {
    let flag = |on: bool, yes: &str, no: &str| if on { yes.to_string() } else { no.to_string() };
    match p.kind {
        Kind::Next => vec![format!(
            r#"npx --yes create-next-app@latest {} {} {} {} {} {} --use-npm --import-alias "@/*" --yes"#,
            p.name,
            flag(p.ts, "--ts", "--js"),
            flag(p.tailwind, "--tailwind", "--no-tailwind"),
            flag(p.eslint, "--eslint", "--no-eslint"),
            flag(p.app_router, "--app", "--no-app"),
            flag(p.src_dir, "--src-dir", "--no-src-dir"),
        )],
        Kind::Vite => {
            let template = if p.ts { "react-ts" } else { "react" };
            let mut v = vec![format!("npm create vite@latest {} -- --template {template}", p.name), format!("cd {}", p.name), "npm install".to_string()];
            if p.tailwind {
                v.push("npm install tailwindcss @tailwindcss/vite".to_string());
            }
            v
        }
    }
}

/// Open the new folder only when the generator finished well and the folder is there.
pub fn should_open(exit_ok: bool, dir_exists: bool) -> bool {
    exit_ok && dir_exists
}

/// Adds the Tailwind plugin to a Vite config (`vite.config.ts/js`). Applying it twice changes nothing.
pub fn vite_tailwind_patch(config: &str) -> String {
    if config.contains("@tailwindcss/vite") {
        return config.to_string();
    }
    let mut out = format!("import tailwindcss from '@tailwindcss/vite'\n{config}");
    if let Some(i) = out.find("plugins: [") {
        if let Some(end) = out[i..].find(']') {
            let at = i + end;
            let inside = out[i + "plugins: [".len()..at].trim().to_string();
            let sep = if inside.is_empty() { "" } else { ", " };
            out.insert_str(at, &format!("{sep}tailwindcss()"));
        }
    }
    out
}

/// Puts `@import "tailwindcss";` at the top of the main CSS. Applying it twice changes nothing.
pub fn css_tailwind_patch(css: &str) -> String {
    if css.contains("@import \"tailwindcss\"") {
        return css.to_string();
    }
    format!("@import \"tailwindcss\";\n\n{css}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Waiting,
    /// Stopped, or replaced by another program (its exit code is not the generator's).
    Cancelled,
    Finished(bool),
}

/// How the generator run with process id `generator` is doing, given the output panel's current
/// process and how the last one ended.
pub fn generator_outcome(current_pid: Option<u32>, generator: u32, last_exit: Option<bool>) -> Outcome {
    match (current_pid, last_exit) {
        (Some(pid), _) if pid != generator => Outcome::Cancelled,
        (None, _) => Outcome::Cancelled,
        (Some(_), None) => Outcome::Waiting,
        (Some(_), Some(ok)) => Outcome::Finished(ok),
    }
}
