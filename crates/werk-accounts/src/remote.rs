/// Extracts the host (with port, if any) from a git remote URL.
///
/// Handles `https://host/...`, `ssh://user@host:port/...`, scp-like
/// `user@host:path` and returns `None` for local paths.
pub fn host_of_url(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        if scheme == "file" {
            return None;
        }
        let authority = rest.split('/').next()?;
        let host = authority.rsplit('@').next()?;
        // Keep the port for http(s) (it identifies the server), drop it for ssh.
        let host = if scheme.starts_with("ssh") || scheme == "git+ssh" {
            host.split(':').next()?
        } else {
            host
        };
        return (!host.is_empty()).then(|| host.to_ascii_lowercase());
    }
    // scp-like syntax: [user@]host:path (but not Windows paths like C:\repo).
    let (before, _) = url.split_once(':')?;
    if before.len() <= 1 || before.contains('/') || before.contains('\\') {
        return None;
    }
    let host = before.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// First path segment of a remote URL – the user/organisation that owns the
/// repository, e.g. `octo` for `git@github.com:octo/game.git`.
pub fn owner_of_url(url: &str) -> Option<String> {
    host_of_url(url)?;
    let url = url.trim();
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => url.split_once(':')?.1,
    };
    let owner = path.trim_start_matches('/').split('/').next()?;
    (!owner.is_empty() && !owner.ends_with(".git")).then(|| owner.to_string())
}

/// Repository path of a remote URL as hosting APIs name it, e.g. `octo/game`
/// for `git@github.com:octo/game.git` (GitLab: with subgroups).
pub fn repo_path_of_url(url: &str) -> Option<String> {
    host_of_url(url)?;
    let url = url.trim();
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => url.split_once(':')?.1,
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (path.contains('/') && !path.starts_with('/')).then(|| path.to_string())
}

/// True if `remote_host` belongs to an account configured for `account_host`.
pub fn hosts_match(account_host: &str, remote_host: &str) -> bool {
    let strip = |h: &str| h.trim().trim_end_matches('/').to_ascii_lowercase();
    let (a, r) = (strip(account_host), strip(remote_host));
    let host_only = |h: &str| h.split(':').next().unwrap_or("").to_string();
    a == r || host_only(&a) == host_only(&r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_remote_urls() {
        assert_eq!(host_of_url("https://github.com/a/b.git").as_deref(), Some("github.com"));
        assert_eq!(host_of_url("https://user@GitLab.Firma.de:8443/x.git").as_deref(), Some("gitlab.firma.de:8443"));
        assert_eq!(host_of_url("git@github.com:a/b.git").as_deref(), Some("github.com"));
        assert_eq!(host_of_url("ssh://git@gitlab.com:2222/a/b.git").as_deref(), Some("gitlab.com"));
        assert_eq!(host_of_url("C:\\repos\\x"), None);
        assert_eq!(host_of_url("/srv/git/x.git"), None);
        assert_eq!(host_of_url("file:///srv/x"), None);
    }

    #[test]
    fn extracts_repository_owner() {
        assert_eq!(owner_of_url("https://github.com/Octo/b.git").as_deref(), Some("Octo"));
        assert_eq!(owner_of_url("git@github.com:octo/b.git").as_deref(), Some("octo"));
        assert_eq!(owner_of_url("ssh://git@gitlab.com:2222/team/sub/b.git").as_deref(), Some("team"));
        assert_eq!(owner_of_url("https://host/b.git"), None);
        assert_eq!(owner_of_url("C:\\repos\\x"), None);
    }

    #[test]
    fn extracts_repository_path() {
        assert_eq!(repo_path_of_url("https://github.com/Octo/b.git").as_deref(), Some("Octo/b"));
        assert_eq!(repo_path_of_url("git@github.com:octo/b.git").as_deref(), Some("octo/b"));
        assert_eq!(repo_path_of_url("ssh://git@gitlab.com:2222/team/sub/b.git/").as_deref(), Some("team/sub/b"));
        assert_eq!(repo_path_of_url("https://host/b.git"), None);
        assert_eq!(repo_path_of_url(r"C:\repos\x"), None);
    }

    #[test]
    fn host_matching_ignores_port_and_case() {
        assert!(hosts_match("GitHub.com", "github.com"));
        assert!(hosts_match("gitlab.firma.de", "gitlab.firma.de:8443"));
        assert!(!hosts_match("github.com", "gitlab.com"));
    }
}
