use crate::model::{GitProfile, GitProvider, ProfileStore, slugify};
use crate::storage::{gardener_ssh_dir, home_dir};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct DiscoveredSshAccount {
    pub label: String,
    pub git_name: String,
    pub git_email: String,
    pub provider: GitProvider,
    pub ssh_host_alias: String,
    pub ssh_key_path: PathBuf,
    pub key_type: String,
    pub source: String,
    pub selected: bool,
}

const BLOCK_START: &str = "# >>> GARDENER MANAGED BLOCK (do not edit manually) >>>";
const BLOCK_END: &str = "# <<< GARDENER MANAGED BLOCK <<<";

pub fn ssh_config_path() -> PathBuf {
    home_dir().join(".ssh").join("config")
}

pub fn ensure_ssh_dirs() -> Result<(), String> {
    let ssh_root = home_dir().join(".ssh");
    let gardener_dir = gardener_ssh_dir();
    fs::create_dir_all(&ssh_root)
        .map_err(|e| format!("No se pudo crear ~/.ssh: {}", e))?;
    fs::create_dir_all(&gardener_dir)
        .map_err(|e| format!("No se pudo crear ~/.ssh/gardener: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&ssh_root, fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(&gardener_dir, fs::Permissions::from_mode(0o700));
    }

    Ok(())
}

pub fn generate_ed25519_key(profile: &GitProfile) -> Result<String, String> {
    ensure_ssh_dirs()?;

    if let Some(parent) = profile.ssh_key_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear directorio para llave: {}", e))?;
    }

    if profile.ssh_key_path.exists() {
        return Err(format!(
            "Ya existe una llave en {}",
            profile.ssh_key_path.display()
        ));
    }

    let output = Command::new("ssh-keygen")
        .arg("-t")
        .arg("ed25519")
        .arg("-C")
        .arg(&profile.git_email)
        .arg("-f")
        .arg(&profile.ssh_key_path)
        .arg("-N")
        .arg("")
        .output()
        .map_err(|e| format!("No se pudo ejecutar ssh-keygen: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ssh-keygen falló: {}", stderr.trim()));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&profile.ssh_key_path, fs::Permissions::from_mode(0o600));
        let _ = fs::set_permissions(profile.pub_key_path(), fs::Permissions::from_mode(0o644));
    }

    read_public_key(profile)
}

pub fn read_public_key(profile: &GitProfile) -> Result<String, String> {
    let pub_path = profile.pub_key_path();
    fs::read_to_string(&pub_path)
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("No se encontró llave pública ({}): {}", pub_path.display(), e))
}

