//! Stage 3 · Tasks the AI does from a command (they go through the chat, so the mode applies:
//! in 🎓 Pistas they become hints and skeletons, never the finished work).

/// 🏗️ A new app: questions first, then 2–3 architectures to choose from.
pub fn architecture_new() -> String {
    "Quiero armar una app nueva. Antes de proponer nada, preguntame en una sola tanda: qué app es, \
     para cuántos usuarios, qué datos guarda y si necesita login, pagos o tiempo real. \
     Con mis respuestas, proponé 2 o 3 arquitecturas, cada una con un título en su propia línea como \
     \"**Opción A — …**\", un diagrama en texto (cajas y flechas) y sus pros y contras para mi caso. \
     Preferí el stack que manejo (Next.js + Supabase) salvo que haya una razón clara. \
     Cuando elija una, generá el esqueleto del proyecto."
        .to_string()
}

/// 🔍 Review the open project: structure, dependencies, weak points, improvements by impact.
pub fn architecture_review(project: &str, top_files: &[String]) -> String {
    let files = top_files.iter().take(40).map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n");
    format!(
        "Revisá la arquitectura del proyecto {project}. Mirá la estructura, el package.json y los puntos \
         débiles (acoplamiento, seguridad, rendimiento, tests que faltan). Archivos principales:\n{files}\n\n\
         Proponé de 3 a 5 mejoras ordenadas por impacto, cada una con un título en su propia línea como \
         \"**Opción A — …**\" y qué gano, qué cuesta y qué toca. No cambies nada hasta que elija cuáles aplicar."
    )
}

/// 🧪 A test for the function under the cursor, with the project's runner.
pub fn create_test(file: &str, line: u32, code_line: &str, runner: Option<&str>) -> String {
    let with = match runner {
        Some("vitest") => "Vitest",
        Some("jest") => "Jest",
        Some("playwright") => "Playwright",
        _ => "el runner nativo de Node (node:test)",
    };
    format!(
        "Creá un test con {with} para la función de {file}:{line} (`{}`). Cubrí el caso normal, los bordes \
         y un error esperado. Poné el archivo junto a los otros tests del proyecto, o al lado del archivo si no hay.",
        code_line.trim()
    )
}

/// The test runner the project uses, from its package.json.
pub fn test_runner(package_json: &str) -> Option<&'static str> {
    let v: serde_json::Value = serde_json::from_str(package_json).ok()?;
    let has = |n: &str| v["devDependencies"].get(n).is_some() || v["dependencies"].get(n).is_some();
    ["vitest", "jest", "@playwright/test"].into_iter().find(|n| has(n)).map(|n| if n == "@playwright/test" { "playwright" } else { n })
}
