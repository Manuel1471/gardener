use crate::model::{GitProfile, ProfileStore};
use crate::storage::{
    gardener_config_dir, gardener_gitconfig_inc_path, home_dir, profiles_gitconfig_dir,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const GIT_BLOCK_START: &str = "# >>> GARDENER MANAGED BLOCK (do not edit manually) >>>";
const GIT_BLOCK_END: &str = "# <<< GARDENER MANAGED BLOCK <<<";

pub fn global_gitconfig_path() -> PathBuf {
    home_dir().join(".gitconfig")
}

pub fn profile_gitconfig_path(profile_id: &str) -> PathBuf {
    profiles_gitconfig_dir().join(format!("{}.gitconfig", profile_id))
}

fn format_git_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn render_profile_gitconfig(profile: &GitProfile) -> String {
    let mut out = String::new();
    out.push_str("# Managed by Gardener\n");
    out.push_str("[user]\n");
    out.push_str(&format!("\tname = {}\n", profile.git_name));
    out.push_str(&format!("\temail = {}\n", profile.git_email));

    if profile.signing_enabled {
        let pub_path = format_git_path(&profile.pub_key_path());
        out.push_str(&format!("\tsigningkey = {}\n", pub_path));
        out.push_str("[gpg]\n");
        out.push_str("\tformat = ssh\n");
        out.push_str("[commit]\n");
        out.push_str("\tgpgsign = true\n");
    }

    let key_path = format_git_path(&profile.ssh_key_path);
    out.push_str("[core]\n");
    out.push_str(&format!(
        "\tsshCommand = ssh -i \"{}\" -o IdentitiesOnly=yes\n",
        key_path
    ));

    out
}

pub fn sync_git_configs(store: &ProfileStore) -> Result<(), String> {
    fs::create_dir_all(gardener_config_dir())
        .map_err(|e| format!("No se pudo crear config dir: {}", e))?;
    let profiles_dir = profiles_gitconfig_dir();
    fs::create_dir_all(&profiles_dir)
        .map_err(|e| format!("No se pudo crear profiles dir: {}", e))?;

    // Write each profile's isolated .gitconfig
    for profile in &store.profiles {
        let p_path = profile_gitconfig_path(&profile.id);
        let content = render_profile_gitconfig(profile);
        fs::write(&p_path, content)
            .map_err(|e| format!("No se pudo escribir {}: {}", p_path.display(), e))?;
    }

    // Build gardener's master gitconfig.inc
    let mut inc = String::new();
    inc.push_str("# Managed by Gardener — global active profile + directory rules\n");

    if let Some(active) = store.active_profile() {
        let p_path = format_git_path(&profile_gitconfig_path(&active.id));
        inc.push_str("\n[include]\n");
        inc.push_str(&format!("\tpath = {}\n", p_path));
    }

    for profile in &store.profiles {
        if profile.directories.is_empty() {
            continue;
        }
        let p_path = format_git_path(&profile_gitconfig_path(&profile.id));
        for dir in &profile.directories {
            if dir.trim().is_empty() {
                continue;
            }
            inc.push_str(&format!("\n[includeIf \"gitdir:{}\"]\n", dir));
            inc.push_str(&format!("\tpath = {}\n", p_path));
        }
    }

    let inc_path = gardener_gitconfig_inc_path();
    fs::write(&inc_path, inc)
        .map_err(|e| format!("No se pudo escribir {}: {}", inc_path.display(), e))?;

    // Ensure ~/.gitconfig includes gardener's gitconfig.inc via a safe managed block
    let global_path = global_gitconfig_path();
    let existing = if global_path.exists() {
        fs::read_to_string(&global_path)
            .map_err(|e| format!("No se pudo leer ~/.gitconfig: {}", e))?
    } else {
        String::new()
    };

    let block = format!(
        "{}\n[include]\n\tpath = {}\n{}\n",
        GIT_BLOCK_START,
        format_git_path(&inc_path),
        GIT_BLOCK_END
    );
    let updated = replace_or_append_git_block(&existing, &block);
    fs::write(&global_path, updated)
        .map_err(|e| format!("No se pudo escribir ~/.gitconfig: {}", e))?;

    Ok(())
}

fn replace_or_append_git_block(content: &str, managed_block: &str) -> String {
    if let (Some(start), Some(end_marker)) =
        (content.find(GIT_BLOCK_START), content.find(GIT_BLOCK_END))
    {
        let end = end_marker + GIT_BLOCK_END.len();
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

pub fn read_current_global_identity() -> (Option<String>, Option<String>) {
    let name = run_git_config_get("user.name");
    let email = run_git_config_get("user.email");
    (name, email)
}

fn run_git_config_get(key: &str) -> Option<String> {
    let output = Command::new("git")
        .arg("config")
        .arg("--global")
        .arg("--includes")
        .arg("--get")
        .arg(key)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}
