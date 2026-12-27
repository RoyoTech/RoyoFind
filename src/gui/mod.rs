//! GUI mínima de RoyoFind (egui/eframe) conforme a docs/UI.md.

pub mod state;

use std::io::Write;

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Modifiers, RichText, Sense, Stroke, Vec2,
};

use crate::config::{Config, Paths};
use crate::index::store::{self, SharedSnapshot};
use crate::platform::{self, ConsoleWriter};
use crate::query::Query;
use crate::search::{self, Resultado};
use crate::shell::{self, OpenKind, OpenPlan};
use crate::watch::{self, Fase, WatchHandle, WatchMsg};
use state::{SortMode, Tab, WindowRect};

const BG: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xF6);
const WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const PRIMARY: Color32 = Color32::from_rgb(0x1F, 0x23, 0x28);
const SECONDARY: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
const BORDER: Color32 = Color32::from_rgb(0xDD, 0xE1, 0xE6);
const ACCENT: Color32 = Color32::from_rgb(0x0F, 0x6C, 0xBD);
const ACCENT_DARK: Color32 = Color32::from_rgb(0x00, 0x5F, 0xB8);
const SEL_BG: Color32 = Color32::from_rgb(0xE8, 0xF1, 0xFB);
const HILITE_BG: Color32 = Color32::from_rgb(0xCF, 0xE3, 0xF9);
const GREEN: Color32 = Color32::from_rgb(0x10, 0x7C, 0x41);
const RED: Color32 = Color32::from_rgb(0xC0, 0x39, 0x2B);
const YELLOW: Color32 = Color32::from_rgb(0xD9, 0xA4, 0x06);
const GRAY_ICON: Color32 = Color32::from_rgb(0x9A, 0xA1, 0xAA);

const ROW_H: f32 = 68.0;
const ACTION_W: f32 = 136.0;
const DATE_W: f32 = 94.0;
const SIZE_W: f32 = 88.0;

enum SearchMsg {
    Done {
        seq: u64,
        generation: u64,
        total: u64,
        resultados: Vec<Resultado>,
        error: Option<String>,
    },
}

#[derive(Clone)]
struct PendingOpen {
    plan: OpenPlan,
}

pub struct RoyoApp {
    paths: Paths,
    config: Config,
    scope_label: String,
    scope_roots: Vec<String>,
    scope_root: Option<String>,
    shared: SharedSnapshot,
    hay_indice: bool,
    fase: Fase,
    preparando: bool,
    progreso: u64,
    error: Option<String>,
    worker: Option<WatchHandle>,
    stop: Arc<AtomicBool>,
    // búsqueda
    query: String,
    tab: Tab,
    sort: SortMode,
    results: Vec<Resultado>,
    total: u64,
    limit: usize,
    selected: usize,
    searched_text: String,
    searched_generation: u64,
    dirty_since: Option<Instant>,
    search_seq: u64,
    search_tx: Sender<SearchMsg>,
    search_rx: Receiver<SearchMsg>,
    pending_search: bool,
    // apps quick-launch (cargado en segundo plano)
    apps_rx: Receiver<Vec<crate::apps::App>>,
    installed_apps: Vec<crate::apps::App>,
    // búsqueda en contenido (Tantivy, carga perezosa bajo demanda)
    search_content: bool,
    content_index: Option<Arc<crate::content::TantivyContentIndex>>,
    // atajo global opcional configurado en %APPDATA%\RoyoFind\shortcuts.txt
    hotkey_rx: Receiver<()>,
    _hotkey: Option<crate::shortcuts::HotkeyListener>,
    // ui
    focus_search: bool,
    scroll_to_selected: bool,
    pending_open: Option<PendingOpen>,
    toast: Option<(String, Instant)>,
    ventana_cargada: WindowRect,
    ventana_actual: WindowRect,
    ventana_aplicada: bool,
    ventana_guardada_en: Option<Instant>,
    first_frame: bool,
}

