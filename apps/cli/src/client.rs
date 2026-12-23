use super::*;
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header::{COOKIE, ORIGIN, SET_COOKIE},
};
#[cfg(target_os = "macos")]
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
#[cfg(target_os = "macos")]
fn service() -> String {
    std::env::var("LGI_PROFILE")
        .ok()
        .filter(|p| !p.is_empty())
        .map(|p| format!("linggan.lgi.{p}"))
        .unwrap_or_else(|| "linggan.lgi".into())
}
pub struct Api {
    http: Client,
    pub(super) base: String,
    token: Option<String>,
}
impl Api {
    pub fn new(args: &Args) -> Result<Self> {
        let server = args
            .server
            .clone()
            .or_else(|| std::env::var("LGI_SERVER").ok())
            .unwrap_or_else(|| "https://intelligence.lingganboom.fun".into());
        let url = url::Url::parse(&server).map_err(|_| bad("服务地址无效"))?;
        if url.scheme() != "https"
            && !(url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
        {
            return Err(bad("远程服务需要 HTTPS"));
        }
        let base = url.origin().ascii_serialization();
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| bad("无法建立 HTTP 客户端"))?;
        let token = std::env::var("LGI_SESSION").ok().filter(|s| !s.is_empty());
        #[cfg(target_os = "macos")]
        let token = token.or_else(|| {
            get_generic_password(&service(), &base)
                .ok()
                .and_then(|v| String::from_utf8(v).ok())
        });
        Ok(Self { http, base, token })
    }
    fn request(&self, path: &str, body: Option<&Value>) -> Result<Response> {
        let url = format!("{}{path}", self.base);
        let mut req: RequestBuilder = if let Some(v) = body {
            self.http.post(url).json(v)
        } else {
            self.http.get(url)
        };
        if let Some(token) = &self.token {
            req = req.header(COOKIE, format!("linggan_ops_session={token}"))
        }
        let res = req
            .header(ORIGIN, &self.base)
            .send()
            .map_err(|_| (8, "服务未返回结果，请先核对原请求".into()))?;
        if res.status().is_success() {
            return Ok(res);
        }
        if res.status().as_u16() == 404 && path.starts_with("/api/local/note-jobs/diagnostics") {
            return Err((4, "diagnostics_not_found".into()));
        }
        let code = match res.status().as_u16() {
            401 | 403 => 3,
            400 | 422 => 2,
            409 => 8,
            500..=599 => 8,
            _ => 4,
        };
        let reason = res.json::<Value>().unwrap_or(Value::Null);
        let code = if reason["outcome"] == "rejected"
            || matches!(
                reason["code"].as_str(),
                Some(
                    "link_unresolved"
                        | "signed_share_required"
                        | "domain_not_active"
                        | "target_requires_review"
                )
            ) {
            4
        } else {
            code
        };
        Err((
            code,
            reason["code"]
                .as_str()
                .or(reason["error"].as_str())
                .unwrap_or("请求未完成，请核对权限和服务版本")
                .into(),
        ))
    }
    pub fn get(&self, path: &str) -> Result<Value> {
        let res = self.request(path, None)?;
        if res
            .headers()
            .get("content-type")
            .is_some_and(|v| v.as_bytes().starts_with(b"text/markdown"))
        {
            return res
                .text()
                .map(Value::String)
                .map_err(|_| bad("底稿无法读取"));
        }
        decode(res)
    }
    pub fn post(&self, path: &str, v: Value) -> Result<Value> {
        decode(self.request(path, Some(&v))?)
    }
    pub fn auth(&self, a: &Auth) -> Result<Value> {
        match a {
            Auth::Status => self.get("/api/local/auth/session"),
            Auth::Logout => {
                let v = self.post("/api/local/auth/logout", json!({}))?;
                #[cfg(target_os = "macos")]
                if std::env::var_os("LGI_SESSION").is_none() {
                    let _ = delete_generic_password(&service(), &self.base);
                }
                Ok(v)
            }
            Auth::Login {
                email: None,
                password_stdin: false,
                password: false,
                no_open,
            } => self.browser(*no_open),
            Auth::Login {
                email,
                password_stdin,
                ..
            } => {
                let email = match email {
                    Some(v) => v.clone(),
                    None => {
                        eprintln!("登录邮箱");
                        let mut s = String::new();
                        std::io::stdin()
                            .read_line(&mut s)
                            .map_err(|_| bad("读取邮箱失败"))?;
                        s.trim().into()
                    }
                };
                let pass = if *password_stdin {
                    input::stdin()?
                } else {
                    rpassword::prompt_password("登录密码 ").map_err(|_| bad("请在终端输入密码"))?
                };
                let res = self.request(
                    "/api/local/auth/login",
                    Some(&json!({"email":email,"password":pass})),
                )?;
                self.save(&res)?;
                decode(res)
            }
        }
    }
    fn save(&self, res: &Response) -> Result<()> {
        let token = res
            .headers()
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .and_then(|v| v.strip_prefix("linggan_ops_session="))
            .ok_or((3, "未取得会话".into()))?;
        #[cfg(target_os = "macos")]
        set_generic_password(&service(), &self.base, token.as_bytes())
            .map_err(|_| (3, "无法保存到系统钥匙串".into()))?;
        #[cfg(not(target_os = "macos"))]
        {
            let _ = token;
            return Err(bad("当前系统请使用 LGI_SESSION"));
        }
        #[cfg(target_os = "macos")]
        Ok(())
    }
    pub fn browser(&self, no_open: bool) -> Result<Value> {
        use sha2::{Digest, Sha256};
        if std::env::var_os("LGI_SESSION").is_some() {
            return Err(bad("请先取消 LGI_SESSION 环境变量，再使用网页登录"));
        }
        let verifier = Uuid::new_v4();
        let challenge = hex::encode(Sha256::digest(verifier.to_string().as_bytes()));
        let url = format!("{}/cli#{challenge}", self.base);
        eprintln!(
            "请在本人浏览器核对配对码 {} 并在五分钟内确认授权\n{url}",
            challenge[..8].to_uppercase()
        );
        if !no_open && cfg!(target_os = "macos") {
            let _ = std::process::Command::new("open").arg(&url).status();
        }
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(300) {
            let res = self.request(
                "/api/local/auth/cli/exchange",
                Some(&json!({"verifier":verifier})),
            )?;
            if res.headers().contains_key(SET_COOKIE) {
                self.save(&res)?;
                return decode(res);
            }
            if decode(res)?["state"] != "pending" {
                return Err(bad("浏览器授权回执无法识别"));
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        Err((7, "授权等待超时，请重新运行 lgi login".into()))
    }
    pub fn domains(&self) -> Result<Value> {
        let v = self.get("/api/local/ops/creation/domains")?;
        let rows = v["items"].as_array().ok_or((8, "领域列表不可用".into()))?;
        Ok(json!({"domains":rows}))
    }
    pub fn domain(&self, name: &str) -> Result<Uuid> {
        let v = self.domains()?;
        let rows = v["domains"]
            .as_array()
            .ok_or((8, "领域列表不可用".into()))?;
        let mut found = rows
            .iter()
            .filter(|r| r["name"] == name || r["domainRef"] == name);
        let r = found
            .next()
            .ok_or_else(|| bad("未找到领域，请检查 domains list"))?;
        if found.next().is_some() {
            return Err(bad("领域名重复，请使用 UUID"));
        }
        id(&r["domainRef"])
    }
}
fn decode(res: Response) -> Result<Value> {
    if res.status() == 204 {
        return Ok(json!({"logout":true}));
    }
    res.json().map_err(|_| (8, "服务回执不可解析".into()))
}
pub fn id(v: &Value) -> Result<Uuid> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .ok_or((8, "回执编号缺失".into()))
}
pub fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
