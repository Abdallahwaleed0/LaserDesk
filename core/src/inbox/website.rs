//! Two ways to a website: the LaserDesk add-on with a token, or signing in like a browser.

use super::{InboxSettings, Source, Tag, Trouble, hex, looks_like_dxf};
use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use std::time::Duration;
use ureq::Agent;
use ureq::config::RedirectAuthHeaders;
use ureq::tls::{RootCerts, TlsConfig};
use url::Url;

/// A tag is a small drawing; more than this is a mistake.
const LARGEST: u64 = 60 * 1024 * 1024;

struct Answer {
    status: u16,
    /// Address after redirects.
    url: Url,
    html: bool,
    body: Vec<u8>,
}

fn failed<T>(s: impl Into<String>) -> Result<T, Trouble> {
    Err(Trouble::Failed(s.into()))
}

fn agent(verify: bool) -> Agent {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).disable_verification(!verify).build();
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(60)))
        // the token goes to the user's own website only
        .redirect_auth_headers(RedirectAuthHeaders::SameHost)
        .user_agent(concat!("LaserDesk/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .new_agent()
}

fn address(s: &str, what: &str) -> Result<Url, Trouble> {
    let s = s.trim();
    let full = if s.contains("://") { s.into() } else { format!("https://{s}") };
    match Url::parse(&full) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.has_host() && !s.is_empty() => Ok(u),
        _ => failed(format!("Type the {what}, such as https://your-site.com")),
    }
}

fn answer(url: &Url, r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, Trouble> {
    use ureq::ResponseExt;
    let host = url.host_str().unwrap_or_default();
    let mut r = r.map_err(|e| Trouble::Failed(format!("{host} cannot be reached ({e})")))?;
    let html = r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("html"));
    let end = Url::parse(&r.get_uri().to_string()).unwrap_or_else(|_| url.clone());
    let body = r.body_mut().with_config().limit(LARGEST).read_to_vec().map_err(|e| Trouble::Failed(format!("The answer of {host} was cut off ({e})")))?;
    Ok(Answer { status: r.status().as_u16(), url: end, html, body })
}

// ---------------------------------------------------------------- add-on

pub struct Addon {
    agent: Agent,
    base: Url,
    token: String,
    machine: String,
    /// The folder of the add-on on the website: "laserdesk", or "galvoforge" where the add-on from
    /// before the name LaserDesk is still installed.
    api: &'static str,
    looked: bool,
}

impl Addon {
    pub fn new(s: &InboxSettings, token: &str) -> Result<Self, Trouble> {
        let mut base = address(&s.base_url, "address of the website")?;
        let path = format!("{}/", base.path().trim_end_matches('/'));
        base.set_path(&path);
        let machine = if s.machine_name.trim().is_empty() {
            std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "LaserDesk".into())
        } else {
            s.machine_name.trim().into()
        };
        Ok(Self { agent: agent(s.verify_tls), base, token: token.trim().into(), machine, api: "laserdesk", looked: false })
    }

    fn url(&self, path: &str) -> Result<Url, Trouble> {
        self.base.join(&format!("api/{}/{path}", self.api)).map_err(|e| Trouble::Failed(e.to_string()))
    }

    /// Ask once where the add-on answers. A website that has not updated its add-on only knows the old address.
    fn find(&mut self) -> Result<(), Trouble> {
        if !self.looked {
            let a = self.get(&self.url("ping")?)?;
            let said = serde_json::from_slice::<Value>(&a.body).ok().is_some_and(|v| v["error"].is_string());
            if a.status == 404 && !said {
                self.api = "galvoforge";
            }
            self.looked = true;
        }
        Ok(())
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn get(&self, url: &Url) -> Result<Answer, Trouble> {
        let mut r = self.agent.get(url.as_str());
        if url.origin() == self.base.origin() {
            r = r.header("Authorization", self.bearer());
        }
        answer(url, r.call())
    }

    fn json(a: &Answer) -> Result<Value, Trouble> {
        let v: Value = serde_json::from_slice(&a.body).unwrap_or(Value::Null);
        let said = v["error"].as_str();
        match a.status {
            401 | 403 => Err(Trouble::Refused(said.unwrap_or("The website refused the token").into())),
            404 if said.is_none() => failed("The LaserDesk add-on was not found on this website. Is it installed?"),
            400.. => failed(said.map_or_else(|| format!("The website answered with error {}", a.status), Into::into)),
            _ if v.is_object() => Ok(v),
            _ => failed("This address answers, but it is not the LaserDesk add-on"),
        }
    }
}