pub fn read_fingerprint(profile: &GitProfile) -> Option<String> {
    let pub_path = profile.pub_key_path();
    if !pub_path.exists() {
        return None;
    }
    let output = Command::new("ssh-keygen")
        .arg("-lf")
        .arg(&pub_path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.split_whitespace().nth(1).map(|s| s.to_string())
}

pub fn add_key_to_agent(profile: &GitProfile) -> Result<String, String> {
    if !profile.ssh_key_path.exists() {
        return Err("Primero genera la llave SSH.".to_string());
    }
    let mut cmd = Command::new("ssh-add");
    #[cfg(target_os = "macos")]
    {
        cmd.arg("--apple-use-keychain");
    }
    cmd.arg(&profile.ssh_key_path);

    let output = cmd
        .output()
        .map_err(|e| format!("No se pudo ejecutar ssh-add: {}", e))?;

    if output.status.success() {
        Ok("Llave agregada al ssh-agent.".to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(format!("ssh-add: {}", stderr))
    }
}

pub fn test_ssh_connection(profile: &GitProfile) -> Result<String, String> {
    if !profile.has_ssh_key() {
        return Err("Esta cuenta todavía no tiene llave SSH.".to_string());
    }
    let target = format!("git@{}", profile.ssh_host_alias);
    let output = Command::new("ssh")
        .arg("-T")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("ConnectTimeout=6")
        .arg("-o")
        .arg("StrictHostKeyChecking=accept-new")
        .arg(&target)
        .output()
        .map_err(|e| format!("No se pudo ejecutar ssh: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if !stderr.is_empty() { stderr } else { stdout };

    // GitHub/GitLab return exit code 1 even on successful auth ("Hi user! You've successfully authenticated...")
    let lower = combined.to_lowercase();
    if output.status.success()
        || lower.contains("successfully authenticated")
        || lower.contains("welcome to gitlab")
        || lower.contains("authenticated via ssh key")
    {
        Ok(combined)
    } else if combined.is_empty() {
        Err("No hubo respuesta del servidor SSH.".to_string())
    } else {
        Err(combined)
    }
}

pub fn sync_ssh_config(store: &ProfileStore) -> Result<(), String> {
    ensure_ssh_dirs()?;
    let config_path = ssh_config_path();
    let existing = if config_path.exists() {
        fs::read_to_string(&config_path)
            .map_err(|e| format!("No se pudo leer ~/.ssh/config: {}", e))?
    } else {
        String::new()
    };

    let managed = render_ssh_managed_block(store);
    let updated = replace_or_append_managed_block(&existing, &managed);

    fs::write(&config_path, updated)
        .map_err(|e| format!("No se pudo escribir ~/.ssh/config: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&config_path, fs::Permissions::from_mode(0o600));
    }

    Ok(())
}

pub fn render_ssh_managed_block(store: &ProfileStore) -> String {
    let mut out = String::new();
    out.push_str(BLOCK_START);
    out.push('\n');

    for profile in &store.profiles {
        let key_path = format_ssh_path(&profile.ssh_key_path);
        out.push_str(&format!("Host {}\n", profile.ssh_host_alias));
        out.push_str(&format!("    HostName {}\n", profile.provider.hostname()));
        out.push_str("    User git\n");
        out.push_str(&format!("    IdentityFile \"{}\"\n", key_path));
        out.push_str("    IdentitiesOnly yes\n");
        out.push_str("    AddKeysToAgent yes\n");
        #[cfg(target_os = "macos")]
        {
            out.push_str("    UseKeychain yes\n");
        }
        out.push('\n');
    }

    out.push_str(BLOCK_END);
    out.push('\n');
    out
}

fn format_ssh_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn replace_or_append_managed_block(content: &str, managed_block: &str) -> String {
    if let (Some(start), Some(end_marker)) = (content.find(BLOCK_START), content.find(BLOCK_END)) {
        let end = end_marker + BLOCK_END.len();
        let after = content[end..].trim_start_matches('\n');
        let before = content[..start].trim_end_matches('\n');

        let mut result = String::new();
        if !before.is_empty() {
            result.push_str(before);
            result.push_str("\n\n");
        }
        result.push_str(managed_block);
        if !after.is_empty() {
            result.push('\n');
            result.push_str(after);
            if !after.ends_with('\n') {
                result.push('\n');
            }
        }
        result
    } else {
        let trimmed = content.trim_end();
        if trimmed.is_empty() {
            managed_block.to_string()
        } else {
            format!("{}\n\n{}", trimmed, managed_block)
        }
    }
}

pub fn detect_key_type(profile: &GitProfile) -> String {
    parse_pub_key_info(&profile.pub_key_path())
        .map(|(ty, _)| ty)
        .unwrap_or_else(|| "SSH".to_string())
}

fn parse_pub_key_info(pub_path: &Path) -> Option<(String, Option<String>)> {
    let raw = fs::read_to_string(pub_path).ok()?;
    let line = raw.lines().find(|l| !l.trim().is_empty())?;
    let mut parts = line.split_whitespace();
    let algo = parts.next()?;
    let _key_data = parts.next()?;
    let comment = parts.collect::<Vec<_>>().join(" ");

    let key_type = if algo.contains("ed25519") {
        "Ed25519"
    } else if algo.contains("rsa") {
        "RSA"
    } else if algo.contains("ecdsa") {
        "ECDSA"
    } else {
        "SSH"
    }
    .to_string();

    let comment_opt = if comment.trim().is_empty() {
        None
    } else {
        Some(comment.trim().to_string())
    };
    Some((key_type, comment_opt))
}

fn expand_tilde(raw: &str) -> PathBuf {
    let cleaned = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some(rest) = cleaned.strip_prefix("~/") {
        home_dir().join(rest)
    } else if cleaned == "~" {
        home_dir()
    } else {
        PathBuf::from(cleaned)
    }
}

fn infer_provider(hostname: Option<&str>, hint: &str) -> GitProvider {
    if let Some(h) = hostname {
        let lower = h.to_lowercase();
        if lower.contains("github.com") {
            return GitProvider::GitHub;
        }
        if lower.contains("gitlab.com") {
            return GitProvider::GitLab;
        }
        if lower.contains("bitbucket.org") {
            return GitProvider::Bitbucket;
        }
        if !lower.is_empty() {
            return GitProvider::Custom(h.to_string());
        }
    }
    let lower_hint = hint.to_lowercase();
    if lower_hint.contains("gitlab") {
        GitProvider::GitLab
    } else if lower_hint.contains("bitbucket") {
        GitProvider::Bitbucket
    } else {
        GitProvider::GitHub
    }
}

fn prettify_label(raw: &str) -> String {
    let stripped = raw
        .trim_start_matches("id_ed25519_")
        .trim_start_matches("id_ed25519-")
        .trim_start_matches("id_rsa_")
        .trim_start_matches("id_rsa-")
        .trim_start_matches("id_ecdsa_")
        .trim_start_matches("id_ecdsa-")
        .trim_start_matches("github-")
        .trim_start_matches("github_")
        .trim_start_matches("gitlab-")
        .trim_start_matches("gitlab_")
        .trim_start_matches("bitbucket-")
        .trim_start_matches("bitbucket_");

    let base = if stripped.is_empty()
        || stripped == "id_ed25519"
        || stripped == "id_rsa"
        || stripped == "id_ecdsa"
    {
        "Principal"
    } else {
        stripped
    };

    base.split(['-', '_', '.'])
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut w = first.to_uppercase().to_string();
                    w.push_str(chars.as_str());
                    w
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone)]
struct ParsedSshHost {
    alias: String,
    hostname: Option<String>,
    user: Option<String>,
    identity_file: Option<String>,
}

fn strip_managed_block(content: &str) -> String {
    if let (Some(start), Some(end_marker)) = (content.find(BLOCK_START), content.find(BLOCK_END)) {
        let end = end_marker + BLOCK_END.len();
        format!("{}\n{}", &content[..start], &content[end..])
    } else {
        content.to_string()
    }
}

fn parse_ssh_config_hosts(content: &str) -> Vec<ParsedSshHost> {
    let cleaned = strip_managed_block(content);
    let mut hosts = Vec::new();
    let mut current: Option<ParsedSshHost> = None;

    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let key = parts.next().unwrap_or("").trim().to_lowercase();
        let val = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('=')
            .trim();

        if key == "host" {
            if let Some(prev) = current.take() {
                hosts.push(prev);
            }
            let alias = val.split_whitespace().next().unwrap_or("").to_string();
            if !alias.is_empty() && !alias.contains('*') && !alias.contains('?') {
                current = Some(ParsedSshHost {
                    alias,
                    hostname: None,
                    user: None,
                    identity_file: None,
                });
            }
        } else if let Some(ref mut host) = current {
            match key.as_str() {
                "hostname" => host.hostname = Some(val.to_string()),
                "user" => host.user = Some(val.to_string()),
                "identityfile" => {
                    if host.identity_file.is_none() {
                        host.identity_file = Some(val.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(last) = current {
        hosts.push(last);
    }

    hosts
}

pub fn discover_existing_ssh_accounts(
    existing: &[GitProfile],
    fallback_name: Option<&str>,
    fallback_email: Option<&str>,
) -> Vec<DiscoveredSshAccount> {
    let mut results = Vec::new();
    let mut seen_keys: HashSet<PathBuf> = existing
        .iter()
        .map(|p| fs::canonicalize(&p.ssh_key_path).unwrap_or_else(|_| p.ssh_key_path.clone()))
        .collect();
    let mut seen_aliases: HashSet<String> = existing
        .iter()
        .map(|p| p.ssh_host_alias.to_lowercase())
        .collect();

    let default_name = fallback_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Tu Nombre")
        .to_string();
    let default_email = fallback_email
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("tu@correo.com")
        .to_string();

    // 1. Parse ~/.ssh/config outside Gardener's managed block
    let config_path = ssh_config_path();
    if let Ok(config_text) = fs::read_to_string(&config_path) {
        for host in parse_ssh_config_hosts(&config_text) {
            let Some(ref id_file) = host.identity_file else {
                continue;
            };
            let key_path = expand_tilde(id_file);
            if !key_path.exists() {
                continue;
            }
            let canon = fs::canonicalize(&key_path).unwrap_or_else(|_| key_path.clone());
            if seen_keys.contains(&canon) || seen_aliases.contains(&host.alias.to_lowercase()) {
                continue;
            }

            // Prefer Git hosts (github/gitlab/bitbucket/User git) or any host with a valid key
            let is_git_like = host.user.as_deref() == Some("git")
                || host
                    .hostname
                    .as_deref()
                    .map(|h| {
                        let l = h.to_lowercase();
                        l.contains("github") || l.contains("gitlab") || l.contains("bitbucket") || l.contains("git")
                    })
                    .unwrap_or(false)
                || host.alias.to_lowercase().contains("git");

            if !is_git_like {
                continue;
            }

            let mut pub_os = key_path.as_os_str().to_os_string();
            pub_os.push(".pub");
            let pub_path = PathBuf::from(pub_os);
            let (key_type, comment) =
                parse_pub_key_info(&pub_path).unwrap_or_else(|| ("SSH".to_string(), None));

            let email = comment
                .as_ref()
                .filter(|c| c.contains('@'))
                .cloned()
                .unwrap_or_else(|| default_email.clone());

            let provider = infer_provider(host.hostname.as_deref(), &host.alias);
            let label = prettify_label(&host.alias);

            seen_keys.insert(canon);
            seen_aliases.insert(host.alias.to_lowercase());

            results.push(DiscoveredSshAccount {
                label,
                git_name: default_name.clone(),
                git_email: email,
                provider,
                ssh_host_alias: host.alias,
                ssh_key_path: key_path,
                key_type,
                source: "~/.ssh/config".to_string(),
                selected: true,
            });
        }
    }

    // 2. Scan ~/.ssh and ~/.ssh/gardener for standalone key pairs (*.pub + private key)
    let dirs_to_scan = [home_dir().join(".ssh"), gardener_ssh_dir()];
    for dir in dirs_to_scan {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut pub_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("pub"))
            .collect();
        pub_files.sort();

        for pub_path in pub_files {
            let Some(stem) = pub_path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let private_path = dir.join(stem);
            if !private_path.exists() {
                continue;
            }
            let canon = fs::canonicalize(&private_path).unwrap_or_else(|_| private_path.clone());
            if seen_keys.contains(&canon) {
                continue;
            }

            let (key_type, comment) =
                parse_pub_key_info(&pub_path).unwrap_or_else(|| ("SSH".to_string(), None));
            let email = comment
                .as_ref()
                .filter(|c| c.contains('@'))
                .cloned()
                .unwrap_or_else(|| default_email.clone());

            let label = prettify_label(stem);
            let hint = format!("{} {}", stem, email);
            let provider = infer_provider(None, &hint);
            let mut alias = format!("{}-{}", provider.default_alias_prefix(), slugify(&label));
            if seen_aliases.contains(&alias.to_lowercase()) {
                alias = format!("{}-{}", alias, results.len() + 2);
            }

            seen_keys.insert(canon);
            seen_aliases.insert(alias.to_lowercase());

            let source = if dir == gardener_ssh_dir() {
                "~/.ssh/gardener/".to_string()
            } else {
                "~/.ssh/".to_string()
            };

            results.push(DiscoveredSshAccount {
                label,
                git_name: default_name.clone(),
                git_email: email,
                provider,
                ssh_host_alias: alias,
                ssh_key_path: private_path,
                key_type,
                source,
                selected: true,
            });
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_managed_block_replace_preserves_user_config() {
        let original = "Host my-server\n    HostName 10.0.0.1\n";
        let block = format!("{}\nHost github-work\n{}\n", BLOCK_START, BLOCK_END);
        let first = replace_or_append_managed_block(original, &block);
        assert!(first.contains("Host my-server"));
        assert!(first.contains("Host github-work"));

        let block2 = format!("{}\nHost github-personal\n{}\n", BLOCK_START, BLOCK_END);
        let second = replace_or_append_managed_block(&first, &block2);
        assert!(second.contains("Host my-server"));
        assert!(!second.contains("Host github-work"));
        assert!(second.contains("Host github-personal"));
    }

    #[test]
    fn test_parse_ssh_config_hosts_ignores_managed_block() {
        let sample = format!(
            "Host github-work\n    HostName github.com\n    User git\n    IdentityFile ~/.ssh/id_ed25519_work\n\n{}\nHost github-managed\n    HostName github.com\n    IdentityFile ~/.ssh/gardener/id_ed25519_m\n{}\n",
            BLOCK_START, BLOCK_END
        );
        let hosts = parse_ssh_config_hosts(&sample);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "github-work");
        assert_eq!(hosts[0].hostname.as_deref(), Some("github.com"));
        assert_eq!(
            hosts[0].identity_file.as_deref(),
            Some("~/.ssh/id_ed25519_work")
        );
    }

    #[test]
    fn test_prettify_label() {
        assert_eq!(prettify_label("id_ed25519_trabajo"), "Trabajo");
        assert_eq!(prettify_label("github-personal"), "Personal");
        assert_eq!(prettify_label("id_ed25519"), "Principal");
    }
}
