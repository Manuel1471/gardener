use crate::git;
use crate::model::{ACCENT_COLORS, GitProfile, GitProvider, ProfileStore, normalize_dir_path};
use crate::ssh::{self, DiscoveredSshAccount};
use crate::storage;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme;
use gpui::{
    ClipboardItem, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window, div, prelude::*, px,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ViewMode {
    Detail,
    Create,
    Edit(String),
    ImportSsh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ProviderChoice {
    GitHub,
    GitLab,
    Bitbucket,
    Custom,
}

#[derive(Clone, Debug)]
struct StatusBanner {
    text: String,
    is_error: bool,
}

pub struct GardenerApp {
    store: ProfileStore,
    selected_id: Option<String>,
    mode: ViewMode,
    status: Option<StatusBanner>,
    ssh_test_output: Option<(String, bool)>,
    confirm_delete_id: Option<String>,
    live_global_identity: (Option<String>, Option<String>),
    discovered_ssh: Vec<DiscoveredSshAccount>,

    // Form inputs (create / edit)
    input_label: Entity<TextInput>,
    input_git_name: Entity<TextInput>,
    input_git_email: Entity<TextInput>,
    input_ssh_alias: Entity<TextInput>,
    input_custom_host: Entity<TextInput>,
    form_provider: ProviderChoice,
    form_color: String,
    form_signing: bool,
    form_auto_generate_key: bool,

    // Directory rule input (detail view)
    input_new_dir: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
}

impl GardenerApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = storage::load_store().unwrap_or_default();
        // Ensure ~/.gitconfig & ~/.ssh/config point to the current ~/.config/gardener path
        if !store.profiles.is_empty() {
            let _ = git::sync_git_configs(&store);
        }
        let selected_id = store
            .active_global_id
            .clone()
            .or_else(|| store.profiles.first().map(|p| p.id.clone()));
        let live_global_identity = git::read_current_global_identity();
        let discovered_ssh = ssh::discover_existing_ssh_accounts(
            &store.profiles,
            live_global_identity.0.as_deref(),
            live_global_identity.1.as_deref(),
        );

        let input_label = cx.new(|cx| TextInput::new("Ej. Trabajo, Personal, Cliente...", cx));
        let input_git_name = cx.new(|cx| TextInput::new("Ej. Manuel García", cx));
        let input_git_email = cx.new(|cx| TextInput::new("Ej. manuel@empresa.com", cx));
        let input_ssh_alias = cx.new(|cx| TextInput::new("Opcional (ej. github-trabajo)", cx));
        let input_custom_host = cx.new(|cx| TextInput::new("Ej. git.miempresa.com", cx));
        let input_new_dir = cx.new(|cx| TextInput::new("Ej. ~/Projects/trabajo/ (Enter para agregar)", cx));

        let dir_sub = cx.subscribe(&input_new_dir, |this, _, event: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(_) = event {
                if let Some(pid) = this.selected_id.clone() {
                    this.add_directory_rule(&pid, cx);
                }
            }
        });

        Self {
            store,
            selected_id,
            mode: ViewMode::Detail,
            status: None,
            ssh_test_output: None,
            confirm_delete_id: None,
            live_global_identity,
            discovered_ssh,
            input_label,
            input_git_name,
            input_git_email,
            input_ssh_alias,
            input_custom_host,
            form_provider: ProviderChoice::GitHub,
            form_color: ACCENT_COLORS[0].to_string(),
            form_signing: false,
            form_auto_generate_key: true,
            input_new_dir,
            _subscriptions: vec![dir_sub],
        }
    }

    fn refresh_discovered_ssh(&mut self) {
        self.discovered_ssh = ssh::discover_existing_ssh_accounts(
            &self.store.profiles,
            self.live_global_identity.0.as_deref(),
            self.live_global_identity.1.as_deref(),
        );
    }

    fn set_ok(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Some(StatusBanner {
            text: msg.into(),
            is_error: false,
        });
        cx.notify();
    }

    fn set_err(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Some(StatusBanner {
            text: msg.into(),
            is_error: true,
        });
        cx.notify();
    }

    fn persist_and_sync(&mut self) -> Result<(), String> {
        storage::save_store(&self.store)?;
        ssh::sync_ssh_config(&self.store)?;
        git::sync_git_configs(&self.store)?;
        self.live_global_identity = git::read_current_global_identity();
        self.refresh_discovered_ssh();
        Ok(())
    }

    fn open_import_ssh(&mut self, cx: &mut Context<Self>) {
        self.refresh_discovered_ssh();
        self.confirm_delete_id = None;
        self.mode = ViewMode::ImportSsh;
        if self.discovered_ssh.is_empty() {
            self.set_ok("No se encontraron llaves nuevas por importar en ~/.ssh.", cx);
        } else {
            self.set_ok(
                format!(
                    "Se detectaron {} llaves/cuentas listas para importar desde ~/.ssh.",
                    self.discovered_ssh.len()
                ),
                cx,
            );
        }
    }

    fn import_selected_ssh(&mut self, cx: &mut Context<Self>) {
        let to_import: Vec<DiscoveredSshAccount> = self
            .discovered_ssh
            .iter()
            .filter(|item| item.selected)
            .cloned()
            .collect();

        if to_import.is_empty() {
            self.set_err("Selecciona al menos una llave SSH para importar.", cx);
            return;
        }

        let count = to_import.len();
        let mut first_id = None;
        for item in &to_import {
            let profile = storage::build_profile_from_discovered(&self.store.profiles, item);
            if first_id.is_none() {
                first_id = Some(profile.id.clone());
            }
            self.store.profiles.push(profile);
        }

        if self.store.active_global_id.is_none() {
            self.store.active_global_id = first_id.clone();
        }
        if first_id.is_some() {
            self.selected_id = first_id;
        }
        self.mode = ViewMode::Detail;

        match self.persist_and_sync() {
            Ok(()) => self.set_ok(
                format!(
                    "Se importaron {} cuenta(s) desde ~/.ssh. Puedes editar nombre/correo en cada perfil.",
                    count
                ),
                cx,
            ),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn start_create(&mut self, cx: &mut Context<Self>) {
        self.input_label.update(cx, |i, cx| i.clear(cx));
        self.input_git_name.update(cx, |i, cx| i.clear(cx));
        self.input_git_email.update(cx, |i, cx| i.clear(cx));
        self.input_ssh_alias.update(cx, |i, cx| i.clear(cx));
        self.input_custom_host.update(cx, |i, cx| i.clear(cx));
        self.form_provider = ProviderChoice::GitHub;
        let next_color = ACCENT_COLORS[self.store.profiles.len() % ACCENT_COLORS.len()];
        self.form_color = next_color.to_string();
        self.form_signing = false;
        self.form_auto_generate_key = true;
        self.confirm_delete_id = None;
        self.mode = ViewMode::Create;
        cx.notify();
    }

    fn start_edit(&mut self, profile: &GitProfile, cx: &mut Context<Self>) {
        self.input_label
            .update(cx, |i, cx| i.set_value(&profile.label, cx));
        self.input_git_name
            .update(cx, |i, cx| i.set_value(&profile.git_name, cx));
        self.input_git_email
            .update(cx, |i, cx| i.set_value(&profile.git_email, cx));
        self.input_ssh_alias
            .update(cx, |i, cx| i.set_value(&profile.ssh_host_alias, cx));

        match &profile.provider {
            GitProvider::GitHub => {
                self.form_provider = ProviderChoice::GitHub;
                self.input_custom_host.update(cx, |i, cx| i.clear(cx));
            }
            GitProvider::GitLab => {
                self.form_provider = ProviderChoice::GitLab;
                self.input_custom_host.update(cx, |i, cx| i.clear(cx));
            }
            GitProvider::Bitbucket => {
                self.form_provider = ProviderChoice::Bitbucket;
                self.input_custom_host.update(cx, |i, cx| i.clear(cx));
            }
            GitProvider::Custom(h) => {
                self.form_provider = ProviderChoice::Custom;
                self.input_custom_host
                    .update(cx, |i, cx| i.set_value(h, cx));
            }
        }

        self.form_color = profile.color.clone();
        self.form_signing = profile.signing_enabled;
        self.form_auto_generate_key = false;
        self.confirm_delete_id = None;
        self.mode = ViewMode::Edit(profile.id.clone());
        cx.notify();
    }

    fn import_current_git_user(&mut self, cx: &mut Context<Self>) {
        let (name, email) = git::read_current_global_identity();
        self.start_create(cx);
        self.input_label
            .update(cx, |i, cx| i.set_value("Personal", cx));
        if let Some(n) = name {
            self.input_git_name.update(cx, |i, cx| i.set_value(n, cx));
        }
        if let Some(e) = email {
            self.input_git_email.update(cx, |i, cx| i.set_value(e, cx));
        }
        self.set_ok(
            "Datos importados de tu git config global. Revisa y guarda.",
            cx,
        );
    }

    fn save_form(&mut self, cx: &mut Context<Self>) {
        let label = self.input_label.read(cx).value.trim().to_string();
        let git_name = self.input_git_name.read(cx).value.trim().to_string();
        let git_email = self.input_git_email.read(cx).value.trim().to_string();
        let ssh_alias = self.input_ssh_alias.read(cx).value.trim().to_string();
        let custom_host = self.input_custom_host.read(cx).value.trim().to_string();

        if label.is_empty() || git_name.is_empty() || git_email.is_empty() {
            self.set_err("Completa etiqueta, nombre y correo de Git.", cx);
            return;
        }

        let provider = match self.form_provider {
            ProviderChoice::GitHub => GitProvider::GitHub,
            ProviderChoice::GitLab => GitProvider::GitLab,
            ProviderChoice::Bitbucket => GitProvider::Bitbucket,
            ProviderChoice::Custom => {
                if custom_host.is_empty() {
                    self.set_err("Indica el hostname personalizado (ej. git.empresa.com).", cx);
                    return;
                }
                GitProvider::Custom(custom_host)
            }
        };

        match self.mode.clone() {
            ViewMode::Create => {
                let profile = storage::build_profile(
                    &self.store.profiles,
                    label,
                    git_name,
                    git_email,
                    provider,
                    ssh_alias,
                    self.form_color.clone(),
                    self.form_signing,
                );
                let new_id = profile.id.clone();
                let mut key_msg = String::new();

                if self.form_auto_generate_key {
                    match ssh::generate_ed25519_key(&profile) {
                        Ok(_) => key_msg = " y llave Ed25519 generada".to_string(),
                        Err(e) => {
                            self.set_err(format!("Cuenta creada, pero error en llave: {}", e), cx);
                        }
                    }
                }

                self.store.profiles.push(profile);
                if self.store.active_global_id.is_none() {
                    self.store.active_global_id = Some(new_id.clone());
                }
                self.selected_id = Some(new_id);
                self.mode = ViewMode::Detail;

                match self.persist_and_sync() {
                    Ok(()) => self.set_ok(
                        format!("Cuenta guardada{} y sincronizada.", key_msg),
                        cx,
                    ),
                    Err(e) => self.set_err(e, cx),
                }
            }
            ViewMode::Edit(id) => {
                if let Some(p) = self.store.find_mut(&id) {
                    p.label = label;
                    p.git_name = git_name;
                    p.git_email = git_email;
                    p.provider = provider;
                    if !ssh_alias.is_empty() {
                        p.ssh_host_alias = ssh_alias;
                    }
                    p.color = self.form_color.clone();
                    p.signing_enabled = self.form_signing;
                }
                self.mode = ViewMode::Detail;
                match self.persist_and_sync() {
                    Ok(()) => self.set_ok("Perfil actualizado y sincronizado.", cx),
                    Err(e) => self.set_err(e, cx),
                }
            }
            ViewMode::Detail | ViewMode::ImportSsh => {}
        }
    }

    fn activate_global(&mut self, id: String, cx: &mut Context<Self>) {
        self.store.active_global_id = Some(id.clone());
        let label = self
            .store
            .find(&id)
            .map(|p| p.label.clone())
            .unwrap_or_default();
        match self.persist_and_sync() {
            Ok(()) => self.set_ok(format!("Cuenta '{}' activa globalmente.", label), cx),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn generate_key_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.store.find(id).cloned() else {
            return;
        };
        match ssh::generate_ed25519_key(&profile) {
            Ok(_) => {
                let _ = self.persist_and_sync();
                self.set_ok(
                    format!("Llave Ed25519 creada en {}", profile.ssh_key_path.display()),
                    cx,
                );
            }
            Err(e) => self.set_err(e, cx),
        }
    }

    fn copy_pub_key(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.store.find(id).cloned() else {
            return;
        };
        match ssh::read_public_key(&profile) {
            Ok(pub_key) => {
                cx.write_to_clipboard(ClipboardItem::new_string(pub_key));
                self.set_ok(
                    "Llave pública (.pub) copiada. Pégala en Settings → SSH Keys de tu proveedor.",
                    cx,
                );
            }
            Err(e) => self.set_err(e, cx),
        }
    }

    fn copy_text(&mut self, text: String, label: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_ok(format!("{} copiado al portapapeles.", label), cx);
    }

    fn add_key_to_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.store.find(id).cloned() else {
            return;
        };
        match ssh::add_key_to_agent(&profile) {
            Ok(msg) => self.set_ok(msg, cx),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn test_ssh(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.store.find(id).cloned() else {
            return;
        };
        let _ = ssh::sync_ssh_config(&self.store);
        match ssh::test_ssh_connection(&profile) {
            Ok(msg) => {
                self.ssh_test_output = Some((msg, true));
                self.set_ok("Conexión SSH verificada con éxito.", cx);
            }
            Err(err) => {
                self.ssh_test_output = Some((err, false));
                self.set_err(
                    "La prueba SSH falló. Asegúrate de haber pegado la llave .pub en tu proveedor.",
                    cx,
                );
            }
        }
    }

    fn add_directory_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let raw = self.input_new_dir.read(cx).value.clone();
        let normalized = normalize_dir_path(&raw);
        if normalized.is_empty() {
            self.set_err("Escribe una ruta de carpeta (ej. ~/Projects/trabajo/).", cx);
            return;
        }
        if let Some(p) = self.store.find_mut(id) {
            if !p.directories.contains(&normalized) {
                p.directories.push(normalized.clone());
            }
        }
        self.input_new_dir.update(cx, |i, cx| i.clear(cx));
        match self.persist_and_sync() {
            Ok(()) => self.set_ok(format!("Regla automática agregada: {}", normalized), cx),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn remove_directory_rule(&mut self, id: &str, dir: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.store.find_mut(id) {
            p.directories.retain(|d| d != dir);
        }
        match self.persist_and_sync() {
            Ok(()) => self.set_ok(format!("Regla eliminada: {}", dir), cx),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.confirm_delete_id.as_deref() != Some(id) {
            self.confirm_delete_id = Some(id.to_string());
            self.set_err(
                "Haz clic de nuevo en 'Confirmar eliminar' para quitar el perfil (las llaves en disco NO se borran).",
                cx,
            );
            return;
        }

        self.store.profiles.retain(|p| p.id != id);
        if self.store.active_global_id.as_deref() == Some(id) {
            self.store.active_global_id = self.store.profiles.first().map(|p| p.id.clone());
        }
        self.selected_id = self.store.profiles.first().map(|p| p.id.clone());
        self.confirm_delete_id = None;
        self.ssh_test_output = None;

        match self.persist_and_sync() {
            Ok(()) => self.set_ok("Perfil eliminado y configuración sincronizada.", cx),
            Err(e) => self.set_err(e, cx),
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_id = self.store.active_global_id.clone();
        let selected_id = self.selected_id.clone();
        let active_profile = self.store.active_profile().cloned();
        let discovered_count = self.discovered_ssh.len();

        div()
            .w(px(252.0))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme::color(theme::BG_SIDEBAR))
            .border_r_1()
            .border_color(theme::color(theme::BORDER_SUBTLE))
            // App header
            .child(
                div()
                    .px(px(16.0))
                    .py(px(14.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .border_b_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .child(
                        div()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(8.0))
                            .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                            .border_1()
                            .border_color(theme::color_alpha(theme::ACCENT_EMERALD, 0.45))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::color(theme::ACCENT_EMERALD))
                            .child("G"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                    .child("Gardener"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_MUTED))
                                    .child("Cuentas Git & Llaves SSH"),
                            ),
                    ),
            )
            // Live Global Account Pill
            .child(
                div()
                    .px(px(12.0))
                    .pt(px(10.0))
                    .pb(px(4.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(theme::color(theme::BG_CARD))
                            .border_1()
                            .border_color(theme::color(theme::BORDER_SUBTLE))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(if active_profile.is_some() {
                                                theme::color(theme::ACCENT_EMERALD)
                                            } else {
                                                theme::color(theme::TEXT_MUTED)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::color(theme::TEXT_MUTED))
                                            .child("ACTIVA GLOBALMENTE"),
                                    ),
                            )
                            .child(match active_profile {
                                Some(ref p) => div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::color(theme::TEXT_PRIMARY))
                                            .child(p.label.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(theme::color(theme::TEXT_SECONDARY))
                                            .overflow_hidden()
                                            .child(p.git_email.clone()),
                                    ),
                                None => div()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_MUTED))
                                    .child("Ninguna seleccionada"),
                            }),
                    ),
            )
            // Profiles list
            .child(
                div()
                    .id("sidebar-profiles-scroll")
                    .flex_1()
                    .min_h_0()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .px(px(6.0))
                            .pb(px(2.0))
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::TEXT_MUTED))
                            .child(format!("TUS CUENTAS ({})", self.store.profiles.len())),
                    )
                    .children(self.store.profiles.iter().map(|profile| {
                        let pid = profile.id.clone();
                        let is_selected = selected_id.as_deref() == Some(pid.as_str())
                            && self.mode == ViewMode::Detail;
                        let is_active = active_id.as_deref() == Some(pid.as_str());
                        let has_key = profile.has_ssh_key();
                        let dir_count = profile.directories.len();
                        let accent = profile.color_u32();

                        div()
                            .id(SharedString::from(format!("profile-{}", pid)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_id = Some(pid.clone());
                                this.mode = ViewMode::Detail;
                                this.ssh_test_output = None;
                                this.confirm_delete_id = None;
                                cx.notify();
                            }))
                            .px(px(10.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .bg(if is_selected {
                                theme::color(theme::BG_ELEVATED)
                            } else {
                                theme::color(theme::BG_SIDEBAR)
                            })
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .border_1()
                            .border_color(if is_selected {
                                theme::color(theme::BORDER_STRONG)
                            } else {
                                gpui::transparent_black()
                            })
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .w(px(9.0))
                                                    .h(px(9.0))
                                                    .rounded_full()
                                                    .bg(theme::color(accent)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                                    .child(profile.label.clone()),
                                            ),
                                    )
                                    .when(is_active, |el| {
                                        el.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                                                .text_size(px(9.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(theme::color(theme::ACCENT_EMERALD))
                                                .child("GLOBAL"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .pl(px(17.0))
                                    .w_full()
                                    .min_w_0()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                    .truncate()
                                    .child(profile.git_email.clone()),
                            )
                            .child(
                                div()
                                    .pl(px(17.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(if has_key {
                                                theme::color(theme::ACCENT_EMERALD_DARK)
                                            } else {
                                                theme::color(theme::ACCENT_AMBER_DARK)
                                            })
                                            .text_size(px(10.0))
                                            .text_color(if has_key {
                                                theme::color(theme::ACCENT_EMERALD)
                                            } else {
                                                theme::color(theme::ACCENT_AMBER)
                                            })
                                            .child(if has_key { "SSH ✓" } else { "Sin SSH" }),
                                    )
                                    .when(dir_count > 0, |el| {
                                        el.child(
                                            div()
                                                .px(px(5.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(theme::color(theme::ACCENT_BLUE_DARK))
                                                .text_size(px(10.0))
                                                .text_color(theme::color(theme::ACCENT_BLUE))
                                                .child(format!("{} dir", dir_count)),
                                        )
                                    }),
                            )
                    })),
            )
            // Bottom actions
            .child(
                div()
                    .p(px(12.0))
                    .border_t_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("btn-new-account")
                            .on_click(cx.listener(|this, _, _, cx| this.start_create(cx)))
                            .w_full()
                            .h(px(34.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::ACCENT_EMERALD))
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::BG_BASE))
                            .child("+ Nueva cuenta"),
                    )
                    .child(
                        div()
                            .id("btn-import-ssh")
                            .on_click(cx.listener(|this, _, _, cx| this.open_import_ssh(cx)))
                            .w_full()
                            .h(px(32.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(if self.mode == ViewMode::ImportSsh {
                                theme::color(theme::ACCENT_BLUE_DARK)
                            } else {
                                theme::color(theme::BG_ELEVATED)
                            })
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .border_1()
                            .border_color(if discovered_count > 0 {
                                theme::color_alpha(theme::ACCENT_BLUE, 0.55)
                            } else {
                                theme::color(theme::BORDER_SUBTLE)
                            })
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.0))
                            .text_color(theme::color(theme::TEXT_PRIMARY))
                            .child("Importar desde ~/.ssh")
                            .when(discovered_count > 0, |el| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(99.0))
                                        .bg(theme::color(theme::ACCENT_BLUE))
                                        .text_size(px(10.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::color(theme::TEXT_PRIMARY))
                                        .child(format!("{}", discovered_count)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("btn-import-git")
                            .on_click(cx.listener(|this, _, _, cx| this.import_current_git_user(cx)))
                            .w_full()
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .text_color(theme::color(theme::TEXT_MUTED))
                            .child("Importar git config actual"),
                    ),
            )
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let discovered_count = self.discovered_ssh.len();

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.0))
            .p(px(32.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(48.0))
                            .h(px(48.0))
                            .rounded(px(13.0))
                            .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                            .border_1()
                            .border_color(theme::color_alpha(theme::ACCENT_EMERALD, 0.45))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(22.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::color(theme::ACCENT_EMERALD))
                            .child("G"),
                    )
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::TEXT_PRIMARY))
                            .child("Bienvenido a Gardener"),
                    )
                    .child(
                        div()
                            .max_w(px(460.0))
                            .text_center()
                            .text_size(px(13.0))
                            .text_color(theme::color(theme::TEXT_SECONDARY))
                            .child("Controla todas tus cuentas de Git y llaves SSH en un solo lugar, sin conflictos ni configuraciones manuales."),
                    ),
            )
            // 3-step visual guide
            .child(
                div()
                    .w_full()
                    .max_w(px(600.0))
                    .flex()
                    .gap(px(10.0))
                    .child(self.onboarding_card(
                        "1",
                        "Importa o crea",
                        "Trae tus llaves existentes de ~/.ssh o genera nuevas Ed25519 ordenadas.",
                    ))
                    .child(self.onboarding_card(
                        "2",
                        "Copia tu llave .pub",
                        "Con 1 clic copias la llave pública para pegarla en GitHub, GitLab o Bitbucket.",
                    ))
                    .child(self.onboarding_card(
                        "3",
                        "Cambia sin fricción",
                        "Activa una cuenta global o asigna carpetas para cambio automático.",
                    )),
            )
            // Primary CTAs
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .gap(px(10.0))
                    .when(discovered_count > 0, |el| {
                        el.child(
                            div()
                                .id("empty-import-ssh")
                                .on_click(cx.listener(|this, _, _, cx| this.open_import_ssh(cx)))
                                .px(px(16.0))
                                .py(px(10.0))
                                .rounded(px(8.0))
                                .bg(theme::color(theme::ACCENT_BLUE))
                                .hover(|s| s.opacity(0.9))
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::color(theme::TEXT_PRIMARY))
                                .child(format!(
                                    "Importar {} llave(s) detectada(s) en ~/.ssh",
                                    discovered_count
                                )),
                        )
                    })
                    .child(
                        div()
                            .id("empty-create")
                            .on_click(cx.listener(|this, _, _, cx| this.start_create(cx)))
                            .px(px(16.0))
                            .py(px(10.0))
                            .rounded(px(8.0))
                            .bg(theme::color(theme::ACCENT_EMERALD))
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::BG_BASE))
                            .child("+ Crear cuenta nueva"),
                    ),
            )
    }

    fn onboarding_card(&self, step: &str, title: &str, desc: &str) -> impl IntoElement {
        div()
            .flex_1()
            .p(px(13.0))
            .rounded(px(10.0))
            .bg(theme::color(theme::BG_CARD))
            .border_1()
            .border_color(theme::color(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded_full()
                    .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::color(theme::ACCENT_EMERALD))
                    .child(step.to_string()),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::color(theme::TEXT_PRIMARY))
                    .child(title.to_string()),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::color(theme::TEXT_MUTED))
                    .child(desc.to_string()),
            )
    }

    fn render_import_ssh(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected_count = self.discovered_ssh.iter().filter(|d| d.selected).count();
        let all_selected = !self.discovered_ssh.is_empty()
            && selected_count == self.discovered_ssh.len();

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .p(px(22.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                    .child("Importar desde ~/.ssh"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                    .child("Escaneamos ~/.ssh/config y tus llaves existentes. Tus archivos originales no se mueven ni se borran."),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-rescan-ssh")
                            .on_click(cx.listener(|this, _, _, cx| this.open_import_ssh(cx)))
                            .px(px(11.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(theme::color(theme::BG_ELEVATED))
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .border_1()
                            .border_color(theme::color(theme::BORDER_SUBTLE))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(theme::color(theme::TEXT_SECONDARY))
                            .child("↻ Re-escanear"),
                    ),
            )
            // Selection bar
            .when(!self.discovered_ssh.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::color(theme::TEXT_MUTED))
                                .child(format!(
                                    "{} de {} seleccionadas para importar",
                                    selected_count,
                                    self.discovered_ssh.len()
                                )),
                        )
                        .child(
                            div()
                                .id("btn-toggle-all-ssh")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let target = !all_selected;
                                    for item in &mut this.discovered_ssh {
                                        item.selected = target;
                                    }
                                    cx.notify();
                                }))
                                .px(px(9.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(theme::color(theme::BG_ELEVATED))
                                .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(theme::color(theme::TEXT_SECONDARY))
                                .child(if all_selected {
                                    "Deseleccionar todas"
                                } else {
                                    "Seleccionar todas"
                                }),
                        ),
                )
            })
            // List of discovered keys
            .child(
                div()
                    .id("import-ssh-scroll")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .overflow_y_scroll()
                    .when(self.discovered_ssh.is_empty(), |el| {
                        el.child(
                            div()
                                .p(px(24.0))
                                .rounded(px(10.0))
                                .bg(theme::color(theme::BG_CARD))
                                .border_1()
                                .border_color(theme::color(theme::BORDER_SUBTLE))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::color(theme::TEXT_PRIMARY))
                                        .child("No hay llaves nuevas por importar"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme::color(theme::TEXT_MUTED))
                                        .child("Todas las llaves encontradas en ~/.ssh ya están en Gardener o la carpeta ~/.ssh está vacía."),
                                ),
                        )
                    })
                    .children(self.discovered_ssh.iter().enumerate().map(|(idx, item)| {
                        let checked = item.selected;
                        div()
                            .id(SharedString::from(format!("disc-ssh-{}", idx)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(entry) = this.discovered_ssh.get_mut(idx) {
                                    entry.selected = !entry.selected;
                                    cx.notify();
                                }
                            }))
                            .p(px(13.0))
                            .rounded(px(10.0))
                            .bg(theme::color(theme::BG_CARD))
                            .border_1()
                            .border_color(if checked {
                                theme::color_alpha(theme::ACCENT_EMERALD, 0.55)
                            } else {
                                theme::color(theme::BORDER_SUBTLE)
                            })
                            .hover(|s| s.bg(theme::color(theme::BG_ELEVATED)))
                            .cursor_pointer()
                            .flex()
                            .items_start()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .bg(if checked {
                                        theme::color(theme::ACCENT_EMERALD)
                                    } else {
                                        theme::color(theme::BG_INPUT)
                                    })
                                    .border_1()
                                    .border_color(if checked {
                                        theme::color(theme::ACCENT_EMERALD)
                                    } else {
                                        theme::color(theme::BORDER_STRONG)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::color(theme::BG_BASE))
                                    .child(if checked { "✓" } else { "" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                            .text_color(theme::color(
                                                                theme::TEXT_PRIMARY,
                                                            ))
                                                            .child(item.label.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded(px(4.0))
                                                            .bg(theme::color(theme::BG_ELEVATED))
                                                            .text_size(px(10.0))
                                                            .text_color(theme::color(
                                                                theme::TEXT_SECONDARY,
                                                            ))
                                                            .child(
                                                                item.provider
                                                                    .display_name()
                                                                    .to_string(),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded(px(4.0))
                                                            .bg(theme::color(
                                                                theme::ACCENT_EMERALD_DARK,
                                                            ))
                                                            .text_size(px(10.0))
                                                            .text_color(theme::color(
                                                                theme::ACCENT_EMERALD,
                                                            ))
                                                            .child(item.key_type.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(theme::color(theme::ACCENT_BLUE_DARK))
                                                    .text_size(px(10.0))
                                                    .text_color(theme::color(theme::ACCENT_BLUE))
                                                    .child(item.source.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(theme::color(theme::TEXT_SECONDARY))
                                            .child(format!(
                                                "Correo: {}  ·  Host: {}",
                                                item.git_email, item.ssh_host_alias
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(theme::color(theme::TEXT_MUTED))
                                            .child(format!(
                                                "Llave: {}",
                                                item.ssh_key_path.display()
                                            )),
                                    ),
                            )
                    })),
            )
            // Footer actions
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("btn-import-cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mode = ViewMode::Detail;
                                cx.notify();
                            }))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::BG_ELEVATED))
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .border_1()
                            .border_color(theme::color(theme::BORDER_SUBTLE))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(theme::color(theme::TEXT_SECONDARY))
                            .child("Volver"),
                    )
                    .when(selected_count > 0, |el| {
                        el.child(
                            div()
                                .id("btn-import-confirm")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.import_selected_ssh(cx)),
                                )
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(7.0))
                                .bg(theme::color(theme::ACCENT_EMERALD))
                                .hover(|s| s.opacity(0.9))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::color(theme::BG_BASE))
                                .child(format!("Importar seleccionadas ({})", selected_count)),
                        )
                    }),
            )
    }

    fn section_header(&self, step: &str, title: &str, subtitle: &str) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_start()
            .gap(px(9.0))
            .child(
                div()
                    .mt(px(1.0))
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme::color(theme::BG_ELEVATED))
                    .border_1()
                    .border_color(theme::color(theme::BORDER_STRONG))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::color(theme::TEXT_PRIMARY))
                    .child(step.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::TEXT_PRIMARY))
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme::color(theme::TEXT_MUTED))
                            .child(subtitle.to_string()),
                    ),
            )
    }

    fn stat_chip(&self, label: &str, value: String, accent_hex: u32) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(9.0))
            .bg(theme::color(theme::BG_CARD))
            .border_1()
            .border_color(theme::color(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::color(theme::TEXT_MUTED))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::color(accent_hex))
                    .truncate()
                    .child(value),
            )
    }

    fn render_detail(&self, profile: GitProfile, cx: &mut Context<Self>) -> impl IntoElement {
        let is_global = self.store.active_global_id.as_deref() == Some(profile.id.as_str());
        let has_key = profile.has_ssh_key();
        let key_type = if has_key {
            ssh::detect_key_type(&profile)
        } else {
            "Sin llave".to_string()
        };
        let fingerprint = ssh::read_fingerprint(&profile);
        let pub_key_preview = ssh::read_public_key(&profile).ok().map(|k| {
            if k.len() > 70 {
                format!("{}...{}", &k[..44], &k[k.len() - 20..])
            } else {
                k
            }
        });
        let pid = profile.id.clone();
        let pid_gen = pid.clone();
        let pid_copy = pid.clone();
        let pid_agent = pid.clone();
        let pid_test = pid.clone();
        let pid_dir = pid.clone();
        let pid_del = pid.clone();
        let pid_act = pid.clone();
        let profile_for_edit = profile.clone();
        let clone_cmd = format!("git clone {}", profile.clone_example());
        let clone_cmd_copy = clone_cmd.clone();
        let confirm_delete = self.confirm_delete_id.as_deref() == Some(pid.as_str());
        let dir_count = profile.directories.len();

        div()
            .id("detail-main-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .px(px(22.0))
            .pt(px(20.0))
            .pb(px(28.0))
            .flex()
            .flex_col()
            .gap(px(13.0))
            .overflow_y_scroll()
            // Top Profile Header
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .w(px(40.0))
                                    .h(px(40.0))
                                    .flex_shrink_0()
                                    .rounded(px(10.0))
                                    .bg(theme::color_alpha(profile.color_u32(), 0.18))
                                    .border_1()
                                    .border_color(theme::color_alpha(profile.color_u32(), 0.55))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(16.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::color(profile.color_u32()))
                                    .child(
                                        profile
                                            .label
                                            .chars()
                                            .next()
                                            .unwrap_or('G')
                                            .to_ascii_uppercase()
                                            .to_string(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(18.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                                    .child(profile.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(2.0))
                                                    .rounded(px(5.0))
                                                    .bg(theme::color(theme::BG_ELEVATED))
                                                    .text_size(px(11.0))
                                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                                    .child(
                                                        profile
                                                            .provider
                                                            .display_name()
                                                            .to_string(),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(theme::color(theme::TEXT_SECONDARY))
                                            .child(format!(
                                                "{}  ·  {}",
                                                profile.git_name, profile.git_email
                                            )),
                                    ),
                            ),
                    )
                    .child(if is_global {
                        div()
                            .flex_shrink_0()
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                            .border_1()
                            .border_color(theme::color_alpha(theme::ACCENT_EMERALD, 0.5))
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::ACCENT_EMERALD))
                            .child("● Activa Globalmente")
                            .into_any_element()
                    } else {
                        div()
                            .id("btn-activate-global")
                            .flex_shrink_0()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_global(pid_act.clone(), cx);
                            }))
                            .px(px(13.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::ACCENT_EMERALD))
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::BG_BASE))
                            .child("Activar como Global")
                            .into_any_element()
                    }),
            )
            // 3-Column Quick Status Strip
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .flex()
                    .gap(px(10.0))
                    .child(self.stat_chip(
                        "MODO DE USO",
                        if is_global {
                            "Global por defecto".to_string()
                        } else if dir_count > 0 {
                            "Automática por carpeta".to_string()
                        } else {
                            "Disponible / Alias SSH".to_string()
                        },
                        if is_global {
                            theme::ACCENT_EMERALD
                        } else {
                            theme::TEXT_PRIMARY
                        },
                    ))
                    .child(self.stat_chip(
                        "LLAVE SSH",
                        if has_key {
                            format!("{} lista", key_type)
                        } else {
                            "Pendiente de generar".to_string()
                        },
                        if has_key {
                            theme::ACCENT_EMERALD
                        } else {
                            theme::ACCENT_AMBER
                        },
                    ))
                    .child(self.stat_chip(
                        "CARPETAS AUTOMÁTICAS",
                        if dir_count == 0 {
                            "Ninguna regla".to_string()
                        } else if dir_count == 1 {
                            "1 carpeta activa".to_string()
                        } else {
                            format!("{} carpetas activas", dir_count)
                        },
                        if dir_count > 0 {
                            theme::ACCENT_BLUE
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    )),
            )
            // STEP 1: SSH Key Card
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(theme::color(theme::BG_CARD))
                    .border_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(self.section_header(
                        "1",
                        "Llave SSH y Autenticación",
                        "Copia la llave pública y agrégala en Settings → SSH Keys de tu proveedor para hacer push/pull sin contraseña.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_MUTED))
                                    .child(format!("Archivo: {}", profile.ssh_key_path.display())),
                            )
                            .when_some(fingerprint, |el, fp| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme::color(theme::TEXT_SECONDARY))
                                        .child(format!("Fingerprint: {}", fp)),
                                )
                            })
                            .when_some(pub_key_preview, |el, preview| {
                                el.child(
                                    div()
                                        .mt(px(2.0))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(theme::color(theme::BG_INPUT))
                                        .border_1()
                                        .border_color(theme::color(theme::BORDER_SUBTLE))
                                        .text_size(px(11.0))
                                        .text_color(theme::color(theme::TEXT_SECONDARY))
                                        .child(preview),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(8.0))
                            .when(!has_key, |el| {
                                el.child(
                                    div()
                                        .id("btn-gen-key")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.generate_key_for(&pid_gen, cx);
                                        }))
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(theme::color(theme::ACCENT_EMERALD))
                                        .hover(|s| s.opacity(0.9))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::color(theme::BG_BASE))
                                        .child("+ Generar llave Ed25519"),
                                )
                            })
                            .when(has_key, |el| {
                                el.child(
                                    div()
                                        .id("btn-copy-pub")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.copy_pub_key(&pid_copy, cx);
                                        }))
                                        .px(px(12.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(theme::color(theme::ACCENT_EMERALD_DARK))
                                        .hover(|s| s.opacity(0.9))
                                        .border_1()
                                        .border_color(theme::color_alpha(
                                            theme::ACCENT_EMERALD,
                                            0.45,
                                        ))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::color(theme::ACCENT_EMERALD))
                                        .child("Copiar llave pública (.pub)"),
                                )
                                .child(
                                    div()
                                        .id("btn-test-ssh")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.test_ssh(&pid_test, cx);
                                        }))
                                        .px(px(11.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(theme::color(theme::BG_ELEVATED))
                                        .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                        .border_1()
                                        .border_color(theme::color(theme::BORDER_SUBTLE))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(theme::color(theme::TEXT_PRIMARY))
                                        .child("Probar conexión SSH"),
                                )
                                .child(
                                    div()
                                        .id("btn-add-agent")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.add_key_to_agent(&pid_agent, cx);
                                        }))
                                        .px(px(11.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(theme::color(theme::BG_ELEVATED))
                                        .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                        .border_1()
                                        .border_color(theme::color(theme::BORDER_SUBTLE))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(theme::color(theme::TEXT_SECONDARY))
                                        .child("Agregar a ssh-agent"),
                                )
                            }),
                    )
                    .when_some(self.ssh_test_output.clone(), |el, (output, ok)| {
                        el.child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(if ok {
                                    theme::color(theme::ACCENT_EMERALD_DARK)
                                } else {
                                    theme::color(theme::ACCENT_RED_DARK)
                                })
                                .text_size(px(11.0))
                                .text_color(if ok {
                                    theme::color(theme::ACCENT_EMERALD)
                                } else {
                                    theme::color(theme::ACCENT_RED)
                                })
                                .child(output),
                        )
                    }),
            )
            // STEP 2: How to clone / use
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(theme::color(theme::BG_CARD))
                    .border_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(self.section_header(
                        "2",
                        "Cómo clonar repositorios con esta cuenta",
                        "Puedes usarla automáticamente por carpeta (Paso 3) o desde cualquier lugar con su alias SSH.",
                    ))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(theme::color(theme::BG_INPUT))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::color(theme::ACCENT_EMERALD))
                                            .child("Opción A · URL normal"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(theme::color(theme::TEXT_MUTED))
                                            .truncate()
                                            .child(format!(
                                                "git clone git@{}:org/repo.git",
                                                profile.provider.hostname()
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(theme::color(theme::BG_INPUT))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(11.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme::color(theme::ACCENT_BLUE))
                                                    .truncate()
                                                    .child(format!(
                                                        "Opción B · {}",
                                                        profile.ssh_host_alias
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-copy-clone")
                                                    .flex_shrink_0()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.copy_text(
                                                            clone_cmd_copy.clone(),
                                                            "Comando git clone",
                                                            cx,
                                                        );
                                                    }))
                                                    .px(px(7.0))
                                                    .py(px(2.0))
                                                    .rounded(px(4.0))
                                                    .bg(theme::color(theme::BG_ELEVATED))
                                                    .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                                    .cursor_pointer()
                                                    .text_size(px(10.0))
                                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                                    .child("Copiar"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(theme::color(theme::TEXT_MUTED))
                                            .truncate()
                                            .child(clone_cmd),
                                    ),
                            ),
                    ),
            )
            // STEP 3: Directory Rules (includeIf)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(theme::color(theme::BG_CARD))
                    .border_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(self.section_header(
                        "3",
                        "Reglas automáticas por carpeta (includeIf)",
                        "Todo repositorio dentro de estas carpetas usará esta cuenta y su llave SSH automáticamente, sin importar cuál sea la global.",
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(div().flex_1().child(self.input_new_dir.clone()))
                            .child(
                                div()
                                    .id("btn-add-dir")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_directory_rule(&pid_dir, cx);
                                    }))
                                    .px(px(13.0))
                                    .h(px(34.0))
                                    .rounded(px(7.0))
                                    .bg(theme::color(theme::BG_ELEVATED))
                                    .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.0))
                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                    .child("+ Agregar"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .when(profile.directories.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme::color(theme::TEXT_MUTED))
                                        .child("Sin carpetas configuradas todavía. Ejemplo: ~/Projects/trabajo/"),
                                )
                            })
                            .children(profile.directories.iter().enumerate().map(|(idx, dir)| {
                                let dir_str = dir.clone();
                                let dir_rm = dir.clone();
                                let pid_rm = pid.clone();
                                div()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme::color(theme::BG_INPUT))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(theme::color(theme::ACCENT_BLUE))
                                                    .child("DIR"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                                    .child(dir_str),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rm-dir-{}", idx)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_directory_rule(&pid_rm, &dir_rm, cx);
                                            }))
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .hover(|s| s.bg(theme::color(theme::ACCENT_RED_DARK)))
                                            .cursor_pointer()
                                            .text_size(px(12.0))
                                            .text_color(theme::color(theme::TEXT_MUTED))
                                            .child("×"),
                                    )
                            })),
                    ),
            )
            // Footer actions
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .pt(px(2.0))
                    .pb(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-edit-profile")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.start_edit(&profile_for_edit, cx);
                                    }))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme::color(theme::BG_ELEVATED))
                                    .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(theme::color(theme::TEXT_PRIMARY))
                                    .child("Editar perfil"),
                            )
                            .child(
                                div()
                                    .id("btn-sync-now")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.persist_and_sync() {
                                            Ok(()) => this.set_ok(
                                                "Sincronizados ~/.ssh/config y ~/.gitconfig.",
                                                cx,
                                            ),
                                            Err(e) => this.set_err(e, cx),
                                        }
                                    }))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme::color(theme::BG_ELEVATED))
                                    .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                                    .border_1()
                                    .border_color(theme::color(theme::BORDER_SUBTLE))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                    .child("Sincronizar ahora"),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-delete-profile")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_profile(&pid_del, cx);
                            }))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(if confirm_delete {
                                theme::color(theme::ACCENT_RED)
                            } else {
                                theme::color(theme::ACCENT_RED_DARK)
                            })
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if confirm_delete {
                                theme::color(theme::TEXT_PRIMARY)
                            } else {
                                theme::color(theme::ACCENT_RED)
                            })
                            .child(if confirm_delete {
                                "Confirmar eliminar"
                            } else {
                                "Eliminar"
                            }),
                    ),
            )
    }

    fn render_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_create = self.mode == ViewMode::Create;
        let title = if is_create {
            "Nueva cuenta de Git"
        } else {
            "Editar cuenta de Git"
        };

        let providers = [
            (ProviderChoice::GitHub, "GitHub"),
            (ProviderChoice::GitLab, "GitLab"),
            (ProviderChoice::Bitbucket, "Bitbucket"),
            (ProviderChoice::Custom, "Custom"),
        ];

        div()
            .id("form-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .p(px(22.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::TEXT_PRIMARY))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::color(theme::TEXT_MUTED))
                            .child("Cada cuenta mantiene su propia identidad Git, alias SSH y llave aislada."),
                    ),
            )
            // Fields card
            .child(
                div()
                    .p(px(16.0))
                    .rounded(px(10.0))
                    .bg(theme::color(theme::BG_CARD))
                    .border_1()
                    .border_color(theme::color(theme::BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(11.0))
                    .child(self.field_row("Etiqueta del perfil", self.input_label.clone()))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(div().flex_1().child(self.field_row(
                                "Nombre (git user.name)",
                                self.input_git_name.clone(),
                            )))
                            .child(div().flex_1().child(self.field_row(
                                "Correo (git user.email)",
                                self.input_git_email.clone(),
                            ))),
                    )
                    // Provider pills
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                    .child("Proveedor"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .children(providers.into_iter().map(|(choice, label)| {
                                        let active = self.form_provider == choice;
                                        div()
                                            .id(SharedString::from(format!("prov-{}", label)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.form_provider = choice.clone();
                                                cx.notify();
                                            }))
                                            .px(px(11.0))
                                            .py(px(6.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .bg(if active {
                                                theme::color(theme::ACCENT_EMERALD_DARK)
                                            } else {
                                                theme::color(theme::BG_INPUT)
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                theme::color(theme::ACCENT_EMERALD)
                                            } else {
                                                theme::color(theme::BORDER_SUBTLE)
                                            })
                                            .text_size(px(12.0))
                                            .text_color(if active {
                                                theme::color(theme::ACCENT_EMERALD)
                                            } else {
                                                theme::color(theme::TEXT_SECONDARY)
                                            })
                                            .child(label)
                                    })),
                            ),
                    )
                    .when(self.form_provider == ProviderChoice::Custom, |el| {
                        el.child(self.field_row(
                            "Hostname personalizado",
                            self.input_custom_host.clone(),
                        ))
                    })
                    .child(self.field_row("Alias de Host SSH", self.input_ssh_alias.clone()))
                    // Color picker
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme::color(theme::TEXT_SECONDARY))
                                    .child("Color identificador:"),
                            )
                            .children(ACCENT_COLORS.iter().map(|hex| {
                                let hex_str = (*hex).to_string();
                                let hex_val =
                                    u32::from_str_radix(hex.trim_start_matches('#'), 16)
                                        .unwrap_or(0x10b981);
                                let selected = self.form_color == hex_str;
                                div()
                                    .id(SharedString::from(format!("color-{}", hex)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.form_color = hex_str.clone();
                                        cx.notify();
                                    }))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded_full()
                                    .bg(theme::color(hex_val))
                                    .cursor_pointer()
                                    .border_2()
                                    .border_color(if selected {
                                        theme::color(theme::TEXT_PRIMARY)
                                    } else {
                                        gpui::transparent_black()
                                    })
                            })),
                    )
                    // Toggles
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .when(is_create, |el| {
                                el.child(self.toggle_row(
                                    "toggle-gen-key",
                                    "Generar llave SSH Ed25519 automáticamente al guardar",
                                    self.form_auto_generate_key,
                                    cx.listener(|this, _, _, cx| {
                                        this.form_auto_generate_key = !this.form_auto_generate_key;
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(self.toggle_row(
                                "toggle-signing",
                                "Firmar commits automáticamente con esta llave SSH",
                                self.form_signing,
                                cx.listener(|this, _, _, cx| {
                                    this.form_signing = !this.form_signing;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            // Form buttons
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("btn-form-cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mode = ViewMode::Detail;
                                cx.notify();
                            }))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::BG_ELEVATED))
                            .hover(|s| s.bg(theme::color(theme::BG_HOVER)))
                            .border_1()
                            .border_color(theme::color(theme::BORDER_SUBTLE))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(theme::color(theme::TEXT_SECONDARY))
                            .child("Cancelar"),
                    )
                    .child(
                        div()
                            .id("btn-form-save")
                            .on_click(cx.listener(|this, _, _, cx| this.save_form(cx)))
                            .px(px(16.0))
                            .py(px(8.0))
                            .rounded(px(7.0))
                            .bg(theme::color(theme::ACCENT_EMERALD))
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color(theme::BG_BASE))
                            .child("Guardar cuenta"),
                    ),
            )
    }

    fn field_row(&self, label: &str, input: Entity<TextInput>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::color(theme::TEXT_SECONDARY))
                    .child(label.to_string()),
            )
            .child(input)
    }

    fn toggle_row(
        &self,
        id: &'static str,
        label: &str,
        checked: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .on_click(on_click)
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded(px(4.0))
                    .bg(if checked {
                        theme::color(theme::ACCENT_EMERALD)
                    } else {
                        theme::color(theme::BG_INPUT)
                    })
                    .border_1()
                    .border_color(if checked {
                        theme::color(theme::ACCENT_EMERALD)
                    } else {
                        theme::color(theme::BORDER_STRONG)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::color(theme::BG_BASE))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::color(theme::TEXT_SECONDARY))
                    .child(label.to_string()),
            )
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let global_text = match (&self.live_global_identity.0, &self.live_global_identity.1) {
            (Some(name), Some(email)) => format!("Git global: {} <{}>", name, email),
            (None, Some(email)) => format!("Git global: {}", email),
            _ => "Git global: sin configurar".to_string(),
        };

        div()
            .w_full()
            .h(px(30.0))
            .px(px(14.0))
            .bg(theme::color(theme::BG_SIDEBAR))
            .border_t_1()
            .border_color(theme::color(theme::BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(11.0))
            .child(match &self.status {
                Some(banner) => div()
                    .text_color(if banner.is_error {
                        theme::color(theme::ACCENT_RED)
                    } else {
                        theme::color(theme::ACCENT_EMERALD)
                    })
                    .child(banner.text.clone()),
                None => div()
                    .text_color(theme::color(theme::TEXT_MUTED))
                    .child("Listo · ~/.ssh/gardener/"),
            })
            .child(
                div()
                    .text_color(theme::color(theme::TEXT_MUTED))
                    .child(global_text),
            )
    }
}

impl Render for GardenerApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main_content = match &self.mode {
            ViewMode::Create | ViewMode::Edit(_) => self.render_form(cx).into_any_element(),
            ViewMode::ImportSsh => self.render_import_ssh(cx).into_any_element(),
            ViewMode::Detail => {
                if let Some(profile) = self
                    .selected_id
                    .as_deref()
                    .and_then(|id| self.store.find(id))
                    .cloned()
                {
                    self.render_detail(profile, cx).into_any_element()
                } else {
                    self.render_empty_state(cx).into_any_element()
                }
            }
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::color(theme::BG_BASE))
            .text_color(theme::color(theme::TEXT_PRIMARY))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(main_content),
            )
            .child(self.render_status_bar())
    }
}