impl RoyoApp {
    fn new(cc: &eframe::CreationContext<'_>) -> RoyoApp {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let paths = Paths::resolve();
        let (config, config_error) = match Config::load(&paths) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        let scope_roots = config
            .roots(&paths)
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let scope_label = config.scope_label(&paths);
        let saved = state::load_ventana(&paths.ventana_path).unwrap_or(state::DEFAULT_RECT);
        let (tx, rx) = channel();
        let (apps_tx, apps_rx) = channel();
        std::thread::Builder::new()
            .name("royofind-apps".into())
            .spawn(move || {
                use crate::apps::AppCatalog;
                let list = crate::apps::windows::WindowsCatalog::new().apps();
                let _ = apps_tx.send(list);
            })
            .ok();
        let (hotkey_tx, hotkey_rx) = channel();
        let hotkey_ctx = cc.egui_ctx.clone();
        let launch_sc = {
            use crate::shortcuts::ShortcutCatalog;
            let cat = crate::shortcuts::shortcut_catalog();
            if let Some(sc) = cat.shortcut_for(crate::shortcuts::LAUNCH_SHORTCUT_ID) {
                sc
            } else {
                // Por defecto: Ctrl+Alt+F salvo que el usuario lo desactive con `launch_search = none`.
                let path = crate::shortcuts::shortcuts_path();
                let disabled = std::fs::read_to_string(&path).is_ok_and(|text| {
                    text.lines().any(|l| {
                        let t = l.trim();
                        if let Some((k, v)) = t.split_once('=') {
                            k.trim() == crate::shortcuts::LAUNCH_SHORTCUT_ID
                                && v.trim().eq_ignore_ascii_case("none")
                        } else {
                            false
                        }
                    })
                });
                if disabled {
                    crate::shortcuts::Shortcut::none()
                } else {
                    crate::shortcuts::Shortcut {
                        mods: crate::shortcuts::MOD_CONTROL | crate::shortcuts::MOD_ALT,
                        vk: b'F' as u32,
                    }
                }
            }
        };
        let hotkey = crate::shortcuts::start_hotkey_listener(launch_sc, move || {
            // Despertar la ventana por Win32 nativo para garantizar que funcione incluso oculta.
            unsafe {
                use windows::core::w;
                use windows::Win32::UI::WindowsAndMessaging::{
                    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
                };
                if let Ok(hwnd) = FindWindowW(None, w!("RoyoFind")) {
                    if !hwnd.0.is_null() {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
            }
            let _ = hotkey_tx.send(());
            hotkey_ctx.request_repaint();
        });
        let mut app = RoyoApp {
            paths,
            config,
            scope_label,
            scope_roots,
            scope_root: None,
            shared: store::new_shared(None),
            hay_indice: false,
            fase: Fase::Actualizando,
            preparando: true,
            progreso: 0,
            error: config_error,
            worker: None,
            stop: Arc::new(AtomicBool::new(false)),
            query: String::new(),
            tab: Tab::Todo,
            sort: SortMode::Relevancia,
            results: Vec::new(),
            total: 0,
            limit: 100,
            selected: 0,
            searched_text: String::new(),
            searched_generation: 0,
            dirty_since: None,
            search_seq: 0,
            search_tx: tx,
            search_rx: rx,
            pending_search: false,
            apps_rx,
            installed_apps: Vec::new(),
            search_content: false,
            content_index: None,
            hotkey_rx,
            _hotkey: hotkey,
            focus_search: true,
            scroll_to_selected: false,
            pending_open: None,
            toast: None,
            ventana_cargada: saved,
            ventana_actual: saved,
            ventana_aplicada: false,
            ventana_guardada_en: None,
            first_frame: true,
        };
        // Carga inicial: con índice válido se muestra al instante y se reconcilia en segundo plano.
        if app.error.is_none() {
            match store::load_snapshot(&app.paths.data_dir) {
                Ok(Some(s)) => {
                    store::shared_set(&app.shared, Some(s));
                    app.hay_indice = true;
                    app.preparando = false;
                    app.start_worker();
                }
                Ok(None) => {
                    // Primer arranque: indexación automática en segundo plano.
                    app.preparando = true;
                    app.start_worker();
                }
                Err(e) => {
                    app.error = Some(e);
                    app.preparando = false;
                }
            }
        } else {
            app.preparando = false;
        }
        app
    }

    fn start_worker(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Arc::clone(&stop);
        let h = watch::start_worker(
            self.paths.clone(),
            self.config.clone(),
            Arc::clone(&self.shared),
            false,
            stop,
            None,
        );
        self.worker = Some(h);
        self.fase = Fase::Actualizando;
    }

    fn rebuild_index(&mut self) {
        if let Some(w) = self.worker.take() {
            w.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        store::shared_set(&self.shared, None);
        self.error = None;
        self.hay_indice = false;
        self.preparando = true;
        self.progreso = 0;
        self.start_worker();
    }

    fn drain_worker(&mut self) {
        let mut msgs = Vec::new();
        if let Some(w) = &self.worker {
            for m in w.rx.try_iter() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                WatchMsg::Progreso(n) => {
                    self.progreso = n;
                }
                WatchMsg::Snapshot(s) => {
                    // El snapshot vive en `shared`; aquí solo se suelta el mensaje.
                    drop(s);
                    self.hay_indice = true;
                    self.preparando = false;
                    self.error = None;
                    self.dirty_since.get_or_insert_with(Instant::now);
                }
                WatchMsg::Fase(f) => self.fase = f,
                WatchMsg::Error(e) => {
                    if self.hay_indice {
                        self.toast = Some((e, Instant::now()));
                    } else {
                        self.error = Some(e);
                        self.preparando = false;
                    }
                }
                WatchMsg::Listo => {
                    if !self.hay_indice {
                        self.preparando = false;
                    }
                }
            }
        }
    }

    fn drain_search(&mut self) {
        let mut msgs = Vec::new();
        while let Ok(m) = self.search_rx.try_recv() {
            msgs.push(m);
        }
        for m in msgs {
            match m {
                SearchMsg::Done {
                    seq,
                    generation,
                    total,
                    resultados,
                    error,
                } => {
                    if seq != self.search_seq {
                        continue; // respuesta obsoleta
                    }
                    self.pending_search = false;
                    let cur_gen = store::shared_get(&self.shared)
                        .map(|s| s.generation)
                        .unwrap_or(0);
                    if generation != cur_gen {
                        self.dirty_since = Some(Instant::now());
                        continue;
                    }
                    if let Some(e) = error {
                        self.toast = Some((e, Instant::now()));
                    } else {
                        self.results = resultados;
                        if self.sort != SortMode::Relevancia {
                            state::sort_results(&mut self.results, self.sort);
                        }
                        self.total = total;
                        if self.selected >= self.results.len() {
                            self.selected = self.results.len().saturating_sub(1);
                        }
                    }
                }
            }
        }
    }

    fn effective_text(&self) -> String {
        state::effective_query_text(&self.query, self.tab, self.scope_root.as_deref())
    }

    fn folded_terms(&self) -> Vec<String> {
        let text = self.effective_text();
        match Query::parse_text(&text, false, false) {
            Ok(q) => q
                .terms
                .iter()
                .map(|t| t.needle.clone())
                .filter(|s| !s.is_empty())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn maybe_start_search(&mut self, ctx: &egui::Context) {
        let Some(snap) = store::shared_get(&self.shared) else {
            return;
        };
        let text = if self.search_content {
            format!("__contenido__:{}", self.query.trim())
        } else {
            self.effective_text()
        };
        let gen = snap.generation;
        let needs = text != self.searched_text || gen != self.searched_generation;
        if !needs {
            return;
        }
        let since = *self.dirty_since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_millis(40) {
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        self.dirty_since = None;
        self.searched_text = text.clone();
        self.searched_generation = gen;
        if self.search_content {
            let raw_q = self.query.trim().to_string();
            if raw_q.is_empty() {
                self.results.clear();
                self.total = 0;
                self.selected = 0;
                self.pending_search = false;
                return;
            }
            if self.content_index.is_none() {
                match crate::content::TantivyContentIndex::open_or_create(&self.paths.data_dir) {
                    Ok(idx) => self.content_index = Some(idx),
                    Err(e) => {
                        self.toast = Some((
                            format!("No se pudo abrir el índice de contenido: {e}"),
                            Instant::now(),
                        ));
                        self.pending_search = false;
                        return;
                    }
                }
            }
            let Some(cidx) = self.content_index.as_ref().map(Arc::clone) else {
                return;
            };
            self.search_seq += 1;
            let seq = self.search_seq;
            let limit = self.limit;
            let tx = self.search_tx.clone();
            self.pending_search = true;
            std::thread::spawn(move || {
                use crate::content::ContentIndex;
                let hits = cidx.search(&raw_q, limit);
                let total = hits.len() as u64;
                let resultados: Vec<Resultado> = hits
                    .into_iter()
                    .map(|h| {
                        let p = std::path::PathBuf::from(&h.ruta);
                        let nombre = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| h.ruta.clone());
                        let extension = p
                            .extension()
                            .map(|e| e.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        let meta = platform::metadata_of(p.as_os_str()).ok().flatten();
                        Resultado {
                            ruta: h.ruta.clone(),
                            nombre,
                            carpeta: h.snippet,
                            extension,
                            tamano_bytes: meta.as_ref().map(|m| m.size).unwrap_or(0),
                            modificado_ms: meta.as_ref().map(|m| m.mtime_ms).unwrap_or(0),
                            nube: meta.as_ref().is_some_and(|m| {
                                platform::is_cloud_placeholder(m.attrs, m.reparse_tag)
                            }),
                            coincidencia: "contenido",
                            original: p,
                        }
                    })
                    .collect();
                let _ = tx.send(SearchMsg::Done {
                    seq,
                    generation: gen,
                    total,
                    resultados,
                    error: None,
                });
            });
            ctx.request_repaint_after(Duration::from_millis(25));
            return;
        }
        if text.trim().is_empty() {
            self.results.clear();
            self.total = 0;
            self.selected = 0;
            self.pending_search = false;
            return;
        }
        let q = match Query::parse_text(&text, false, false) {
            Ok(q) => q,
            Err(e) => {
                self.results.clear();
                self.total = 0;
                self.selected = 0;
                self.toast = Some((e, Instant::now()));
                self.pending_search = false;
                return;
            }
        };
        self.search_seq += 1;
        let seq = self.search_seq;
        let limit = self.limit;
        let tx = self.search_tx.clone();
        self.pending_search = true;
        std::thread::spawn(move || {
            let out = search::search(&snap, &q, Some(limit));
            drop(snap);
            let _ = tx.send(SearchMsg::Done {
                seq,
                generation: gen,
                total: out.total,
                resultados: out.resultados,
                error: None,
            });
        });
        ctx.request_repaint_after(Duration::from_millis(25));
    }

    fn copy_selected_path(&mut self) {
        if let Some(r) = self.results.get(self.selected) {
            match platform::clipboard_set_os(r.original.as_os_str()) {
                Ok(()) => {
                    let name = r.nombre.clone();
                    self.toast = Some((format!("Ruta copiada: {}", name), Instant::now()));
                }
                Err(e) => self.toast = Some((e, Instant::now())),
            }
        }
    }

    fn execute_open(&mut self, plan: &OpenPlan) {
        // Revalidación final en el momento de abrir; solo aquí se invoca Shell.
        match shell::run_open_flow(&plan.path, plan.kind, plan.confirmacion, true, &|p, k| {
            shell::execute(p, k)
        }) {
            Ok(shell::OpenFlowOutcome::Ausente) => {
                self.toast = Some((
                    "El archivo ya no existe. Se actualizará el índice.".into(),
                    Instant::now(),
                ));
                self.dirty_since = Some(Instant::now());
            }
            Ok(shell::OpenFlowOutcome::Ejecutado(Err(e))) => {
                self.toast = Some((e, Instant::now()));
            }
            Ok(_) => {}
            Err(e) => self.toast = Some((e, Instant::now())),
        }
    }

    fn request_open(&mut self, kind: OpenKind) {
        let Some(r) = self.results.get(self.selected).cloned() else {
            return;
        };
        match shell::plan_open(&r.original, kind, r.nube) {
            Ok(None) => {
                self.toast = Some((
                    "El archivo ya no existe. Se actualizará el índice.".into(),
                    Instant::now(),
                ));
                self.dirty_since = Some(Instant::now());
            }
            Ok(Some(plan)) => {
                if plan.confirmacion {
                    self.pending_open = Some(PendingOpen { plan });
                } else {
                    self.execute_open(&plan);
                }
            }
            Err(e) => self.toast = Some((e, Instant::now())),
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let field_id = egui::Id::new("royofind_buscador");
        let field_focus = ctx.memory(|m| m.has_focus(field_id));
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::F)) {
            self.focus_search = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape)) {
            if self.pending_open.is_some() {
                self.pending_open = None;
            } else if !self.query.is_empty() {
                self.query.clear();
                self.dirty_since = Some(Instant::now());
                self.selected = 0;
                self.focus_search = true;
            } else {
                self.selected = 0;
            }
        }
        if self.pending_open.is_none() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::ArrowDown))
                && !self.results.is_empty()
            {
                self.selected = (self.selected + 1).min(self.results.len() - 1);
                self.scroll_to_selected = true;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::ArrowUp))
                && !self.results.is_empty()
            {
                self.selected = self.selected.saturating_sub(1);
                self.scroll_to_selected = true;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Enter)) {
                self.request_open(OpenKind::Archivo);
            }
        }
        if !field_focus && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::C)) {
            self.copy_selected_path();
        }
    }

    fn draw_search(&mut self, ui: &mut egui::Ui) {
        let field_id = egui::Id::new("royofind_buscador");
        let focused = ui.memory(|m| m.has_focus(field_id));
        let enabled = self.hay_indice && !self.preparando;
        let stroke = if focused && enabled {
            Stroke::new(2.0f32, ACCENT)
        } else {
            Stroke::new(1.0f32, BORDER)
        };
        let frame = egui::Frame::default()
            .fill(WHITE)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 9));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("🔍").size(18.0).color(SECONDARY));
                let clear_w = 30.0;
                let edit_w = (ui.available_width() - clear_w).max(80.0);
                ui.add_enabled_ui(enabled, |ui| {
                    let resp = ui.add_sized(
                        [edit_w, 24.0],
                        egui::TextEdit::singleline(&mut self.query)
                            .id(field_id)
                            .hint_text("Buscar archivos por nombre…")
                            .font(FontId::proportional(19.0))
                            .frame(false)
                            .margin(egui::Margin::ZERO)
                            .desired_width(edit_w),
                    );
                    if resp.changed() {
                        self.dirty_since = Some(Instant::now());
                        self.selected = 0;
                    }
                    if self.focus_search {
                        resp.request_focus();
                        self.focus_search = false;
                    }
                    let clear = ui.add_enabled(
                        !self.query.is_empty(),
                        egui::Button::new(RichText::new("✕").size(15.0).color(SECONDARY))
                            .frame(false),
                    );
                    if clear.on_hover_text("Limpiar (Esc)").clicked() {
                        self.query.clear();
                        self.dirty_since = Some(Instant::now());
                        self.selected = 0;
                        self.focus_search = true;
                    }
                });
            });
        });
    }

    fn draw_options(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Buscar en:").size(13.5).color(SECONDARY));
            let default_scope = self.config.scope_label(&self.paths);
            egui::ComboBox::from_id_salt("royofind_scope")
                .selected_text(RichText::new(&self.scope_label).size(13.5))
                .width(230.0)
                .show_ui(ui, |ui| {
                    let mut sel = self.scope_root.clone();
                    ui.selectable_value(&mut sel, None, &default_scope);
                    for r in &self.scope_roots {
                        ui.selectable_value(&mut sel, Some(r.clone()), r);
                    }
                    if sel != self.scope_root {
                        self.scope_label = sel.clone().unwrap_or_else(|| default_scope.clone());
                        self.scope_root = sel;
                        self.dirty_since = Some(Instant::now());
                    }
                });
            ui.add_space(10.0);
            if ui
                .checkbox(
                    &mut self.search_content,
                    RichText::new("Contenido").size(13.0).color(SECONDARY),
                )
                .on_hover_text("Buscar dentro del texto de documentos indexados")
                .changed()
            {
                self.searched_text.clear();
                self.dirty_since = Some(Instant::now());
                self.selected = 0;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("royofind_sort")
                    .selected_text(RichText::new(self.sort.label()).size(13.0))
                    .show_ui(ui, |ui| {
                        for m in SortMode::ALL {
                            if ui.selectable_label(self.sort == m, m.label()).clicked() {
                                self.sort = m;
                                state::sort_results(&mut self.results, m);
                                self.selected = 0;
                            }
                        }
                    });
                ui.label(RichText::new("Ordenar:").size(13.0).color(SECONDARY));
            });
        });
    }

    fn draw_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (i, tab) in Tab::ALL.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("│").size(13.0).color(BORDER));
                }
                let active = self.tab == *tab;
                let text = RichText::new(tab.label())
                    .size(13.5)
                    .color(if active { ACCENT_DARK } else { SECONDARY })
                    .strong();
                let resp = ui.add(egui::Label::new(text).sense(Sense::click()));
                if resp.clicked() && !active {
                    self.tab = *tab;
                    self.selected = 0;
                    self.dirty_since = Some(Instant::now());
                }
                if active {
                    let r = resp.rect;
                    ui.painter().line_segment(
                        [
                            egui::pos2(r.left(), r.bottom() + 2.0),
                            egui::pos2(r.right(), r.bottom() + 2.0),
                        ],
                        Stroke::new(2.0f32, ACCENT),
                    );
                }
            }
        });
    }

    fn draw_app_matches(&mut self, ui: &mut egui::Ui) {
        let q = self.query.trim();
        if q.is_empty() || self.installed_apps.is_empty() {
            return;
        }
        let mut matches: Vec<(u8, &crate::apps::App)> = self
            .installed_apps
            .iter()
            .filter_map(|a| a.score(q).map(|s| (s, a)))
            .collect();
        if matches.is_empty() {
            return;
        }
        matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.lower.cmp(&b.1.lower)));
        matches.truncate(4);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Apps:").size(12.0).color(SECONDARY));
            for (_, app) in matches {
                let btn = egui::Button::new(
                    RichText::new(format!("▸ {}", app.name))
                        .size(12.5)
                        .color(ACCENT_DARK),
                )
                .fill(WHITE)
                .stroke(Stroke::new(1.0f32, BORDER))
                .corner_radius(CornerRadius::same(6));
                if ui.add(btn).on_hover_text(&app.row).clicked() {
                    if let Err(e) = platform::shell_open(std::ffi::OsStr::new(&app.row)) {
                        self.toast = Some((e, Instant::now()));
                    }
                }
            }
        });
    }

    fn draw_list(&mut self, ui: &mut egui::Ui) {
        if self.error.is_some() {
            let msg = self.error.clone().unwrap_or_default();
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No se pudo leer el índice")
                        .size(17.0)
                        .color(PRIMARY)
                        .strong(),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(msg).size(13.5).color(SECONDARY));
                ui.add_space(16.0);
                if ui
                    .button(RichText::new("Reconstruir índice").size(14.0))
                    .clicked()
                {
                    self.rebuild_index();
                }
            });
            return;
        }
        if !self.hay_indice {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(10.0);
                ui.label(
                    RichText::new(state::preparando_texto(self.progreso))
                        .size(16.0)
                        .color(PRIMARY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("La ventana seguirá disponible mientras termina.")
                        .size(13.0)
                        .color(SECONDARY),
                );
            });
            return;
        }
        if self.results.is_empty() && !self.pending_search && !self.searched_text.trim().is_empty()
        {
            ui.add_space(70.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Sin resultados")
                        .size(17.0)
                        .color(PRIMARY)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Prueba con otra palabra o revisa los filtros")
                        .size(13.5)
                        .color(SECONDARY),
                );
            });
            return;
        }
        let terms = self.folded_terms();
        let count = self.results.len();
        let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        scroll.show_rows(ui, ROW_H, count, |ui, range| {
            for i in range {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                let r = self.results[i].clone();
                let selected = i == self.selected;
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, CornerRadius::same(0), SEL_BG);
                    let bar = egui::Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
                    p.rect_filled(bar, CornerRadius::same(0), ACCENT);
                } else {
                    p.rect_filled(rect, CornerRadius::same(0), WHITE);
                }
                p.line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0f32, BORDER),
                );
                // Icono de tipo.
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 14.0, rect.center().y - 15.0),
                    Vec2::new(30.0, 30.0),
                );
                let (icon_color, icon_text) = match state::icon_kind(&r.extension) {
                    state::IconKind::Pdf => (RED, "PDF"),
                    state::IconKind::Word => (ACCENT, "W"),
                    state::IconKind::Texto => (GRAY_ICON, "T"),
                    state::IconKind::Otro => (YELLOW, "•"),
                };
                p.rect_filled(icon_rect, CornerRadius::same(5), icon_color);
                p.text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    icon_text,
                    FontId::proportional(if icon_text.len() > 1 { 10.0 } else { 14.0 }),
                    Color32::WHITE,
                );
                // Columnas derechas.
                let right = rect.right() - 12.0;
                let date_x = right - DATE_W;
                let size_x = date_x - SIZE_W;
                let actions_x = right - ACTION_W;
                p.text(
                    egui::pos2(size_x, rect.center().y),
                    Align2::RIGHT_CENTER,
                    state::format_size(r.tamano_bytes),
                    FontId::proportional(13.0),
                    SECONDARY,
                );
                p.text(
                    egui::pos2(date_x, rect.center().y),
                    Align2::RIGHT_CENTER,
                    state::format_date(r.modificado_ms),
                    FontId::proportional(13.0),
                    SECONDARY,
                );
                // Nombre con resaltado (reserva espacio para el indicador de nube si aplica).
                let text_left = rect.left() + 54.0;
                let text_max = (actions_x - 10.0 - text_left).max(60.0);
                let name_max = if r.nube {
                    (text_max - 22.0).max(40.0)
                } else {
                    text_max
                };
                let mut job = egui::text::LayoutJob {
                    wrap: egui::text::TextWrapping {
                        max_width: name_max,
                        max_rows: 1,
                        break_anywhere: true,
                        overflow_character: Some('…'),
                    },
                    ..Default::default()
                };
                let ranges = state::highlight_ranges(&r.nombre, &terms);
                let base_fmt = egui::TextFormat {
                    font_id: FontId::proportional(14.5),
                    color: PRIMARY,
                    ..Default::default()
                };
                let mut pos = 0usize;
                for (a, b) in ranges {
                    if a >= r.nombre.len() || b > r.nombre.len() || a < pos {
                        continue;
                    }
                    if a > pos {
                        job.append(&r.nombre[pos..a], 0.0, base_fmt.clone());
                    }
                    let mut hl = base_fmt.clone();
                    hl.background = HILITE_BG;
                    hl.color = ACCENT_DARK;
                    job.append(&r.nombre[a..b], 0.0, hl);
                    pos = b;
                }
                if pos < r.nombre.len() {
                    job.append(&r.nombre[pos..], 0.0, base_fmt);
                }
                let name_pos = egui::pos2(text_left, rect.top() + 14.0);
                let galley = p.layout_job(job);
                p.galley(name_pos, galley, PRIMARY);
                // Carpeta contenedora con elipsis media.
                let folder = state::middle_ellipsis(&r.carpeta, 64);
                let folder_pos = egui::pos2(text_left, rect.top() + 40.0);
                p.text(
                    folder_pos,
                    Align2::LEFT_CENTER,
                    &folder,
                    FontId::proportional(12.0),
                    SECONDARY,
                );
                // Indicador nube.
                if r.nube {
                    p.text(
                        egui::pos2(text_left + text_max - 4.0, rect.top() + 14.0),
                        Align2::RIGHT_CENTER,
                        "☁",
                        FontId::proportional(13.0),
                        ACCENT,
                    );
                }
                // Interacción de fila.
                if response.clicked() {
                    self.selected = i;
                    ui.memory_mut(|m| m.surrender_focus(egui::Id::new("royofind_buscador")));
                }
                if response.double_clicked() {
                    self.selected = i;
                    self.request_open(OpenKind::Archivo);
                }
                let resp_tip = response.clone().on_hover_text(&r.ruta);
                if resp_tip.secondary_clicked() {
                    self.selected = i;
                }
                resp_tip.context_menu(|ui| {
                    if ui.button("Abrir").clicked() {
                        self.request_open(OpenKind::Archivo);
                        ui.close_menu();
                    }
                    if ui.button("Carpeta").clicked() {
                        self.request_open(OpenKind::Carpeta);
                        ui.close_menu();
                    }
                    if ui.button("Copiar ruta").clicked() {
                        self.copy_selected_path();
                        ui.close_menu();
                    }
                });
                // Estado clonado para pintar botones sobre la fila seleccionada.
                let sel_copy = self.selected;
                if selected && i == sel_copy {
                    let abrir_rect = egui::Rect::from_min_size(
                        egui::pos2(actions_x + 2.0, rect.center().y - 12.0),
                        Vec2::new(58.0, 24.0),
                    );
                    let carp_rect = egui::Rect::from_min_size(
                        egui::pos2(actions_x + 64.0, rect.center().y - 12.0),
                        Vec2::new(66.0, 24.0),
                    );
                    let btn_open = ui.put(
                        abrir_rect,
                        egui::Button::new(RichText::new("Abrir").size(12.5).color(ACCENT_DARK))
                            .fill(WHITE)
                            .stroke(Stroke::new(1.0f32, BORDER)),
                    );
                    if btn_open.clicked() {
                        self.request_open(OpenKind::Archivo);
                    }
                    let btn_folder = ui.put(
                        carp_rect,
                        egui::Button::new(RichText::new("Carpeta").size(12.5).color(ACCENT_DARK))
                            .fill(WHITE)
                            .stroke(Stroke::new(1.0f32, BORDER)),
                    );
                    if btn_folder.clicked() {
                        self.request_open(OpenKind::Carpeta);
                    }
                }
            }
        });
        if self.scroll_to_selected {
            self.scroll_to_selected = false;
            let target = self.selected as f32 * ROW_H;
            ui.scroll_to_rect(
                egui::Rect::from_min_size(egui::pos2(0.0, target), Vec2::new(10.0, ROW_H)),
                Some(Align::Center),
            );
        }
    }

    fn draw_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(state::footer_mostrando(self.results.len(), self.total))
                    .size(12.0)
                    .color(SECONDARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.error.is_some() {
                    ui.label(RichText::new("Índice no disponible").size(12.0).color(RED));
                } else if self.preparando || !self.hay_indice || self.fase == Fase::Actualizando {
                    ui.label(
                        RichText::new(state::footer_actualizando())
                            .size(12.0)
                            .color(SECONDARY),
                    );
                } else {
                    let n = store::shared_get(&self.shared)
                        .map(|s| s.live_count)
                        .unwrap_or(0);
                    ui.label(
                        RichText::new(state::footer_al_dia(n))
                            .size(12.0)
                            .color(SECONDARY),
                    );
                    ui.label(RichText::new("✔").size(12.0).color(GREEN));
                }
            });
        });
    }

    fn draw_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_open.clone() else {
            return;
        };
        let mut cancelar = false;
        let mut confirmar = false;
        egui::Window::new("Archivo en la nube")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new(shell::AVISO_NUBE).size(14.0).color(PRIMARY));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(pending.plan.path.display().to_string())
                        .size(11.5)
                        .color(SECONDARY),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let b_cancel = ui.add(
                        egui::Button::new(RichText::new("Cancelar").size(13.5))
                            .min_size(Vec2::new(90.0, 28.0)),
                    );
                    if b_cancel.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        cancelar = true;
                    }
                    if b_cancel.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancelar = true;
                    }
                    let b_ok = ui.add(
                        egui::Button::new(RichText::new("Abrir de todos modos").size(13.5))
                            .min_size(Vec2::new(150.0, 28.0)),
                    );
                    if b_ok.clicked() {
                        confirmar = true;
                    }
                });
            });
        if cancelar {
            // Cancelar nunca invoca Shell.
            self.pending_open = None;
        } else if confirmar {
            self.pending_open = None;
            self.execute_open(&pending.plan);
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = self.toast.clone() else {
            return;
        };
        if at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        egui::Window::new("aviso")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -56.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(msg).size(13.0).color(PRIMARY));
            });
        ctx.request_repaint_after(Duration::from_millis(300));
    }

    fn apply_window_commands(&mut self, ctx: &egui::Context) {
        let monitor = ctx.input(|i| i.viewport().monitor_size).map(|v| (v.x, v.y));
        if !self.ventana_aplicada {
            self.ventana_aplicada = true;
            let r = state::clamp_rect(self.ventana_cargada, monitor);
            self.ventana_actual = r;
            if let Some(saved) = state::load_ventana(&self.paths.ventana_path) {
                let same = (saved.x - r.x).abs() < 1.0 && (saved.y - r.y).abs() < 1.0;
                if same {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                        r.x, r.y,
                    )));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    r.ancho, r.alto,
                )));
            }
        }
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            self.ventana_actual = state::clamp_rect(
                WindowRect {
                    ancho: outer.width(),
                    alto: outer.height(),
                    x: outer.left(),
                    y: outer.top(),
                },
                monitor,
            );
            let should_save = match self.ventana_guardada_en {
                None => {
                    !self.first_frame
                        && (self.ventana_actual.x != self.ventana_cargada.x
                            || self.ventana_actual.y != self.ventana_cargada.y
                            || self.ventana_actual.ancho != self.ventana_cargada.ancho
                            || self.ventana_actual.alto != self.ventana_cargada.alto)
                }
                Some(t) => t.elapsed() > Duration::from_millis(800),
            };
            if should_save {
                self.ventana_guardada_en = Some(Instant::now());
                state::save_ventana(&self.paths.ventana_path, self.ventana_actual);
            }
        }
        self.first_frame = false;
    }
}