/// A part of an address: everything unusual becomes %XX.
fn part(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

impl Source for Addon {
    fn name(&self) -> &'static str {
        "api"
    }

    fn list(&mut self) -> Result<Vec<Tag>, Trouble> {
        self.find()?;
        let api = self.api;
        let v = Self::json(&self.get(&self.url("tags?status=pending&limit=100")?)?)?;
        let mut out: Vec<Tag> = v["tags"].as_array().into_iter().flatten().filter_map(|t| {
            let id = text(&t["id"]);
            if id.is_empty() {
                return None;
            }
            let or = |k: &str, other: String| Some(text(&t[k])).filter(|s| !s.is_empty()).unwrap_or(other);
            let data = t["kind"] == "data";
            Some(Tag {
                title: or("title", id.clone()),
                filename: if data { format!("{id}.json") } else { or("filename", format!("{id}.dxf")) },
                created_at: text(&t["created_at"]),
                address: or("download_url", format!("/api/{api}/tags/{}/dxf", part(&id))),
                sha256: text(&t["sha256"]),
                meta: t["meta"].as_object().cloned().unwrap_or_default(),
                source: "api",
                kind: if data { "data" } else { "dxf" },
                template: text(&t["template"]),
                fields: t["fields"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), text(v))).collect(),
                id,
            })
        }).collect();
        out.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
        Ok(out)
    }

    fn fetch(&mut self, tag: &Tag) -> Result<Vec<u8>, Trouble> {
        if tag.kind == "data" {
            let v = json!({"title": tag.title, "template": tag.template, "fields": tag.fields});
            return Ok(serde_json::to_vec_pretty(&v).unwrap_or_default());
        }
        // a website in a subfolder sends addresses with or without that folder
        let url = if tag.address.starts_with("/api/") { self.base.join(&tag.address[1..]) } else { self.base.join(&tag.address) };
        let url = url.map_err(|e| Trouble::Failed(format!("{}: {e}", tag.title)))?;
        let a = self.get(&url)?;
        if a.status >= 400 {
            Self::json(&a)?;
        }
        if !tag.sha256.is_empty() && !hex(&Sha256::digest(&a.body)).eq_ignore_ascii_case(&tag.sha256) {
            return failed(format!("{} was damaged on the way. It will be fetched again", tag.title));
        }
        if !looks_like_dxf(&a.body) {
            return failed(format!("{} is not a DXF drawing", tag.title));
        }
        Ok(a.body)
    }

    fn report(&mut self, id: &str, status: &str, _: &Map<String, Value>, count: u32) -> Result<(), Trouble> {
        self.find()?;
        let url = self.url(&format!("tags/{}/status", part(id)))?;
        let mut body = json!({"status": status, "machine": self.machine});
        if count > 0 {
            body["count"] = count.into();
        }
        let r = self.agent.post(url.as_str()).header("Authorization", self.bearer()).header("Content-Type", "application/json").send(body.to_string());
        Self::json(&answer(&url, r)?).map(drop)
    }

    fn test(&mut self) -> Result<String, Trouble> {
        self.find()?;
        let v = Self::json(&self.get(&self.url("ping")?)?)?;
        if v["service"] == "laserdesk-bridge" || v["service"] == "galvoforge-bridge" {
            Ok(text(&v["site"]))
        } else {
            failed("This address answers, but it is not the LaserDesk add-on")
        }
    }
}

// ---------------------------------------------------------------- signing in

type Attrs = Vec<(String, String)>;

fn attr<'a>(a: &'a Attrs, name: &str) -> &'a str {
    a.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v)
}

/// Forms and links of a page.
#[derive(Debug, Default)]
struct Page {
    /// (address the form is sent to, its inputs)
    forms: Vec<(String, Vec<Attrs>)>,
    /// (address, text)
    links: Vec<(String, String)>,
}

fn unescape(s: &str) -> String {
    static E: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x[0-9a-fA-F]+|#[0-9]+|amp|lt|gt|quot|apos|nbsp);").expect("valid pattern"));
    E.replace_all(s, |c: &regex::Captures| {
        let number = |s: &str, base| u32::from_str_radix(s, base).ok().and_then(char::from_u32).map_or(String::new(), String::from);
        match &c[1] {
            "amp" => "&".into(),
            "lt" => "<".into(),
            "gt" => ">".into(),
            "quot" => "\"".into(),
            "apos" => "'".into(),
            "nbsp" => " ".into(),
            n if n.starts_with("#x") => number(&n[2..], 16),
            n => number(&n[1..], 10),
        }
    }).into_owned()
}

