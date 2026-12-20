use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;

pub const APP_CSS: &str = r#"
.gamerun-pill {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    background-color: alpha(@window_fg_color, 0.10);
    color: alpha(@window_fg_color, 0.80);
}

.gamerun-pill-accent {
    background-color: alpha(@accent_bg_color, 0.24);
    color: @accent_color;
}

.gamerun-pill-success {
    background-color: alpha(@success_bg_color, 0.24);
    color: @success_color;
}

.gamerun-pill-warning {
    background-color: alpha(@warning_bg_color, 0.26);
    color: @warning_color;
}

.gamerun-pill-steam {
    background-color: alpha(#3584e4, 0.24);
    color: #78aeed;
}

.gamerun-pill-heroic {
    background-color: alpha(#e66100, 0.24);
    color: #ffbe6f;
}

.gamerun-pill-custom {
    background-color: alpha(#9141ac, 0.24);
    color: #dc8add;
}

.gamerun-cover {
    border-radius: 10px;
}

.gamerun-cover-fallback {
    border-radius: 10px;
    background-color: alpha(@window_fg_color, 0.08);
    color: alpha(@window_fg_color, 0.50);
}

.gamerun-hero-card {
    padding: 16px;
}

.gamerun-preview-bar {
    border-top: 1px solid @borders;
    background-color: @headerbar_bg_color;
}

.gamerun-preview-box {
    background-color: alpha(@window_fg_color, 0.06);
    border: 1px solid @borders;
    border-radius: 8px;
    padding: 8px 12px;
}

.gamerun-filter-btn {
    padding: 2px 8px;
    min-height: 26px;
    font-size: 12px;
}

.gamerun-sidebar-title {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.5px;
    color: alpha(@window_fg_color, 0.55);
}

row box.header > box.title {
    margin-right: 20px;
}

row box.header > box.suffixes {
    margin-left: 8px;
}

/* Clear card framing & row dividers (especially helpful on translucent GTK themes) */
list.boxed-list {
    border: 1px solid alpha(@window_fg_color, 0.10);
    background-color: alpha(@window_fg_color, 0.035);
    border-radius: 12px;
}

list.boxed-list > row:not(:first-child) {
    border-top: 1px solid alpha(@window_fg_color, 0.07);
}

/* Visually indent & frame nested rows inside expanded ExpanderRows */
row.expander list.nested {
    margin-left: 16px;
    margin-right: 8px;
    margin-top: 4px;
    margin-bottom: 10px;
    border-left: 2px solid alpha(@accent_color, 0.45);
    background-color: alpha(@window_fg_color, 0.03);
    border-radius: 0 8px 8px 0;
}

row.expander list.nested > row:not(:first-child) {
    border-top: 1px solid alpha(@window_fg_color, 0.06);
}
"#;

pub fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(APP_CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Escapes plain text for Pango markup used in Libadwaita row titles and subtitles.
pub fn esc(s: &str) -> glib::GString {
    glib::markup_escape_text(s)
}

/// Drop-in replacement for `adw::PreferencesPage` with a wider desktop clamp (`960px` instead of
/// Libadwaita's hardcoded `600px`) so rows with pills and action buttons have generous room.
pub struct WidePreferencesPage {
    scrolled: gtk::ScrolledWindow,
    content: gtk::Box,
}

impl WidePreferencesPage {
    pub fn new() -> Self {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
        content.set_margin_top(24);
        content.set_margin_bottom(24);
        content.set_margin_start(20);
        content.set_margin_end(20);

        let clamp = adw::Clamp::builder()
            .maximum_size(960)
            .tightening_threshold(720)
            .child(&content)
            .build();

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .child(&clamp)
            .build();

        Self { scrolled, content }
    }

    pub fn add(&self, group: &impl IsA<gtk::Widget>) {
        self.content.append(group);
    }

    pub fn upcast(self) -> gtk::Widget {
        self.scrolled.upcast()
    }
}

pub fn make_icon_label_button(icon_name: &str, label: &str) -> gtk::Button {
    let content = adw::ButtonContent::builder()
        .icon_name(icon_name)
        .label(label)
        .build();
    gtk::Button::builder().child(&content).build()
}

pub fn make_pill(text: &str, extra_class: Option<&str>) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("gamerun-pill");
    if let Some(cls) = extra_class {
        label.add_css_class(cls);
    }
    label.set_valign(gtk::Align::Center);
    label
}

/// Produces clean display labels for a choice option.
/// Uses just `choice.label` unless two choices share the same label, in which case `({id})` is appended.
pub fn choice_display_labels(choices: &[gamerun_core::ChoiceDef]) -> Vec<String> {
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for c in choices {
        *counts.entry(c.label.as_str()).or_insert(0) += 1;
    }
    choices
        .iter()
        .map(|c| {
            if counts.get(c.label.as_str()).copied().unwrap_or(0) > 1 {
                format!("{} ({})", c.label, c.id)
            } else {
                c.label.clone()
            }
        })
        .collect()
}

/// Creates a `SignalListItemFactory` for `adw::ComboRow::set_factory` (the selected value shown
/// on the row itself) whose label never ellipsizes to `"..."` when the row has a long subtitle.
pub fn make_combo_value_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, list_item| {
        if let Some(item) = list_item.downcast_ref::<gtk::ListItem>() {
            let lbl = gtk::Label::builder()
                .xalign(1.0)
                .ellipsize(gtk::pango::EllipsizeMode::None)
                .single_line_mode(true)
                .build();
            item.set_child(Some(&lbl));
        }
    });
    factory.connect_bind(|_, list_item| {
        if let Some(item) = list_item.downcast_ref::<gtk::ListItem>()
            && let Some(lbl) = item.child().and_downcast::<gtk::Label>()
            && let Some(so) = item.item().and_downcast::<gtk::StringObject>()
        {
            lbl.set_label(&so.string());
        }
    });
    factory
}

/// Creates a `SignalListItemFactory` for `adw::ComboRow::set_list_factory` (items inside the
/// dropdown popover) with clean left-aligned non-ellipsizing text.
pub fn make_combo_list_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, list_item| {
        if let Some(item) = list_item.downcast_ref::<gtk::ListItem>() {
            let lbl = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::None)
                .build();
            item.set_child(Some(&lbl));
        }
    });
    factory.connect_bind(|_, list_item| {
        if let Some(item) = list_item.downcast_ref::<gtk::ListItem>()
            && let Some(lbl) = item.child().and_downcast::<gtk::Label>()
            && let Some(so) = item.item().and_downcast::<gtk::StringObject>()
        {
            lbl.set_label(&so.string());
        }
    });
    factory
}

