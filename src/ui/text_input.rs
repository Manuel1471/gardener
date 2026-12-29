use crate::ui::theme;
use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Window, div, prelude::*, px,
};

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum TextInputEvent {
    Changed(String),
    Submitted(String),
}

pub struct TextInput {
    pub value: String,
    pub placeholder: String,
    pub focus_handle: FocusHandle,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(placeholder: impl Into<String>, cx: &mut Context<Self>) -> Self {
        Self {
            value: String::new(),
            placeholder: placeholder.into(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        // Paste (Cmd+V on macOS, Ctrl+V on Linux/Windows)
        if (mods.platform || mods.control) && key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard() {
                if let Some(text) = item.text() {
                    let clean = text.replace(['\r', '\n'], "");
                    self.value.push_str(&clean);
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                    cx.notify();
                }
            }
            return;
        }

        // Select/clear all shortcut (Cmd+Backspace or Ctrl+U)
        if (mods.platform && key == "backspace")
            || (mods.control && key.eq_ignore_ascii_case("u"))
        {
            self.value.clear();
            cx.emit(TextInputEvent::Changed(self.value.clone()));
            cx.notify();
            return;
        }

        match key {
            "backspace" => {
                self.value.pop();
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
            }
            "enter" => {
                cx.emit(TextInputEvent::Submitted(self.value.clone()));
            }
            "space" => {
                self.value.push(' ');
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
            }
            _ => {
                if !mods.platform && !mods.control {
                    if let Some(ref kc) = event.keystroke.key_char {
                        if !kc.chars().any(|c| c.is_control()) {
                            self.value.push_str(kc);
                            cx.emit(TextInputEvent::Changed(self.value.clone()));
                            cx.notify();
                        }
                    } else if key.chars().count() == 1 {
                        self.value.push_str(key);
                        cx.emit(TextInputEvent::Changed(self.value.clone()));
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let is_empty = self.value.is_empty();
        let display_text = if is_empty {
            self.placeholder.clone()
        } else {
            self.value.clone()
        };

        let border_color = if is_focused {
            theme::color(theme::ACCENT_EMERALD)
        } else {
            theme::color(theme::BORDER_SUBTLE)
        };

        let text_color = if is_empty {
            theme::color(theme::TEXT_MUTED)
        } else {
            theme::color(theme::TEXT_PRIMARY)
        };

        div()
            .id(("text-input", cx.entity_id().as_u64()))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _event, window, _cx| {
                    this.focus_handle.focus(window);
                }),
            )
            .w_full()
            .h(px(34.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .bg(theme::color(theme::BG_INPUT))
            .border_1()
            .border_color(border_color)
            .rounded(px(7.0))
            .text_size(px(13.0))
            .text_color(text_color)
            .cursor_text()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(1.0))
                    .child(display_text)
                    .when(is_focused, |this| {
                        this.child(
                            div()
                                .w(px(1.5))
                                .h(px(14.0))
                                .bg(theme::color(theme::ACCENT_EMERALD)),
                        )
                    }),
            )
    }
}