fn page(html: &[u8]) -> Page {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<!--.*?-->|<script\b.*?</script>|<style\b.*?</style>").expect("valid pattern"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<(/?)([a-zA-Z][a-zA-Z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>"#).expect("valid pattern"));
    static ATTR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([^\s=/"'>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?"#).expect("valid pattern"));
    let html = String::from_utf8_lossy(html);
    let html = HIDDEN.replace_all(&html, "");
    let mut out = Page::default();
    let mut in_form = false;
    let mut link: Option<(String, usize)> = None;
    for c in TAG.captures_iter(&html) {
        let whole = c.get(0).expect("group 0 always exists");
        let (end, name) = (!c[1].is_empty(), c[2].to_ascii_lowercase());
        let a: Attrs = ATTR.captures_iter(&c[3])
            .map(|a| (a[1].to_ascii_lowercase(), unescape(a.get(2).or(a.get(3)).or(a.get(4)).map_or("", |m| m.as_str())))).collect();
        match (name.as_str(), end) {
            ("form", false) => {
                out.forms.push((attr(&a, "action").into(), vec![]));
                in_form = true;
            }
            ("form", true) => in_form = false,
            ("input", _) if in_form => if let Some(f) = out.forms.last_mut() { f.1.push(a) },
            ("a", false) if !attr(&a, "href").is_empty() => link = Some((attr(&a, "href").into(), whole.end())),
            ("a", true) => if let Some((href, from)) = link.take() {
                let words = unescape(&TAG.replace_all(&html[from..whole.start()], " "));
                out.links.push((href, words.split_whitespace().collect::<Vec<_>>().join(" ")));
            },
            _ => {}
        }
    }
    out
}

impl Page {
    fn login(&self) -> Option<&(String, Vec<Attrs>)> {
        self.forms.iter().find(|f| f.1.iter().any(|i| attr(i, "type").eq_ignore_ascii_case("password")))
    }
}

pub struct Login {
    agent: Agent,
    login: Url,
    list: Url,
    user: String,
    password: String,
    fields: [String; 2],
    links: Regex,
    signed_in: bool,
}

impl Login {
    pub fn new(s: &InboxSettings, password: &str) -> Result<Self, Trouble> {
        let links = if s.link_pattern.trim().is_empty() { r"\.dxf" } else { &s.link_pattern };
        Ok(Self {
            agent: agent(s.verify_tls),
            login: address(&s.login_url, "address of the login page")?,
            list: address(&s.list_url, "address of the page with the tags")?,
            user: s.username.clone(),
            password: password.into(),
            fields: [s.user_field.trim().into(), s.pass_field.trim().into()],
            links: RegexBuilder::new(links).case_insensitive(true).build().map_err(|_| Trouble::Failed("The pattern for DXF links is not valid".into()))?,
            signed_in: false,
        })
    }

    fn get(&self, url: &Url) -> Result<Answer, Trouble> {
        answer(url, self.agent.get(url.as_str()).call())
    }

    fn sign_in(&mut self) -> Result<(), Trouble> {
        let a = self.get(&self.login)?;
        if a.status >= 400 {
            return failed(format!("The login page answered with error {}", a.status));
        }
        let p = page(&a.body);
        let Some((action, inputs)) = p.login() else {
            return failed("There is no login form with a password on the login page");
        };
        let [mut user, mut pass] = self.fields.clone();
        let mut send: Vec<(String, String)> = vec![];
        for i in inputs.iter().filter(|i| !attr(i, "name").is_empty()) {
            let (name, value) = (attr(i, "name").to_owned(), attr(i, "value").to_owned());
            match attr(i, "type").to_ascii_lowercase().as_str() {
                "password" => if pass.is_empty() { pass = name },
                "text" | "email" | "" => if user.is_empty() { user = name },
                "hidden" | "submit" => send.push((name, value)),
                "checkbox" if name.to_ascii_lowercase().contains("remember") => send.push((name, if value.is_empty() { "y".into() } else { value })),
                _ => {}
            }
        }
        if user.is_empty() || pass.is_empty() {
            return failed("The boxes for name and password were not found on the login page");
        }
        send.retain(|(k, _)| *k != user && *k != pass);
        send.extend([(user, self.user.clone()), (pass, self.password.clone())]);
        let to = if action.is_empty() { Ok(a.url.clone()) } else { a.url.join(action) };
        let to = to.map_err(|e| Trouble::Failed(e.to_string()))?;
        if a.url.scheme() == "https" && to.scheme() != "https" {
            return failed("The login page would send your password without encryption, so LaserDesk did not sign in");
        }
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(&send).finish();
        let r = self.agent.post(to.as_str()).header("Content-Type", "application/x-www-form-urlencoded").header("Referer", a.url.as_str()).send(body);
        let r = answer(&to, r)?;
        if matches!(r.status, 401 | 403) || page(&r.body).login().is_some() {
            return Err(Trouble::Refused("The website did not accept the name or the password".into()));
        }
        if r.status >= 400 {
            return failed(format!("Signing in failed with error {}", r.status));
        }
        self.signed_in = true;
        Ok(())
    }

    fn page(&mut self, url: &Url) -> Result<Answer, Trouble> {
        if !self.signed_in {
            self.sign_in()?;
        }
        let out = |a: &Answer| matches!(a.status, 401 | 403) || a.html && page(&a.body).login().is_some();
        let mut a = self.get(url)?;
        if out(&a) {
            self.signed_in = false; // the session ran out: once more
            self.sign_in()?;
            a = self.get(url)?;
            if out(&a) {
                return Err(Trouble::Refused("The website asks to sign in again and again".into()));
            }
        }
        if a.status >= 400 { failed(format!("{url} answered with error {}", a.status)) } else { Ok(a) }
    }
}

impl Source for Login {
    fn name(&self) -> &'static str {
        "web"
    }

    fn list(&mut self) -> Result<Vec<Tag>, Trouble> {
        let a = self.page(&self.list.clone())?;
        let mut out: Vec<Tag> = vec![];
        for (href, words) in page(&a.body).links {
            let Ok(url) = a.url.join(&href) else { continue };
            let named = words.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("dxf"));
            // cookies stay with the site; a link elsewhere is not one of its tags
            if !(self.links.is_match(&href) || named) || url.host_str() != a.url.host_str() || out.iter().any(|t| t.id == url.as_str()) {
                continue;
            }
            let last = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
            let mut file = url::form_urlencoded::parse(format!("x={}", last.replace('+', "%2B")).as_bytes()).next().map_or(String::new(), |p| p.1.into_owned());
            if !file.to_ascii_lowercase().ends_with(".dxf") {
                file += ".dxf";
            }
            let plain = ["", "dxf", "download", "download dxf"].contains(&words.to_lowercase().as_str());
            out.push(Tag {
                id: url.to_string(),
                title: if plain { file.clone() } else { words },
                filename: file,
                address: url.into(),
                source: "web",
                kind: "dxf",
                ..Default::default()
            });
        }
        Ok(out)
    }

    fn fetch(&mut self, tag: &Tag) -> Result<Vec<u8>, Trouble> {
        let url = Url::parse(&tag.address).map_err(|e| Trouble::Failed(e.to_string()))?;
        let a = self.page(&url)?;
        if looks_like_dxf(&a.body) { Ok(a.body) } else { failed(format!("{} is not a DXF drawing", tag.title)) }
    }

    fn report(&mut self, _: &str, _: &str, _: &Map<String, Value>, _: u32) -> Result<(), Trouble> {
        Ok(()) // a plain website has no place for it
    }

    fn test(&mut self) -> Result<String, Trouble> {
        self.sign_in()?;
        Ok(self.login.host_str().unwrap_or_default().into())
    }

    fn skips_bad(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_forms_and_links() {
        let p = page(br#"<!-- <form><input type=password></form> --><form method="post" action='/go?a=1&amp;b=2'>
            <input type="hidden" name=csrf value="x&#39;y"><input name="email"><input type="password" name="pw"/></form>
            <a href="/t/7.dxf" class="b"><b>Tag</b> 7</a><script>var a = "<a href='no.dxf'>";</script>"#);
        assert_eq!(p.forms.len(), 1);
        let (action, inputs) = p.login().unwrap();
        assert_eq!((action.as_str(), attr(&inputs[0], "value")), ("/go?a=1&b=2", "x'y"));
        assert_eq!(p.links, [("/t/7.dxf".to_string(), "Tag 7".to_string())]);
    }

    #[test]
    fn unusual_ids_stay_one_part_of_the_address() {
        assert_eq!(part("2026/0042 é"), "2026%2F0042%20%C3%A9");
        assert!(address("", "x").is_err() && address("file:///etc/passwd", "x").is_err());
        assert_eq!(address("my-site.com", "x").ok().unwrap().as_str(), "https://my-site.com/");
    }
}