/// Configures an `adw::ComboRow` with non-ellipsizing selected value and clean 2-line wrapping.
pub fn build_clean_combo_row(
    title: &str,
    subtitle: Option<&str>,
    labels: &[String],
    selected: u32,
) -> adw::ComboRow {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let model = gtk::StringList::new(&refs);
    let value_factory = make_combo_value_factory();
    let list_factory = make_combo_list_factory();
    let row = adw::ComboRow::builder()
        .title(esc(title))
        .title_lines(2)
        .subtitle_lines(2)
        .model(&model)
        .factory(&value_factory)
        .list_factory(&list_factory)
        .selected(selected)
        .build();
    if let Some(sub) = subtitle.filter(|s| !s.is_empty()) {
        row.set_subtitle(&esc(sub));
    }
    row
}

pub fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.0} MiB", b / MIB)
    } else {
        format!("{bytes} B")
    }
}

fn is_binary_env_value(val: &str) -> bool {
    val == "1" || val == "0"
}

/// Builds an env var row: `adw::SwitchRow` when value is `"1"` or `"0"`,
/// or `adw::EntryRow` for arbitrary string values.
fn build_env_var_row(
    key: &str,
    val: &str,
    map_state: &Rc<RefCell<BTreeMap<String, String>>>,
    on_change: &Rc<dyn Fn(BTreeMap<String, String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) -> gtk::Widget {
    let remove_btn = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Remove variable")
        .css_classes(["flat"])
        .build();
    {
        let k_del = key.to_string();
        let m_del = map_state.clone();
        let cb_del = on_change.clone();
        let reb_del = on_rebuild.clone();
        remove_btn.connect_clicked(move |_| {
            let mut m = m_del.borrow_mut();
            m.remove(&k_del);
            let cloned = m.clone();
            drop(m);
            cb_del(cloned);
            let r = reb_del.clone();
            glib::idle_add_local_once(move || r());
        });
    }

    if is_binary_env_value(val) {
        let is_on = val == "1";
        let row = adw::SwitchRow::builder()
            .title(esc(key))
            .subtitle(if is_on { "1" } else { "0" })
            .active(is_on)
            .build();

        let edit_btn = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .valign(gtk::Align::Center)
            .tooltip_text("Edit as custom value")
            .css_classes(["flat"])
            .build();
        {
            let k_edit = key.to_string();
            let m_edit = map_state.clone();
            let cb_edit = on_change.clone();
            let reb_edit = on_rebuild.clone();
            edit_btn.connect_clicked(move |btn| {
                let cur_val = m_edit.borrow().get(&k_edit).cloned().unwrap_or_default();
                show_edit_env_value_dialog(btn, &k_edit, &cur_val, &m_edit, &cb_edit, &reb_edit);
            });
        }

        row.add_suffix(&edit_btn);
        row.add_suffix(&remove_btn);

        let k_sw = key.to_string();
        let m_sw = map_state.clone();
        let cb_sw = on_change.clone();
        row.connect_active_notify(move |sw| {
            let new_val = if sw.is_active() { "1" } else { "0" };
            sw.set_subtitle(new_val);
            let mut m = m_sw.borrow_mut();
            m.insert(k_sw.clone(), new_val.to_string());
            let cloned = m.clone();
            drop(m);
            cb_sw(cloned);
        });

        row.upcast()
    } else {
        let row = adw::EntryRow::builder().title(esc(key)).text(val).build();
        row.add_suffix(&remove_btn);

        let k_ed = key.to_string();
        let m_ed = map_state.clone();
        let cb_ed = on_change.clone();
        row.connect_changed(move |entry| {
            let mut m = m_ed.borrow_mut();
            m.insert(k_ed.clone(), entry.text().to_string());
            let cloned = m.clone();
            drop(m);
            cb_ed(cloned);
        });

        row.upcast()
    }
}

fn show_edit_env_value_dialog(
    parent: &impl IsA<gtk::Widget>,
    key: &str,
    current_val: &str,
    map_state: &Rc<RefCell<BTreeMap<String, String>>>,
    on_change: &Rc<dyn Fn(BTreeMap<String, String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(format!("Edit {key}"))
        .content_width(400)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let save_btn = gtk::Button::builder()
        .label("Save")
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&save_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description(
            "Values of `1` or `0` are displayed as toggles; any other value is shown as text.",
        )
        .build();
    let val_row = adw::EntryRow::builder()
        .title(esc(key))
        .text(current_val)
        .build();
    group.add(&val_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let apply: Rc<dyn Fn()> = {
        let k = key.to_string();
        let vr = val_row.clone();
        let ms = map_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let mut m = ms.borrow_mut();
            m.insert(k.clone(), vr.text().to_string());
            let cloned = m.clone();
            drop(m);
            cb(cloned);
            ds.close();
            let r = reb.clone();
            glib::idle_add_local_once(move || r());
        })
    };
    let a1 = apply.clone();
    save_btn.connect_clicked(move |_| a1());
    let a2 = apply.clone();
    val_row.connect_entry_activated(move |_| a2());

    dialog.present(Some(parent));
}

fn show_add_env_var_dialog(
    parent: &impl IsA<gtk::Widget>,
    map_state: &Rc<RefCell<BTreeMap<String, String>>>,
    on_change: &Rc<dyn Fn(BTreeMap<String, String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title("Add Environment Variable")
        .content_width(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let add_btn = gtk::Button::builder()
        .label("Add")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();

    let key_row = adw::EntryRow::builder().title("Variable Name").build();

    let mode_model = gtk::StringList::new(&["Switch (1 / 0)", "Custom Value"]);
    let mode_row = adw::ComboRow::builder()
        .title("Value Type")
        .model(&mode_model)
        .selected(0)
        .build();

    let switch_row = adw::SwitchRow::builder()
        .title("Enabled")
        .subtitle("1")
        .active(true)
        .build();
    switch_row.connect_active_notify(|sw| {
        sw.set_subtitle(if sw.is_active() { "1" } else { "0" });
    });

    let val_row = adw::EntryRow::builder()
        .title("Value")
        .visible(false)
        .build();

    {
        let sw = switch_row.clone();
        let vr = val_row.clone();
        mode_row.connect_selected_notify(move |combo| {
            let is_switch = combo.selected() == 0;
            sw.set_visible(is_switch);
            vr.set_visible(!is_switch);
        });
    }

    {
        let ab = add_btn.clone();
        key_row.connect_changed(move |e| ab.set_sensitive(!e.text().trim().is_empty()));
    }

    group.add(&key_row);
    group.add(&mode_row);
    group.add(&switch_row);
    group.add(&val_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let do_add: Rc<dyn Fn()> = {
        let kr = key_row.clone();
        let mr = mode_row.clone();
        let sw = switch_row.clone();
        let vr = val_row.clone();
        let ms = map_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let k = kr.text().trim().to_string();
            if k.is_empty() {
                return;
            }
            let v = if mr.selected() == 0 {
                if sw.is_active() {
                    "1".to_string()
                } else {
                    "0".to_string()
                }
            } else {
                vr.text().to_string()
            };
            let mut m = ms.borrow_mut();
            m.insert(k, v);
            let cloned = m.clone();
            drop(m);
            cb(cloned);
            ds.close();
            let r = reb.clone();
            glib::idle_add_local_once(move || r());
        })
    };

    let a1 = do_add.clone();
    add_btn.connect_clicked(move |_| a1());
    let a2 = do_add.clone();
    val_row.connect_entry_activated(move |_| a2());

    dialog.present(Some(parent));
}

/// Builds a reusable `adw::PreferencesGroup` for editing a `BTreeMap<String, String>` env map.
/// Only configured variables are shown in the list; "+ Add Variable" in the header opens a dialog.
pub fn build_env_map_group(
    title: &str,
    description: Option<&str>,
    initial_map: &BTreeMap<String, String>,
    on_change: Rc<dyn Fn(BTreeMap<String, String>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(esc(title)).build();
    if let Some(desc) = description {
        group.set_description(Some(&esc(desc)));
    }

    let map_state = Rc::new(RefCell::new(initial_map.clone()));

    let add_btn = make_icon_label_button("list-add-symbolic", "Add Variable");
    add_btn.add_css_class("flat");
    add_btn.set_valign(gtk::Align::Center);
    {
        let ms = map_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        add_btn.connect_clicked(move |btn| {
            show_add_env_var_dialog(btn, &ms, &cb, &reb);
        });
    }
    group.set_header_suffix(Some(&add_btn));

    if initial_map.is_empty() {
        let empty_row = adw::ActionRow::builder()
            .title("No environment variables set")
            .subtitle("Click \"Add Variable\" above to add one.")
            .build();
        empty_row.set_sensitive(false);
        group.add(&empty_row);
    } else {
        for (k, v) in initial_map {
            let row = build_env_var_row(k, v, &map_state, &on_change, &on_rebuild);
            group.add(&row);
        }
    }

    group
}

/// Builds a reusable `adw::ExpanderRow` for editing a `BTreeMap<String, String>` env map.
/// Only configured variables appear inside; a `+` button in the header opens the Add Variable dialog.
pub fn build_env_map_expander(
    title: &str,
    subtitle: &str,
    initial_map: &BTreeMap<String, String>,
    on_change: Rc<dyn Fn(BTreeMap<String, String>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::ExpanderRow {
    let count = initial_map.len();
    let full_sub = if count == 0 {
        subtitle.to_string()
    } else {
        format!("{subtitle} ({count} configured)")
    };
    let expander = adw::ExpanderRow::builder()
        .title(esc(title))
        .subtitle(esc(&full_sub))
        .expanded(count > 0)
        .build();

    let map_state = Rc::new(RefCell::new(initial_map.clone()));

    let add_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add environment variable")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    {
        let ms = map_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        add_btn.connect_clicked(move |btn| {
            show_add_env_var_dialog(btn, &ms, &cb, &reb);
        });
    }
    expander.add_suffix(&add_btn);

    if initial_map.is_empty() {
        let empty_row = adw::ActionRow::builder()
            .title("No variables added")
            .subtitle("Click + to add an environment variable.")
            .build();
        empty_row.set_sensitive(false);
        expander.add_row(&empty_row);
    } else {
        for (k, v) in initial_map {
            let row = build_env_var_row(k, v, &map_state, &on_change, &on_rebuild);
            expander.add_row(&row);
        }
    }

    expander
}

/// Builds a reusable `adw::PreferencesGroup` for editing a list of shell hook commands (`sh -c`).
/// Only configured commands appear inside; "+ Add Command" in the header opens a clean Add Command dialog.
pub fn build_command_list_group(
    title: &str,
    description: Option<&str>,
    placeholder: &str,
    initial_commands: &[String],
    on_change: Rc<dyn Fn(Vec<String>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(esc(title)).build();
    if let Some(desc) = description {
        group.set_description(Some(&esc(desc)));
    }

    let vec_state = Rc::new(RefCell::new(initial_commands.to_vec()));

    let add_btn = make_icon_label_button("list-add-symbolic", "Add Command");
    add_btn.add_css_class("flat");
    add_btn.set_valign(gtk::Align::Center);
    {
        let t_title = title.to_string();
        let t_ph = placeholder.to_string();
        let vs = vec_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        add_btn.connect_clicked(move |btn| {
            show_add_command_dialog(btn, &t_title, &t_ph, &vs, &cb, &reb);
        });
    }
    group.set_header_suffix(Some(&add_btn));

    let count = initial_commands.len();
    if count == 0 {
        let empty_row = adw::ActionRow::builder()
            .title("No commands added")
            .subtitle("Click \"Add Command\" above to add a shell command.")
            .build();
        empty_row.set_sensitive(false);
        group.add(&empty_row);
    } else {
        for (idx, cmd) in initial_commands.iter().enumerate() {
            let row = build_command_entry_row(idx, count, cmd, &vec_state, &on_change, &on_rebuild);
            group.add(&row);
        }
    }

    group
}

fn build_command_entry_row(
    idx: usize,
    count: usize,
    cmd: &str,
    vec_state: &Rc<RefCell<Vec<String>>>,
    on_change: &Rc<dyn Fn(Vec<String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) -> adw::EntryRow {
    let row = adw::EntryRow::builder()
        .title(format!("Command #{}", idx + 1))
        .text(cmd)
        .build();

    if idx > 0 {
        let up_btn = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .valign(gtk::Align::Center)
            .tooltip_text("Move earlier")
            .css_classes(["flat"])
            .build();
        let v_up = vec_state.clone();
        let cb_up = on_change.clone();
        let reb_up = on_rebuild.clone();
        up_btn.connect_clicked(move |_| {
            let mut v = v_up.borrow_mut();
            if idx < v.len() && idx > 0 {
                v.swap(idx - 1, idx);
                let cloned = v.clone();
                drop(v);
                cb_up(cloned);
                let r = reb_up.clone();
                glib::idle_add_local_once(move || r());
            }
        });
        row.add_suffix(&up_btn);
    }

    if idx + 1 < count {
        let down_btn = gtk::Button::builder()
            .icon_name("go-down-symbolic")
            .valign(gtk::Align::Center)
            .tooltip_text("Move later")
            .css_classes(["flat"])
            .build();
        let v_dn = vec_state.clone();
        let cb_dn = on_change.clone();
        let reb_dn = on_rebuild.clone();
        down_btn.connect_clicked(move |_| {
            let mut v = v_dn.borrow_mut();
            if idx + 1 < v.len() {
                v.swap(idx, idx + 1);
                let cloned = v.clone();
                drop(v);
                cb_dn(cloned);
                let r = reb_dn.clone();
                glib::idle_add_local_once(move || r());
            }
        });
        row.add_suffix(&down_btn);
    }

    let del_btn = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Remove command")
        .css_classes(["flat"])
        .build();
    let v_del = vec_state.clone();
    let cb_del = on_change.clone();
    let reb_del = on_rebuild.clone();
    del_btn.connect_clicked(move |_| {
        let mut v = v_del.borrow_mut();
        if idx < v.len() {
            v.remove(idx);
            let cloned = v.clone();
            drop(v);
            cb_del(cloned);
            let r = reb_del.clone();
            glib::idle_add_local_once(move || r());
        }
    });
    row.add_suffix(&del_btn);

    let v_edit = vec_state.clone();
    let cb_edit = on_change.clone();
    row.connect_changed(move |entry| {
        let mut v = v_edit.borrow_mut();
        if idx < v.len() {
            v[idx] = entry.text().to_string();
            let cloned = v.clone();
            drop(v);
            cb_edit(cloned);
        }
    });

    row
}

/// Builds a reusable `adw::ExpanderRow` for editing a list of shell hook commands (`sh -c`).
/// Only configured commands appear inside; a `+` button in the header opens a clean Add Command dialog.
pub fn build_command_list_expander(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    initial_commands: &[String],
    on_change: Rc<dyn Fn(Vec<String>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::ExpanderRow {
    let count = initial_commands.len();
    let full_sub = if count == 0 {
        subtitle.to_string()
    } else if count == 1 {
        format!("{subtitle} (1 command)")
    } else {
        format!("{subtitle} ({count} commands)")
    };
    let expander = adw::ExpanderRow::builder()
        .title(esc(title))
        .subtitle(esc(&full_sub))
        .expanded(count > 0)
        .build();

    let vec_state = Rc::new(RefCell::new(initial_commands.to_vec()));

    let add_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add shell command")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    {
        let t_title = title.to_string();
        let t_ph = placeholder.to_string();
        let vs = vec_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        add_btn.connect_clicked(move |btn| {
            show_add_command_dialog(btn, &t_title, &t_ph, &vs, &cb, &reb);
        });
    }
    expander.add_suffix(&add_btn);

    if initial_commands.is_empty() {
        let empty_row = adw::ActionRow::builder()
            .title("No commands added")
            .subtitle("Click + to add a shell command.")
            .build();
        empty_row.set_sensitive(false);
        expander.add_row(&empty_row);
    } else {
        for (idx, cmd) in initial_commands.iter().enumerate() {
            let row = build_command_entry_row(idx, count, cmd, &vec_state, &on_change, &on_rebuild);
            expander.add_row(&row);
        }
    }

    expander
}

fn show_add_command_dialog(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    placeholder: &str,
    vec_state: &Rc<RefCell<Vec<String>>>,
    on_change: &Rc<dyn Fn(Vec<String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(format!("Add Command — {title}"))
        .content_width(500)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let add_btn = gtk::Button::builder()
        .label("Add")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description(esc(&format!(
            "Executed via `sh -c`. Supports {{home}}, {{session}}, {{game}}.\nExample: {placeholder}"
        )))
        .build();
    let cmd_row = adw::EntryRow::builder().title("Shell Command").build();
    {
        let ab = add_btn.clone();
        cmd_row.connect_changed(move |e| ab.set_sensitive(!e.text().trim().is_empty()));
    }
    group.add(&cmd_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let do_add: Rc<dyn Fn()> = {
        let cr = cmd_row.clone();
        let vs = vec_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let t = cr.text().trim().to_string();
            if t.is_empty() {
                return;
            }
            let mut v = vs.borrow_mut();
            v.push(t);
            let cloned = v.clone();
            drop(v);
            cb(cloned);
            ds.close();
            let r = reb.clone();
            glib::idle_add_local_once(move || r());
        })
    };
    let a1 = do_add.clone();
    add_btn.connect_clicked(move |_| a1());
    let a2 = do_add.clone();
    cmd_row.connect_entry_activated(move |_| a2());

    dialog.present(Some(parent));
}

fn show_add_token_dialog(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    placeholder: &str,
    vec_state: &Rc<RefCell<Vec<String>>>,
    on_change: &Rc<dyn Fn(Vec<String>)>,
    on_rebuild: &Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(format!("Add Token — {title}"))
        .content_width(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel_btn = gtk::Button::with_label("Cancel");
    let add_btn = gtk::Button::builder()
        .label("Add")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&add_btn);
    toolbar.add_top_bar(&header);

    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description(esc(&format!("Example: {placeholder}")))
        .build();
    let tok_row = adw::EntryRow::builder().title("Token").build();
    {
        let ab = add_btn.clone();
        tok_row.connect_changed(move |e| ab.set_sensitive(!e.text().is_empty()));
    }
    group.add(&tok_row);
    page.add(&group);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));

    let dc = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dc.close();
    });

    let do_add: Rc<dyn Fn()> = {
        let tr = tok_row.clone();
        let vs = vec_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        let ds = dialog.clone();
        Rc::new(move || {
            let t = tr.text().to_string();
            if t.is_empty() {
                return;
            }
            let mut v = vs.borrow_mut();
            v.push(t);
            let cloned = v.clone();
            drop(v);
            cb(cloned);
            ds.close();
            let r = reb.clone();
            glib::idle_add_local_once(move || r());
        })
    };
    let a1 = do_add.clone();
    add_btn.connect_clicked(move |_| a1());
    let a2 = do_add.clone();
    tok_row.connect_entry_activated(move |_| a2());

    dialog.present(Some(parent));
}

/// Builds a reusable `adw::ExpanderRow` for editing a `Vec<String>` list of command tokens.
/// Only configured tokens appear inside; a `+` button in the header opens the Add Token dialog.
pub fn build_token_list_expander(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    initial_tokens: &[String],
    on_change: Rc<dyn Fn(Vec<String>)>,
    on_rebuild: Rc<dyn Fn()>,
) -> adw::ExpanderRow {
    let count = initial_tokens.len();
    let full_sub = if count == 0 {
        subtitle.to_string()
    } else {
        format!("{subtitle} ({count} tokens)")
    };
    let expander = adw::ExpanderRow::builder()
        .title(esc(title))
        .subtitle(esc(&full_sub))
        .expanded(count > 0)
        .build();

    let vec_state = Rc::new(RefCell::new(initial_tokens.to_vec()));

    let add_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add token")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    {
        let t_title = title.to_string();
        let t_ph = placeholder.to_string();
        let vs = vec_state.clone();
        let cb = on_change.clone();
        let reb = on_rebuild.clone();
        add_btn.connect_clicked(move |btn| {
            show_add_token_dialog(btn, &t_title, &t_ph, &vs, &cb, &reb);
        });
    }
    expander.add_suffix(&add_btn);

    if initial_tokens.is_empty() {
        let empty_row = adw::ActionRow::builder()
            .title("No tokens added")
            .subtitle("Click + to add a command token.")
            .build();
        empty_row.set_sensitive(false);
        expander.add_row(&empty_row);
    } else {
        for (idx, tok) in initial_tokens.iter().enumerate() {
            let row = adw::EntryRow::builder()
                .title(format!("Token #{}", idx + 1))
                .text(tok)
                .build();

            if idx > 0 {
                let up_btn = gtk::Button::builder()
                    .icon_name("go-up-symbolic")
                    .valign(gtk::Align::Center)
                    .tooltip_text("Move up")
                    .css_classes(["flat"])
                    .build();
                let v_up = vec_state.clone();
                let cb_up = on_change.clone();
                let reb_up = on_rebuild.clone();
                up_btn.connect_clicked(move |_| {
                    let mut v = v_up.borrow_mut();
                    if idx < v.len() && idx > 0 {
                        v.swap(idx - 1, idx);
                        let cloned = v.clone();
                        drop(v);
                        cb_up(cloned);
                        let r = reb_up.clone();
                        glib::idle_add_local_once(move || r());
                    }
                });
                row.add_suffix(&up_btn);
            }

            if idx + 1 < count {
                let down_btn = gtk::Button::builder()
                    .icon_name("go-down-symbolic")
                    .valign(gtk::Align::Center)
                    .tooltip_text("Move down")
                    .css_classes(["flat"])
                    .build();
                let v_dn = vec_state.clone();
                let cb_dn = on_change.clone();
                let reb_dn = on_rebuild.clone();
                down_btn.connect_clicked(move |_| {
                    let mut v = v_dn.borrow_mut();
                    if idx + 1 < v.len() {
                        v.swap(idx, idx + 1);
                        let cloned = v.clone();
                        drop(v);
                        cb_dn(cloned);
                        let r = reb_dn.clone();
                        glib::idle_add_local_once(move || r());
                    }
                });
                row.add_suffix(&down_btn);
            }

            let del_btn = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .valign(gtk::Align::Center)
                .tooltip_text("Remove token")
                .css_classes(["flat"])
                .build();
            let v_del = vec_state.clone();
            let cb_del = on_change.clone();
            let reb_del = on_rebuild.clone();
            del_btn.connect_clicked(move |_| {
                let mut v = v_del.borrow_mut();
                if idx < v.len() {
                    v.remove(idx);
                    let cloned = v.clone();
                    drop(v);
                    cb_del(cloned);
                    let r = reb_del.clone();
                    glib::idle_add_local_once(move || r());
                }
            });
            row.add_suffix(&del_btn);

            let v_edit = vec_state.clone();
            let cb_edit = on_change.clone();
            row.connect_changed(move |entry| {
                let mut v = v_edit.borrow_mut();
                if idx < v.len() {
                    v[idx] = entry.text().to_string();
                    let cloned = v.clone();
                    drop(v);
                    cb_edit(cloned);
                }
            });

            expander.add_row(&row);
        }
    }

    expander
}
