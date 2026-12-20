use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;

use crate::state::{ActiveView, AppController};
use crate::style::{make_icon_label_button, make_pill};

pub struct PreviewWidgets {
    pub container: gtk::Box,
    pub session_box: gtk::Box,
    pub scope_pill: gtk::Label,
    pub current_hint: gtk::Label,
    pub current_cmd_label: gtk::Label,
    pub env_label: gtk::Label,
    pub cmd_label: gtk::Label,
    pub copy_bar_btn: gtk::Button,
    pub copy_current_btn: gtk::Button,
    pub copy_full_btn: gtk::Button,
}

pub fn create_preview_bar() -> PreviewWidgets {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    container.add_css_class("gamerun-preview-bar");

    // Top toggle & controls strip
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.set_margin_top(6);
    bar.set_margin_bottom(6);
    bar.set_margin_start(12);
    bar.set_margin_end(12);

    let toggle_btn = gtk::ToggleButton::builder()
        .active(false)
        .css_classes(["flat"])
        .build();
    let toggle_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let chevron = gtk::Image::from_icon_name("pan-up-symbolic");
    let title = gtk::Label::builder()
        .label("Live Command Preview")
        .css_classes(["heading"])
        .build();
    toggle_box.append(&chevron);
    toggle_box.append(&title);
    toggle_btn.set_child(Some(&toggle_box));

    let scope_pill = make_pill("Global Defaults", None);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let session_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    session_box.add_css_class("linked");

    let copy_bar_btn = make_icon_label_button("edit-copy-symbolic", "Copy");
    copy_bar_btn.add_css_class("flat");
    copy_bar_btn.set_tooltip_text(Some("Copy current gamerun launch command"));

    bar.append(&toggle_btn);
    bar.append(&scope_pill);
    bar.append(&spacer);
    bar.append(&session_box);
    bar.append(&copy_bar_btn);
    container.append(&bar);

    // Collapsible preview body with 2 sections: Current & Full
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_margin_bottom(12);

    // Section 1: Current
    let current_section = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let current_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let current_title = gtk::Label::builder()
        .label("Current")
        .xalign(0.0)
        .css_classes(["heading"])
        .build();
    let current_hint = gtk::Label::builder()
        .label("Generic command")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["caption", "dim-label"])
        .build();
    let copy_current_btn = make_icon_label_button("edit-copy-symbolic", "Copy");
    copy_current_btn.add_css_class("flat");
    copy_current_btn.add_css_class("gamerun-filter-btn");
    copy_current_btn.set_tooltip_text(Some("Copy Current command"));
    current_hdr.append(&current_title);
    current_hdr.append(&current_hint);
    current_hdr.append(&copy_current_btn);

    let current_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    current_box.add_css_class("gamerun-preview-box");
    let current_cmd_label = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    current_box.append(&current_cmd_label);

    current_section.append(&current_hdr);
    current_section.append(&current_box);
    body.append(&current_section);

    // Section 2: Full
    let full_section = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let full_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let full_title = gtk::Label::builder()
        .label("Full")
        .xalign(0.0)
        .css_classes(["heading"])
        .build();
    let full_hint = gtk::Label::builder()
        .label("Unwrapped command")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["caption", "dim-label"])
        .build();
    let copy_full_btn = make_icon_label_button("edit-copy-symbolic", "Copy");
    copy_full_btn.add_css_class("flat");
    copy_full_btn.add_css_class("gamerun-filter-btn");
    copy_full_btn.set_tooltip_text(Some("Copy Full unwrapped command"));
    full_hdr.append(&full_title);
    full_hdr.append(&full_hint);
    full_hdr.append(&copy_full_btn);

    let env_label = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(["caption", "dim-label", "monospace"])
        .build();

    let cmd_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    cmd_box.add_css_class("gamerun-preview-box");
    let cmd_label = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    cmd_box.append(&cmd_label);

    full_section.append(&full_hdr);
    full_section.append(&env_label);
    full_section.append(&cmd_box);
    body.append(&full_section);

    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .reveal_child(false)
        .child(&body)
        .build();
    container.append(&revealer);

    let rev_clone = revealer.clone();
    let chev_clone = chevron.clone();
    toggle_btn.connect_toggled(move |btn| {
        let open = btn.is_active();
        rev_clone.set_reveal_child(open);
        chev_clone.set_icon_name(Some(if open {
            "pan-down-symbolic"
        } else {
            "pan-up-symbolic"
        }));
    });

    PreviewWidgets {
        container,
        session_box,
        scope_pill,
        current_hint,
        current_cmd_label,
        env_label,
        cmd_label,
        copy_bar_btn,
        copy_current_btn,
        copy_full_btn,
    }
}

