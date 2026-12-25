use crate::document::write_safely;
use crate::entity::params;
use crate::laser::settings::config_dir;
use crate::{Error, Result, err};

params!(InboxSettings {
    enabled: bool = false,
    /// folder | api (LaserDesk add-on on the website) | web (sign in like a browser)
    mode: String = "folder".into(),
    base_url: String = String::new(),
    login_url: String = String::new(),
    list_url: String = String::new(),
    username: String = String::new(),
    /// names of the form fields, empty = find them
    user_field: String = String::new(),
    pass_field: String = String::new(),
    link_pattern: String = r"\.dxf(\?|$)|/dxf\b".into(),
    watch_folder: String = String::new(),
    watch_types: String = "dxf,svg,bmp,png,jpg,jpeg,gif,tif,tiff,webp,gfm".into(),
    watch_subfolders: bool = false,
    /// also take the files that were there before
    watch_existing: bool = false,
    /// seconds since 1970; older files are ignored
    watch_since: f64 = 0.0,
    /// keep | move (into the subfolder "Marked")
    watch_after_mark: String = "keep".into(),
    interval_s: f64 = 10.0,
    auto_open: bool = false,
    /// center | keep
    placement: String = "center".into(),
    pen: usize = 0,
    auto_hatch: bool = false,
    hatch_spacing: f64 = 0.05,
    hatch_angle: f64 = 45.0,
    /// project whose pens and fixed parts are used for every drawing
    template_path: String = String::new(),
    templates_dir: String = String::new(),
    default_template: String = String::new(),
    report_marked: bool = true,
    machine_name: String = String::new(),
    verify_tls: bool = true,
});

impl InboxSettings {
    fn file() -> std::path::PathBuf {
        config_dir().join("website.json")
    }

    pub fn load() -> Result<Self> {
        match std::fs::read_to_string(Self::file()) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| Error(format!("The inbox settings are damaged: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => err(format!("The inbox settings could not be read: {e}")),
        }
    }

    pub fn save(&self) -> Result<()> {
        std::fs::create_dir_all(config_dir()).map_err(|e| Error(format!("The settings folder could not be created: {e}")))?;
        write_safely(&Self::file(), &serde_json::to_string_pretty(self).map_err(|e| Error(e.to_string()))?)
    }

    /// Under which name the token or password is kept; `None` for a folder.
    pub fn secret_name(&self) -> Option<String> {
        match self.mode.as_str() {
            "api" => Some(format!("api_token:{}", self.base_url.trim_end_matches('/'))),
            "web" => Some(format!("web_password:{}:{}", self.login_url, self.username)),
            _ => None,
        }
    }
}
