//! Decides which hosts may ever receive the user's API key or cookie.
//!
//! The rule is simple and has no runtime switch: credentials only go to
//! `https://roblox.com` or `https://<anything>.roblox.com`. Test builds also
//! allow `http://127.0.0.1:<port>` so the mock Roblox server in the tests works;
//! that branch is compiled out of the release exe.

/// Returns the lower-cased host of an absolute URL, or None if the URL is odd
/// (no scheme, user-info such as `user@host`, empty host).
pub fn host_of(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        Some(_) => return None,
        None => authority,
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host.to_ascii_lowercase()))
}

/// True only for `https://roblox.com/...` and `https://*.roblox.com/...`.
pub fn is_roblox_https(url: &str) -> bool {
    match host_of(url) {
        Some((scheme, host)) => {
            scheme == "https" && (host == "roblox.com" || host.ends_with(".roblox.com"))
        }
        None => false,
    }
}

/// May this URL receive credentials (API key or cookie)?
#[cfg(not(test))]
pub fn may_send_credentials(url: &str) -> bool {
    is_roblox_https(url)
}

#[cfg(test)]
pub fn may_send_credentials(url: &str) -> bool {
    is_roblox_https(url) || url.starts_with("http://127.0.0.1:")
}

/// May the app download asset content from this URL (no credentials attached)?
/// Roblox hands out CDN links on rbxcdn.com.
pub fn is_allowed_download(url: &str) -> bool {
    if cfg!(test) && url.starts_with("http://127.0.0.1:") {
        return true;
    }
    match host_of(url) {
        Some((scheme, host)) => {
            scheme == "https"
                && (host == "rbxcdn.com"
                    || host.ends_with(".rbxcdn.com")
                    || host == "roblox.com"
                    || host.ends_with(".roblox.com"))
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_roblox_hosts() {
        assert!(is_roblox_https("https://apis.roblox.com/assets/v1/assets"));
        assert!(is_roblox_https("https://roblox.com/"));
        assert!(is_roblox_https("https://AssetDelivery.Roblox.com:443/v2/assets/batch"));
    }

    #[test]
    fn rejects_lookalikes_and_plain_http() {
        for url in [
            "http://apis.roblox.com/x",
            "https://roblox.com.evil.example/x",
            "https://evilroblox.com/x",
            "https://apis.roblox.com@evil.example/x",
            "https://evil.example/?https://apis.roblox.com",
            "https://evil.example#.roblox.com",
            "https://evil.example\\@apis.roblox.com/",
            "https://c0.rbxcdn.com/abc",
            "apis.roblox.com/x",
            "https://:443/",
            "https://apis.roblox.com:abc/",
        ] {
            assert!(!is_roblox_https(url), "{url}");
        }
    }

    #[test]
    fn downloads_only_from_cdn_or_roblox() {
        assert!(is_allowed_download("https://c3.rbxcdn.com/0123abc"));
        assert!(!is_allowed_download("http://c3.rbxcdn.com/0123abc"));
        assert!(!is_allowed_download("https://rbxcdn.com.evil.example/x"));
    }
}
