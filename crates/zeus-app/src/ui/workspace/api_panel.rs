//! 🌐 API client: the project's `.zeuscode/requests/*.http` files, one ▶ per request; the answer
//! (status, time, headers and the body formatted) goes to the output panel. Secrets from `.env`
//! are filled in only when the request runs: the screen shows `{{NAME}}`.

use super::*;
use crate::model::http_client::{parse_env, parse_http, parse_response, pretty_body, substitute, Request};

const TEMPLATE: &str = "@base = http://localhost:3000\n\n### Ejemplo: listar\nGET {{base}}/api/health\n\n### Ejemplo: crear (las variables salen del .env, por ejemplo {{API_TOKEN}})\nPOST {{base}}/api/items\nContent-Type: application/json\n\n{\"nombre\": \"prueba\"}\n";

#[derive(Clone, Debug, Default)]
pub(crate) struct ApiView {
    /// (file, its requests)
    pub files: Vec<(PathBuf, Vec<Request>)>,
}

impl Workspace {
    fn requests_dir(&self) -> Option<PathBuf> {
        self.root.as_ref().map(|r| r.join(".zeuscode").join("requests"))
    }

    pub(super) fn refresh_api(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.requests_dir() else { return };
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_executor()
                .spawn(async move {
                    let mut list: Vec<PathBuf> = std::fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "http")).collect()).unwrap_or_default();
                    list.sort();
                    list.into_iter().map(|p| {
                        let reqs = std::fs::read_to_string(&p).map(|t| parse_http(&t).1).unwrap_or_default();
                        (p, reqs)
                    }).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.api.files = files;
                cx.notify();
            });
        })
        .detach();
    }

    fn new_requests_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.requests_dir() else { return };
        let path = dir.join("api.http");
        if !path.exists() && (std::fs::create_dir_all(&dir).is_err() || std::fs::write(&path, TEMPLATE).is_err()) {
            return;
        }
        self.open_file(path, window, cx);
        self.refresh_api(cx);
    }

    /// ▶: fills the variables (.env, .env.local, the file's @vars), runs curl, shows the answer.
    pub(super) fn run_request(&mut self, file: PathBuf, req: Request, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.output.lock().unwrap().clear();
        self.output.lock().unwrap().push_bytes(format!("▶ {} {}\n", req.method, req.url).as_bytes());
        self.show_output = true;
        self.set_bottom(BottomTab::Output, cx);
        let out = self.output.clone();
        cx.spawn(async move |this, cx| {
            let text = cx
                .background_executor()
                .spawn(async move {
                    let mut vars = parse_env(&std::fs::read_to_string(root.join(".env")).unwrap_or_default());
                    vars.extend(parse_env(&std::fs::read_to_string(root.join(".env.local")).unwrap_or_default()));
                    let file_vars = std::fs::read_to_string(&file).map(|t| parse_http(&t).0).unwrap_or_default();
                    for (k, v) in file_vars {
                        let v = substitute(&v, &vars);
                        vars.insert(k, v);
                    }
                    let url = substitute(&req.url, &vars);
                    let mut cmd = Command::new("curl.exe");
                    cmd.args(["-s", "-i", "-X", &req.method, "-w", "\n__ZEUS_MS__%{time_total}"]);
                    for (k, v) in &req.headers {
                        cmd.arg("-H").arg(format!("{k}: {}", substitute(v, &vars)));
                    }
                    let body = substitute(req.body.trim(), &vars);
                    let tmp = std::env::temp_dir().join(format!("zeus-req-{}.body", std::process::id()));
                    if !body.is_empty() && std::fs::write(&tmp, &body).is_ok() {
                        cmd.arg("--data-binary").arg(format!("@{}", tmp.display()));
                    }
                    cmd.arg(&url);
                    no_console_window(&mut cmd);
                    let res = cmd.output();
                    let _ = std::fs::remove_file(&tmp);
                    match res {
                        Ok(o) if o.status.success() => {
                            let raw = String::from_utf8_lossy(&o.stdout).into_owned();
                            let (raw, ms) = raw.rsplit_once("\n__ZEUS_MS__").map(|(a, b)| (a.to_string(), b.trim().parse::<f64>().unwrap_or(0.) * 1000.)).unwrap_or((raw, 0.));
                            let r = parse_response(&raw);
                            let headers: String = r.headers.iter().map(|(k, v)| format!("{k}: {v}\n")).collect();
                            format!("{} {} · {ms:.0} ms\n{headers}\n{}\n", r.status, r.reason, pretty_body(&r.body))
                        }
                        Ok(o) => format!("✖ {}\n", String::from_utf8_lossy(&o.stderr).trim()),
                        Err(e) => format!("✖ curl: {e}\n"),
                    }
                })
                .await;
            out.lock().unwrap().push_bytes(text.as_bytes());
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn render_api(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let method_color = |m: &str| match m {
            "GET" => theme.green,
            "POST" => theme.yellow,
            "DELETE" => theme.red,
            _ => theme.cyan,
        };
        let groups = self.api.files.iter().enumerate().map(|(fi, (file, reqs))| {
            let open = file.clone();
            v_flex()
                .child(
                    div()
                        .id(("api-file", fi))
                        .px_3()
                        .pt_2()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.foreground))
                        .child(file.file_name().map(|n| n.to_string_lossy().to_uppercase()).unwrap_or_default())
                        .on_click(cx.listener(move |this, _, window, cx| this.open_file(open.clone(), window, cx))),
                )
                .children(reqs.iter().enumerate().map(|(ri, r)| {
                    let (f, req) = (file.clone(), r.clone());
                    h_flex()
                        .px_3()
                        .py(px(3.))
                        .gap_2()
                        .child(div().w(px(46.)).flex_none().text_size(px(10.5)).font_family(theme.mono_font_family.clone()).text_color(method_color(&r.method)).child(r.method.clone()))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).text_color(theme.foreground).child(r.title.clone()))
                        .child(Button::new(("api-run", fi * 1000 + ri)).xsmall().ghost().label("▶").tooltip(t(LANG, "api.run")).on_click(cx.listener(move |this, _, _, cx| this.run_request(f.clone(), req.clone(), cx))))
                }))
        });
        v_flex()
            .id("api")
            .size_full()
            .overflow_y_scroll()
            .pb_2()
            .child(h_flex().px_3().pt_2().child(Button::new("api-new").small().ghost().label(t(LANG, "api.new")).on_click(cx.listener(|this, _, window, cx| this.new_requests_file(window, cx)))))
            .when(self.api.files.is_empty(), |d| d.child(div().px_3().py_1().text_xs().text_color(theme.muted_foreground).child(t(LANG, "api.none"))))
            .children(groups)
            .into_any_element()
    }
}
