use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct TailnetPeer {
    pub id: String,
    pub hostname: String,
    pub dns_name: String,
    pub os: String,
    pub online: bool,
    pub active: bool,
    pub relay: String,
    pub cur_addr: String,
    pub ip: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TailscaleOverview {
    pub installed: bool,
    pub backend_state: String,
    pub auth_url: String,
    pub magic_dns_enabled: bool,
    pub https_enabled: bool,
    pub cert_domains: Vec<String>,
    pub self_id: String,
    pub self_hostname: String,
    pub self_dns: String,
    pub self_ip: String,
    pub self_url: String,
    pub self_qr_svg: String,
    pub peers: Vec<TailnetPeer>,
    pub error: Option<String>,
}

fn empty_overview(installed: bool, backend_state: &str, error: String) -> TailscaleOverview {
    TailscaleOverview {
        installed,
        backend_state: backend_state.into(),
        auth_url: String::new(),
        magic_dns_enabled: false,
        https_enabled: false,
        cert_domains: vec![],
        self_id: String::new(),
        self_hostname: String::new(),
        self_dns: String::new(),
        self_ip: String::new(),
        self_url: String::new(),
        self_qr_svg: String::new(),
        peers: vec![],
        error: Some(error),
    }
}

fn render_qr_svg(data: &str) -> String {
    if data.is_empty() {
        return String::new();
    }
    match QrCode::new(data.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color>()
            .min_dimensions(132, 132)
            .quiet_zone(true)
            .dark_color(svg::Color("#0b0f17"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(_) => String::new(),
    }
}

fn find_tailscale_bin() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(pf) = std::env::var("ProgramFiles") {
            let p = PathBuf::from(pf).join("Tailscale").join("tailscale.exe");
            if p.exists() {
                return Some(p);
            }
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            let p = PathBuf::from(pf86).join("Tailscale").join("tailscale.exe");
            if p.exists() {
                return Some(p);
            }
        }
        Some(PathBuf::from("tailscale.exe"))
    }
    #[cfg(target_os = "macos")]
    {
        for cand in [
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            "/usr/local/bin/tailscale",
            "/opt/homebrew/bin/tailscale",
        ] {
            let p = PathBuf::from(cand);
            if p.exists() {
                return Some(p);
            }
        }
        Some(PathBuf::from("tailscale"))
    }
    #[cfg(target_os = "linux")]
    {
        Some(PathBuf::from("tailscale"))
    }
}

fn make_command(bin: &PathBuf) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn get_status() -> TailscaleOverview {
    let Some(bin) = find_tailscale_bin() else {
        return empty_overview(false, "NotInstalled", "Tailscale CLI를 찾을 수 없습니다.".into());
    };

    let output = match make_command(&bin).args(["status", "--json"]).output() {
        Ok(o) => o,
        Err(e) => {
            return empty_overview(false, "NotInstalled", format!("Tailscale 실행 실패: {e}"));
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return empty_overview(
            true,
            "Stopped",
            if stderr.is_empty() {
                "Tailscale 데몬이 실행 중이 아니거나 로그인이 필요합니다.".into()
            } else {
                stderr
            },
        );
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let doc: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            return empty_overview(true, "Error", format!("Tailscale 상태 JSON 파싱 실패: {e}"));
        }
    };

    let backend_state = doc
        .get("BackendState")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();

    let auth_url = doc
        .get("AuthURL")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let self_node = doc.get("Self");
    let self_id = self_node
        .and_then(|s| s.get("ID"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let self_hostname = self_node
        .and_then(|s| s.get("HostName"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let self_dns = self_node
        .and_then(|s| s.get("DNSName"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_end_matches('.')
        .to_string();
    let self_ip = first_ipv4(self_node.and_then(|s| s.get("TailscaleIPs")));

    let cert_domains: Vec<String> = doc
        .get("CertDomains")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    let https_enabled = !cert_domains.is_empty();
    let magic_dns_enabled = doc
        .get("CurrentTailnet")
        .and_then(|t| t.get("MagicDNSEnabled"))
        .and_then(|v| v.as_bool())
        .unwrap_or(!self_dns.is_empty());

    let self_host = if !self_dns.is_empty() {
        self_dns.clone()
    } else {
        self_ip.clone()
    };
    let self_url = if self_host.is_empty() {
        String::new()
    } else {
        format!("https://{self_host}:7443")
    };
    let self_qr_svg = render_qr_svg(&self_url);

    let mut peers = Vec::new();
    if let Some(peer_map) = doc.get("Peer").and_then(|v| v.as_object()) {
        for (_key, node) in peer_map {
            let dns = node
                .get("DNSName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_end_matches('.')
                .to_string();
            let hostname = node
                .get("HostName")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&dns)
                .to_string();
            let os = node
                .get("OS")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_lowercase();
            let online = node.get("Online").and_then(|v| v.as_bool()).unwrap_or(false);
            let active = node.get("Active").and_then(|v| v.as_bool()).unwrap_or(false);
            let relay = node
                .get("Relay")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cur_addr = node
                .get("CurAddr")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let ip = first_ipv4(node.get("TailscaleIPs"));
            let id = node
                .get("ID")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let host_addr = if !dns.is_empty() { dns.clone() } else { ip.clone() };
            let url = if host_addr.is_empty() {
                String::new()
            } else {
                format!("https://{host_addr}:7443")
            };

            peers.push(TailnetPeer {
                id,
                hostname,
                dns_name: dns,
                os,
                online,
                active,
                relay,
                cur_addr,
                ip,
                url,
            });
        }
    }

    peers.sort_by(|a, b| {
        let rank = |p: &TailnetPeer| -> u8 {
            let is_desktop = matches!(p.os.as_str(), "linux" | "macos" | "windows");
            match (p.online, is_desktop) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.hostname.to_lowercase().cmp(&b.hostname.to_lowercase()))
    });

    TailscaleOverview {
        installed: true,
        backend_state,
        auth_url,
        magic_dns_enabled,
        https_enabled,
        cert_domains,
        self_id,
        self_hostname,
        self_dns,
        self_ip,
        self_url,
        self_qr_svg,
        peers,
        error: None,
    }
}

fn first_ipv4(ips: Option<&Value>) -> String {
    ips.and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .find(|s| !s.contains(':'))
                .or_else(|| arr.first().and_then(|x| x.as_str()))
        })
        .unwrap_or("")
        .to_string()
}

pub fn trigger_login() -> Result<String, String> {
    let bin = find_tailscale_bin().ok_or_else(|| "Tailscale CLI를 찾을 수 없습니다.".to_string())?;

    let status = get_status();
    if !status.auth_url.is_empty() {
        open_in_browser(&status.auth_url)?;
        return Ok("브라우저에서 Tailscale 로그인 페이지를 열었습니다.".into());
    }

    make_command(&bin)
        .args(["up"])
        .spawn()
        .map_err(|e| format!("Tailscale 로그인 실행 실패: {e}"))?;

    Ok("Tailscale 로그인/연결을 요청했습니다. 완료 후 '새로고침'을 눌러 주세요.".into())
}

pub fn open_dns_settings() -> Result<(), String> {
    open_in_browser("https://login.tailscale.com/admin/dns")
}

fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