pub fn wire_preview_signals(ctrl: &Rc<AppController>, w: &PreviewWidgets) {
    {
        let c = ctrl.clone();
        w.copy_bar_btn.connect_clicked(move |_| {
            let (cmd, _) = c.state.borrow().current_invocation_command();
            c.copy_to_clipboard(&cmd, "Copied current launch command");
        });
    }
    {
        let c = ctrl.clone();
        w.copy_current_btn.connect_clicked(move |_| {
            let (cmd, _) = c.state.borrow().current_invocation_command();
            c.copy_to_clipboard(&cmd, "Copied current launch command");
        });
    }
    {
        let c = ctrl.clone();
        w.copy_full_btn.connect_clicked(move |_| {
            let cmd = c
                .state
                .borrow()
                .compute_live_preview()
                .format_shell_preview();
            c.copy_to_clipboard(&cmd, "Copied full unwrapped command");
        });
    }
}

pub fn refresh_preview(ctrl: &Rc<AppController>) {
    let (resolved, sessions, current_session, scope_text, current_cmd, current_hint) = {
        let st = ctrl.state.borrow();
        let scope = match &st.active_view {
            ActiveView::Game(k) => format!("Game: {k}"),
            ActiveView::Presets => match &st.selected_preset_id {
                Some(pid) => format!("Preset: {pid}"),
                None => "Global Defaults".to_string(),
            },
            _ => "Global Defaults".to_string(),
        };
        let (cur_cmd, cur_hint) = st.current_invocation_command();
        (
            st.compute_live_preview(),
            st.available_preview_sessions(),
            st.preview_session.clone(),
            scope,
            cur_cmd,
            cur_hint,
        )
    };

    ctrl.preview_scope_pill.set_label(&scope_text);
    ctrl.preview_current_hint.set_label(current_hint);
    ctrl.preview_current_cmd_label.set_label(&current_cmd);

    // Rebuild segmented session buttons
    let sess_box = &ctrl.preview_session_box;
    while let Some(child) = sess_box.first_child() {
        sess_box.remove(&child);
    }

    let mut first_btn: Option<gtk::ToggleButton> = None;
    for sess in sessions {
        let pretty = match sess.as_str() {
            "hyprland" => "Hyprland".to_string(),
            "steamos" => "SteamOS".to_string(),
            other => other.to_string(),
        };
        let btn = gtk::ToggleButton::builder()
            .label(&pretty)
            .active(sess == current_session)
            .css_classes(["gamerun-filter-btn"])
            .build();
        if let Some(first) = &first_btn {
            btn.set_group(Some(first));
        } else {
            first_btn = Some(btn.clone());
        }
        let c = ctrl.clone();
        let sess_name = sess.clone();
        btn.connect_toggled(move |b| {
            if b.is_active() {
                let changed = c.state.borrow().preview_session != sess_name;
                if changed {
                    c.state.borrow_mut().preview_session = sess_name.clone();
                    let is_game = matches!(c.state.borrow().active_view, ActiveView::Game(_));
                    if is_game {
                        let c2 = c.clone();
                        gtk::glib::idle_add_local_once(move || c2.rebuild_current_view());
                    } else {
                        refresh_preview(&c);
                    }
                }
            }
        });
        sess_box.append(&btn);
    }

    // Env summary line
    if resolved.merged_env.is_empty() {
        ctrl.preview_env_label.set_label("Env: (none)");
    } else {
        let mode = if resolved.uses_env_wrapper {
            "via /usr/bin/env boundary"
        } else {
            "process env"
        };
        let pairs: Vec<String> = resolved
            .merged_env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        ctrl.preview_env_label
            .set_label(&format!("Env ({mode}): {}", pairs.join("  ")));
    }

    ctrl.preview_cmd_label
        .set_label(&resolved.format_shell_preview());
}