impl eframe::App for RoyoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self._hotkey.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            unsafe {
                use windows::core::w;
                use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, ShowWindow, SW_HIDE};
                if let Ok(hwnd) = FindWindowW(None, w!("RoyoFind")) {
                    if !hwnd.0.is_null() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }
        self.hay_indice = store::shared_get(&self.shared).is_some();
        if self.hay_indice && self.preparando {
            self.preparando = false;
        }
        self.drain_worker();
        self.drain_search();
        if let Ok(list) = self.apps_rx.try_recv() {
            self.installed_apps = list;
        }
        if self.hotkey_rx.try_recv().is_ok() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.focus_search = true;
        }
        self.handle_keys(ctx);
        self.maybe_start_search(ctx);

        egui::TopBottomPanel::top("royofind_cabecera")
            .frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin {
                left: 22,
                right: 22,
                top: 14,
                bottom: 6,
            }))
            .show(ctx, |ui| {
                self.draw_search(ui);
                ui.add_space(8.0);
                self.draw_options(ui);
                ui.add_space(4.0);
                self.draw_tabs(ui);
                self.draw_app_matches(ui);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(ACTION_W);
                        ui.add_space(8.0);
                        ui.add_sized(
                            [DATE_W, 16.0],
                            egui::Label::new(
                                RichText::new("Modificado").size(11.5).color(SECONDARY),
                            ),
                        );
                        ui.add_sized(
                            [SIZE_W, 16.0],
                            egui::Label::new(RichText::new("Tamaño").size(11.5).color(SECONDARY)),
                        );
                    });
                });
            });

        egui::TopBottomPanel::bottom("royofind_pie")
            .frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin {
                left: 22,
                right: 22,
                top: 2,
                bottom: 10,
            }))
            .show(ctx, |ui| {
                self.draw_status(ui);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(WHITE)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                self.draw_list(ui);
            });

        self.draw_confirm(ctx);
        self.draw_toast(ctx);
        self.apply_window_commands(ctx);

        if self.preparando
            || self.fase == Fase::Actualizando
            || self.pending_search
            || self.dirty_since.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        state::save_ventana(&self.paths.ventana_path, self.ventana_actual);
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn run() -> i32 {
    run_with_visibility(true)
}

pub fn run_with_visibility(start_visible: bool) -> i32 {
    let icon = egui::IconData {
        rgba: include_bytes!("../../assets/royofind-64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RoyoFind")
            .with_icon(std::sync::Arc::new(icon))
            .with_visible(start_visible)
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    match eframe::run_native(
        "RoyoFind",
        options,
        Box::new(|cc| Ok(Box::new(RoyoApp::new(cc)))),
    ) {
        Ok(()) => 0,
        Err(e) => {
            let mut err = ConsoleWriter::stderr();
            let _ = writeln!(
                err,
                "Error: no se pudo abrir la ventana de RoyoFind: {}.",
                e
            );
            1
        }
    }
}
