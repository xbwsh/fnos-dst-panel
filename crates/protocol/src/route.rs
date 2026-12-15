use std::net::SocketAddrV4;
pub const SLOTS: [&str; 8] = [
    "steamcmd_public_all",
    "steamcmd_bins_linux",
    "steamcmd_siteserverui_linux",
    "steamcmd_linux",
    "steamcmd_bins_steamrt64",
    "steamcmd_siteserverui_steamrt64",
    "steamcmd_steamrt64",
    "bootstrap",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Smart,
    China,
    Official,
    Proxy(String),
    Import,
}
impl Route {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "smart" => Self::Smart,
            "china" => Self::China,
            "official" => Self::Official,
            "import" => Self::Import,
            _ => {
                let (scheme, addr) = value.split_once("://")?;
                let socket = addr.parse::<SocketAddrV4>().ok()?;
                if !matches!(scheme, "http" | "socks5h")
                    || socket.port() == 0
                    || socket.ip().is_unspecified()
                    || socket.ip().is_multicast()
                {
                    return None;
                }
                Self::Proxy(format!("{scheme}://{socket}"))
            }
        })
    }
    pub fn configure(&self, cmd: &mut std::process::Command) {
        if let Self::Proxy(url) = self {
            cmd.arg("--proxy").arg(url);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_proxy() {
        assert!(Route::parse("socks5h://192.168.1.1:7890").is_some());
        for bad in [
            "http://x:8080",
            "http://1.1.1.1:0",
            "http://u:pw@1.1.1.1:80",
            "file:///tmp",
            "http://1.1.1.1:80/path",
        ] {
            assert!(Route::parse(bad).is_none())
        }
    }
}
