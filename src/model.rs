use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const ACCENT_COLORS: &[&str] = &[
    "#10b981", // Emerald
    "#3b82f6", // Blue
    "#8b5cf6", // Violet
    "#f59e0b", // Amber
    "#ec4899", // Pink
    "#06b6d4", // Cyan
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GitProvider {
    GitHub,
    GitLab,
    Bitbucket,
    Custom(String),
}

impl GitProvider {
    pub fn hostname(&self) -> &str {
        match self {
            GitProvider::GitHub => "github.com",
            GitProvider::GitLab => "gitlab.com",
            GitProvider::Bitbucket => "bitbucket.org",
            GitProvider::Custom(host) => host.as_str(),
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            GitProvider::GitHub => "GitHub",
            GitProvider::GitLab => "GitLab",
            GitProvider::Bitbucket => "Bitbucket",
            GitProvider::Custom(_) => "Custom",
        }
    }

    pub fn default_alias_prefix(&self) -> &str {
        match self {
            GitProvider::GitHub => "github",
            GitProvider::GitLab => "gitlab",
            GitProvider::Bitbucket => "bitbucket",
            GitProvider::Custom(_) => "git",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitProfile {
    pub id: String,
    pub label: String,
    pub git_name: String,
    pub git_email: String,
    pub provider: GitProvider,
    pub ssh_host_alias: String,
    pub ssh_key_path: PathBuf,
    #[serde(default)]
    pub directories: Vec<String>,
    #[serde(default)]
    pub signing_enabled: bool,
    #[serde(default = "default_color")]
    pub color: String,
}

fn default_color() -> String {
    ACCENT_COLORS[0].to_string()
}

impl GitProfile {
    pub fn pub_key_path(&self) -> PathBuf {
        let mut p = self.ssh_key_path.as_os_str().to_os_string();
        p.push(".pub");
        PathBuf::from(p)
    }

    pub fn has_ssh_key(&self) -> bool {
        self.ssh_key_path.exists() && self.pub_key_path().exists()
    }

    pub fn color_u32(&self) -> u32 {
        let trimmed = self.color.trim_start_matches('#');
        u32::from_str_radix(trimmed, 16).unwrap_or(0x10b981)
    }

    pub fn clone_example(&self) -> String {
        format!("git@{}:usuario/repositorio.git", self.ssh_host_alias)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileStore {
    pub profiles: Vec<GitProfile>,
    pub active_global_id: Option<String>,
}

impl ProfileStore {
    pub fn find(&self, id: &str) -> Option<&GitProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut GitProfile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn active_profile(&self) -> Option<&GitProfile> {
        let id = self.active_global_id.as_deref()?;
        self.find(id)
    }
}

pub fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "account".to_string()
    } else {
        slug
    }
}

pub fn normalize_dir_path(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    if !s.is_empty() && !s.ends_with('/') {
        s.push('/');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slugify() {
        assert_eq!(slugify("Trabajo Empresa"), "trabajo-empresa");
        assert_eq!(slugify("  Personal_01!! "), "personal-01");
        assert_eq!(slugify("   "), "account");
    }

    #[test]
    fn test_normalize_dir_path() {
        assert_eq!(normalize_dir_path("~/Projects/work"), "~/Projects/work/");
        assert_eq!(normalize_dir_path("~/Projects/work/"), "~/Projects/work/");
        assert_eq!(normalize_dir_path("C:\\Users\\me\\work"), "C:/Users/me/work/");
    }
}
