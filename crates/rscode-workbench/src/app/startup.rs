use crate::{
    ActivityBarLocation, ActivityView, Arc, AutoSaveTracker, BTreeSet, BufferEntry, BufferId,
    CliTarget, CodeActionMenuState, CommandRegistry, CompletionPopupState, CursorBlinkState,
    DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_HEIGHT, DEFAULT_PANEL_WIDTH, DEFAULT_SIDE_BAR_WIDTH,
    DEFAULT_TERMINAL_TABS_WIDTH, DebugState, DiagnosticsStore, EDITOR_TAB_WIDTH, EditorGroups,
    EditorTab, EffectiveEditorSettings, EffectiveTerminalSettings, ExplorerPaneState,
    ExtensionUiState, ExtensionsState, FindWidgetState, HashMap, HashSet, HoverCardState,
    InlayHintStore, KeychordMachine, LanguageId, LineEnding, MenuBarVisibility, MenubarState,
    Mutex, NavHistory, OutlineViewState, PanelAlignment, PanelLocation, PanelTab, PathBuf,
    Platform, PreviewState, QuickInputMode, ReferencesPopupState, RemoteSessionState,
    RenamePopupState, RenamePreviewState, RenderPath, SashDragState, ScmViewState, SearchViewState,
    Selection, SelectionSet, ShellMetrics, SideBarLocation, SingleInstance, SyntaxEngine, TabKind,
    TabViewState, TasksUiState, TerminalPalette, TerminalSize, TerminalSplitState, TextBuffer,
    ThemePackage, ThemeRegistry, TimelineViewState, ViewContainerId, ViewContainerRegistry,
    ViewDragState, ViewSlot, VsCodeIconTheme, Waker, WorkbenchApp, WorkbenchFontKinds,
    WorkbenchRects, WorkspaceIndex, WorkspaceSymbolIndex, activity_view_from_str, editor_groups,
    fs, keybindings_editor, multi_root, nls, notifications, panel_tab_from_str, parse_cli_target,
    read_git_branch, seed_headless_terminal, session, settings, settings_editor, settings_import,
    status_bar, to_cpui_shortcut, vsc_ui,
};

impl Default for WorkbenchApp {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl WorkbenchApp {
    /// Creates a new pure-CPU `WorkbenchApp` with host-platform VS Code defaults (deterministic headless terminal).
    #[must_use]
    pub fn new(workspace_paths: Vec<PathBuf>) -> Self {
        Self::with_options(workspace_paths, Platform::host(), None, None, false)
    }

    /// Creates a desktop `WorkbenchApp` with live PTY spawning, optional session restore, and single-instance handle.
    #[must_use]
    pub fn new_desktop(workspace_paths: Vec<PathBuf>, single_instance: Option<SingleInstance>) -> Self {
        Self::new_desktop_isolated(workspace_paths, None, None, single_instance)
    }

    /// Open a fresh desktop window. Explicit session reloads use with_options instead.
    #[must_use]
    pub fn cold_start(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
        session_path: Option<PathBuf>,
        live_pty_enabled: bool,
    ) -> Self {
        let mut app = Self::with_options(workspace_paths, platform, settings_path, session_path, live_pty_enabled);
        // layout.ts:915–930 restores the default sidebar container on a normal launch.
        let views = &mut app.view_containers;
        if app.side_bar_visible && views.primary.contains(&ViewContainerId::Explorer)
            && views.is_container(&ViewContainerId::Explorer) {
            views.set_active(&ViewContainerId::Explorer);
            app.sync_legacy_view_fields_from_registry();
        }
        app
    }

    /// Creates a `WorkbenchApp` restoring and saving JSONC session state at `session_path`.
    #[must_use]
    pub fn with_session_path(workspace_paths: Vec<PathBuf>, session_path: PathBuf) -> Self {
        Self::with_options(workspace_paths, Platform::host(), None, Some(session_path), false)
    }

    /// Creates a `WorkbenchApp` loading and persisting settings to `settings_path`.
    #[must_use]
    pub fn with_settings_path(workspace_paths: Vec<PathBuf>, settings_path: PathBuf) -> Self {
        Self::with_options(workspace_paths, Platform::host(), Some(settings_path), None, false)
    }

    /// Creates a `WorkbenchApp` targeting a specific `Platform` keymap convention.
    #[must_use]
    pub fn with_platform(workspace_paths: Vec<PathBuf>, platform: Platform) -> Self {
        Self::with_options(workspace_paths, platform, None, None, false)
    }

    /// Creates a `WorkbenchApp` with explicit `Platform` and optional injectable `settings_path`.
    #[must_use]
    pub fn with_platform_and_settings(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
    ) -> Self {
        Self::with_options(workspace_paths, platform, settings_path, None, false)
    }

    /// Creates a `WorkbenchApp` with full control over settings, session path, and live PTY mode.
    #[must_use]
    pub fn with_options(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
        session_path: Option<PathBuf>,
        live_pty_enabled: bool,
    ) -> Self {
        // Parse embedded catalogs once, before the first UI frame.
        let _ = crate::menus::global_menu_registry();
        crate::quick_input::preload_commands();
        crate::tooltip::preload_home();
        let loaded_session = session_path.as_deref().and_then(session::load_session);

        // Parse CLI targets into workspace directories and file[:line[:col]] opens.
        let cli_cwd = if live_pty_enabled {
            std::env::current_dir().ok()
        } else {
            None
        };
        let mut cli_dirs: Vec<PathBuf> = Vec::new();
        let mut cli_files: Vec<CliTarget> = Vec::new();
        for raw in &workspace_paths {
            let target = parse_cli_target(raw, cli_cwd.as_deref());
            if target.path.is_dir() {
                cli_dirs.push(target.path);
            } else {
                cli_files.push(target);
            }
        }
        let effective_paths = if !cli_dirs.is_empty() {
            cli_dirs
        } else if let Some(sess) = &loaded_session
            && !sess.workspace_paths.is_empty()
            && sess.workspace_paths.iter().any(|p| p.is_dir())
        {
            sess.workspace_paths.clone()
        } else {
            workspace_paths.clone()
        };

        let mut commands = CommandRegistry::with_vscode_defaults();
        notifications::register_commands(&mut commands);
        super::part_focus::register(&mut commands, platform);
        super::commands::register_layout(&mut commands);
        super::terminal::register(&mut commands);
        let keymap = KeychordMachine::vscode_defaults(platform);
        let candidates = keymap
            .candidate_strokes()
            .into_iter()
            .map(|s| (s, to_cpui_shortcut(s)))
            .collect();

        let theme_registry = ThemeRegistry::with_builtins();
        let loaded_settings = settings_path
            .as_deref()
            .map(settings::load_settings)
            .unwrap_or_default();
        let initial_theme_id = settings_path
            .as_deref()
            .map(|_| loaded_settings.color_theme.clone())
            .or_else(|| loaded_session.as_ref().map(|s| s.color_theme.clone()))
            .filter(|id| theme_registry.get(id).is_some())
            .unwrap_or_else(|| "dark-2026".to_owned());

        let active_theme = theme_registry
            .get(&initial_theme_id)
            .cloned()
            .unwrap_or_else(ThemePackage::dark_2026);
        let keybindings_path = settings_path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.join("keybindings.json")));
        let icon_theme_dark = VsCodeIconTheme::builtin_for_appearance(true);
        let icon_theme_light = VsCodeIconTheme::builtin_for_appearance(false);

        let shared_waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let workspace_index = effective_paths
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .and_then(|root| {
                let wake_slot = Arc::clone(&shared_waker);
                WorkspaceIndex::open(
                    root,
                    Box::new(move || {
                        if let Ok(guard) = wake_slot.lock()
                            && let Some(w) = guard.as_ref()
                        {
                            w.wake();
                        }
                    }),
                )
                .ok()
            });

        let git_branch = workspace_index
            .as_ref()
            .and_then(|index| read_git_branch(index.root()));

        let seed_demo_workspace = workspace_index.is_none() && !live_pty_enabled;
        let workspace_files = if seed_demo_workspace {
            editor_groups::seeded_workspace_files()
        } else {
            Vec::new()
        };
        let explorer_nodes = if seed_demo_workspace {
            editor_groups::seeded_explorer_nodes()
        } else {
            Vec::new()
        };

        let mut buffers: HashMap<BufferId, BufferEntry> = HashMap::new();
        let mut path_to_buffer: HashMap<PathBuf, BufferId> = HashMap::new();
        let mut next_buffer_id = 1_u64;
        let mut initial_tabs: Vec<EditorTab> = Vec::new();
        let mut tab_views: HashMap<u64, TabViewState> = HashMap::new();

        if seed_demo_workspace {
            // Seed M1 showcase buffers with initial synchronous Tree-sitter snapshots so
            // syntax colors, breadcrumbs, symbols, and all existing M1 tests work seamlessly.
            let mut engine = SyntaxEngine::new();
            for entry in &workspace_files {
                let id = BufferId(next_buffer_id);
                next_buffer_id += 1;
                let source = editor_groups::seeded_file_text(entry);
                let mut buf = TextBuffer::from_str(id, &source);
                buf.set_path(Some(entry.rel_path.clone()));
                buf.set_line_ending(entry.line_ending);
                let snap = engine.parse_full(id, buf.version(), entry.language, buf.rope());
                path_to_buffer.insert(entry.rel_path.clone(), id);
                buffers.insert(id, BufferEntry::new(buf, entry.language, snap));
            }

            // Default initial cursor for lib.rs matches M1 showcase (line 15, col 8).
            if let Some(&lib_id) = path_to_buffer.get(&workspace_files[0].rel_path)
                && let Some(entry) = buffers.get_mut(&lib_id)
            {
                let char_idx = entry.buffer.char_index_at_visual_col(14, 7, EDITOR_TAB_WIDTH);
                entry
                    .buffer
                    .set_selections(SelectionSet::single(Selection::caret(char_idx)));
            }

            initial_tabs = vec![
                EditorTab {
                    id: 1,
                    title: "lib.rs".to_owned(),
                    rel_path: workspace_files[0].rel_path.clone(),
                    language: LanguageId::Rust,
                    kind: TabKind::Text,
                    is_preview: false,
                    is_sticky: false,
                    is_dirty: false,
                    cursor_line: 15,
                    cursor_col: 8,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[0].breadcrumbs.clone(),
                },
                EditorTab {
                    id: 2,
                    title: "editor_groups.rs".to_owned(),
                    rel_path: workspace_files[1].rel_path.clone(),
                    language: LanguageId::Rust,
                    kind: TabKind::Text,
                    is_preview: false,
                    is_sticky: false,
                    is_dirty: true,
                    cursor_line: 1,
                    cursor_col: 1,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[1].breadcrumbs.clone(),
                },
                EditorTab {
                    id: 3,
                    title: "workbench.ts".to_owned(),
                    rel_path: workspace_files[2].rel_path.clone(),
                    language: LanguageId::TypeScript,
                    kind: TabKind::Text,
                    is_preview: true,
                    is_sticky: false,
                    is_dirty: false,
                    cursor_line: 1,
                    cursor_col: 1,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[2].breadcrumbs.clone(),
                },
            ];
            for tab in &initial_tabs {
                tab_views.insert(tab.id, TabViewState::default());
            }
        }

        let editor_groups = EditorGroups::new(initial_tabs);
        let editor_group_count = editor_groups.leaf_count();

        let (
            window_size,
            side_bar_visible,
            side_bar_width,
            auxiliary_bar_visible,
            auxiliary_bar_width,
            activity_view,
            panel_visible,
            panel_height,
            panel_tab,
            zen_mode,
            mut view_containers,
        ) = if let Some(sess) = &loaded_session {
            let mut vc = sess
                .view_containers
                .clone()
                .unwrap_or_else(ViewContainerRegistry::vscode_defaults);
            vc.ensure_builtins_present();
            let av = activity_view_from_str(&sess.activity_view);
            let pt = panel_tab_from_str(&sess.panel_tab);
            if sess.view_containers.is_none() {
                vc.set_active(&ViewContainerId::from_activity_view(av));
                vc.set_active(&ViewContainerId::from_panel_tab(pt));
            }
            (
                (sess.window_size.0.max(640), sess.window_size.1.max(420)),
                sess.side_bar_visible,
                sess.side_bar_width.clamp(170.0, 520.0),
                sess.auxiliary_bar_visible,
                sess.auxiliary_bar_width.clamp(170.0, 520.0),
                vc.active_view(ViewSlot::PrimarySideBar)
                    .and_then(ViewContainerId::to_activity_view)
                    .unwrap_or(av),
                sess.panel_visible,
                sess.panel_height.clamp(100.0, 480.0),
                vc.active_view(ViewSlot::Panel)
                    .and_then(ViewContainerId::to_panel_tab)
                    .unwrap_or(pt),
                sess.zen_mode,
                vc,
            )
        } else {
            (
                (1280, 800),
                // layout.ts:4137 starts fresh empty windows without a primary side bar.
                seed_demo_workspace || !effective_paths.is_empty(),
                DEFAULT_SIDE_BAR_WIDTH,
                false,
                DEFAULT_AUXILIARY_BAR_WIDTH,
                ActivityView::Explorer,
                false,
                DEFAULT_PANEL_HEIGHT,
                PanelTab::Terminal,
                false,
                ViewContainerRegistry::vscode_defaults(),
            )
        };
        view_containers.ensure_builtins_present();
        view_containers.mark_legacy_synced(activity_view, panel_tab);

        let resolved_settings = rscode_workspace::ResolvedSettings::from_maps(
            serde_json::Map::new(),
            serde_json::Map::new(),
        );
        // An unopened folder terminal must not contribute a phantom row to the
        // context menu. Only the demo or a restored visible shell needs a seed.
        let (terminals, next_terminal_id) = if !live_pty_enabled
            && (seed_demo_workspace || (panel_visible && panel_tab == PanelTab::Terminal))
        {
            let palette = TerminalPalette::from_workbench_colors(&active_theme.colors);
            (vec![seed_headless_terminal(1, palette)], 2_u64)
        } else {
            (Vec::new(), 1_u64)
        };
        let mut app = Self {
            workspace_paths: effective_paths,
            commands,
            keymap,
            candidates,
            committed_theme_id: active_theme.id.clone(),
            active_theme_id: active_theme.id.clone(),
            colors: active_theme.colors.clone(),
            vsc_palette: vsc_ui::VscPalette::from_workbench_colors(&active_theme.colors, true),
            shell_metrics: ShellMetrics::default(),
            sash_drag: SashDragState::default(),
            hovered_tab: None,
            is_dark_theme: active_theme.is_dark,
            active_theme,
            theme_registry,
            icon_theme_dark,
            icon_theme_light,
            icon_bitmaps: HashMap::new(),
            font_kinds: WorkbenchFontKinds::default(),
            settings_path,
            session_path,
            window_size,
            single_instance: None,
            waker_installed: false,
            activity_view,
            side_bar_visible,
            side_bar_width,
            side_bar_location: SideBarLocation::Left,
            activity_bar_location: ActivityBarLocation::Default,
            auxiliary_bar_visible,
            auxiliary_bar_width,
            panel_location: PanelLocation::Bottom,
            panel_alignment: PanelAlignment::Center,
            panel_visible,
            status_bar_visible: true,
            window_command_center: true,
            menu_bar_visibility: MenuBarVisibility::Classic,
            native_menubar_active: false,
            menubar_state: MenubarState::default(),
            panel_height,
            initial_panel_height_pending: loaded_session.is_none() && !seed_demo_workspace,
            panel_width: DEFAULT_PANEL_WIDTH,
            panel_tab,
            zen_mode,
            centered_layout: false,
            last_layout: WorkbenchRects::default(),
            last_command_center_rect: None,
            quick_input_open: false,
            quick_input_mode: QuickInputMode::Files,
            quick_input_query: String::new(),
            quick_input_selected: 0,
            quick_input_from_command_center: false,
            quick_input_peek: None,
            find_widget: FindWidgetState::default(),
            editor_groups,
            editor_group_count,
            workspace_files,
            explorer_nodes,
            workspace_index,
            multi_root: multi_root::MultiRootUiState::default(),
            git_branch,
            explorer_inline: None,
            last_copied_rel_path: None,
            buffers,
            path_to_buffer,
            next_buffer_id,
            tab_views,
            paint_snapshots: HashMap::new(),
            syntax_worker: None,
            worker_seeded_buffers: HashSet::new(),
            shared_waker,
            last_cell_width: 7.8,
            last_ime_window_rect: None,
            editor_focused: false,
            focus_editor_pending: true,
            pending_part_focus: None,
            search_query: String::new(),
            search_view: SearchViewState::default(),
            terminal_size: TerminalSize::default(),
            live_pty_enabled,
            terminals,
            active_terminal_idx: 0,
            next_terminal_id,
            terminal_selection: None,
            terminal_paint_snapshot: None,
            terminal_cell_width: 7.8,
            terminal_ascii_buf: String::with_capacity(256),
            focus_terminal_pending: false,
            terminal_panel_maximized: false,
            terminal_tabs_width: DEFAULT_TERMINAL_TABS_WIDTH,
            terminal_split_pairs: Vec::new(),
            terminal_split: TerminalSplitState::new(),
            canvas_responses: Vec::with_capacity(8),
            editor_visible_lines_buf: Vec::with_capacity(64),
            editor_hidden_ranges_buf: Vec::with_capacity(16),
            empty_folds: BTreeSet::new(),
            last_synced_breadcrumbs_key: None,
            active_line_ending: LineEnding::Lf,
            active_language: LanguageId::Rust,
            terminal_focused: false,
            pending_chord_banner: None,
            last_command: None,
            last_settings_error: None,
            theme_dirty: true,
            synced_cpui_theme: None,
            clipboard_mirror: None,
            copied_parts: Vec::new(),
            chord_consumed_text_this_frame: false,
            settings: loaded_settings,
            lsp_supervisor: None,
            lsp_status_message: None,
            diagnostics: DiagnosticsStore::new(),
            notifications: notifications::NotificationsStore::new(),
            completion_popup: CompletionPopupState::default(),
            hover_card: HoverCardState::default(),
            references_popup: ReferencesPopupState::default(),
            rename_popup: RenamePopupState::default(),
            rename_preview: RenamePreviewState::default(),
            code_action_menu: CodeActionMenuState::default(),
            inlay_hints: InlayHintStore::new(),
            workspace_symbols: WorkspaceSymbolIndex::default(),
            tasks_ui: TasksUiState::new(),
            last_edit_was_rename_batch: false,
            pending_prepare_rename_req_id: None,
            rename_prepare_seed: String::new(),
            pending_workspace_symbols_req_id: None,
            last_path_install_result: None,
            pending_def_req_id: None,
            pending_format_on_save_reqs: HashSet::new(),
            nav_history: NavHistory::default(),
            last_completion_latency_ms: None,
            editor_squiggle_path: RenderPath::new(),
            saving_after_format: false,
            nls_catalog: rscode_workspace::nls::NlsCatalog::english_arc(),
            locale_rt: nls::LocaleRuntime::new(
                live_pty_enabled.then(rscode_workspace::nls::default_argv_path).flatten(),
            ),
            settings_import: settings_import::SettingsImportState::default(),
            last_editor_win_size: (1280.0, 800.0),
            prev_panel_visible: panel_visible,
            scm_view: ScmViewState::default(),
            git_scm_worker: None,
            diff_tabs: HashMap::new(),
            next_diff_id: 1,
            diff_paint_snapshots: HashMap::new(),
            diff_bezier_path: RenderPath::new(),
            diff_canvas_responses: Vec::with_capacity(4),
            diff_header_actions: Vec::with_capacity(4),
            conflict_banner_actions: Vec::with_capacity(4),
            modified_paths_scratch: Vec::with_capacity(8),
            diff_focused: false,
            focus_diff_pending: false,
            pending_discard_reload: HashSet::new(),
            extensions: ExtensionsState::new(),
            preview: PreviewState::new(),
            debug: DebugState::new(),
            ext_ui: ExtensionUiState::new(),
            remote: RemoteSessionState::default(),
            close_empty_groups: true,
            pending_close_group: None,
            group_more_menu_open: None,
            group_close_rects: Vec::with_capacity(8),
            group_more_rects: Vec::with_capacity(8),
            cursor_blink: CursorBlinkState::new(live_pty_enabled),
            shell_preferences: crate::shell_metrics::ShellPreferences::from_resolved(&resolved_settings),
            resolved_settings,
            settings_revision: 1,
            default_editor_settings: EffectiveEditorSettings::default(),
            lang_editor_settings: HashMap::new(),
            terminal_settings: EffectiveTerminalSettings::default(),
            auto_save: AutoSaveTracker::default(),
            auto_save_due_buf: Vec::new(),
            settings_watcher: None,
            workbench_enable_preview: true,
            explorer_confirm_delete: true,
            git_enabled: true,
            git_autorefresh: true,
            git_program: None,
            settings_io_worker: None,
            in_ui_frame: false,
            problems_visibility: true,
            problems_decorations_enabled: true,
            empty_diagnostics_map: HashMap::new(),
            prev_window_focused: true,
            pending_explorer_delete: None,
            settings_editor: settings_editor::SettingsEditorState::new(),
            keybindings_editor: keybindings_editor::KeybindingsEditorState::new(),
            keybindings_path,
            user_keybindings_jsonc: None,
            keymap_revision: 1,
            keybindings_watcher: None,
            keybindings_io_worker: None,
            view_containers,
            view_drag: ViewDragState::default(),
            quick_input_centered: false,
            last_quick_input_rect: None,
            branch_picker: status_bar::BranchPickerState::new(),
            explorer_panes: ExplorerPaneState::vscode_defaults(),
            outline_state: OutlineViewState::new(),
            timeline_state: TimelineViewState::new(),
        };

        // Load persisted User + Workspace JSONC settings cascade & keybindings.json on startup.
        if let Some(kb_path) = app.keybindings_path.clone()
            && let Ok(raw) = fs::read_to_string(kb_path)
        {
            app.apply_user_keybindings_jsonc(Some(raw));
        }
        if let Some(idx) = &app.workspace_index {
            app.multi_root.ensure_synced_single_folder(idx.root());
        }
        if app.settings_path.is_some() || app.workspace_index.is_some() {
            let ws_root = app.workspace_index.as_ref().map(WorkspaceIndex::root);
            if let Ok(resolved) = rscode_workspace::ResolvedSettings::load_from_paths(
                app.settings_path.as_deref(),
                ws_root,
            ) {
                app.apply_resolved_settings(resolved);
            }
        }

        // Restore session split tree / tabs / cursors (and untitled multi-root workspace).
        if let Some(sess) = loaded_session {
            if let Some(untitled) = sess.untitled_workspace {
                app.restore_untitled_workspace(untitled);
            }
            app.explorer_panes.apply_session_maps(
                &sess.pane_ratios,
                &sess.pane_expanded,
                &sess.pane_visible,
            );
            app.restore_session_groups(&sess.editor_groups, sess.active_group_index);
        }

        // Open any positional CLI files (`<file[:line[:col]]>`) passed on launch.
        for target in cli_files {
            app.open_cli_target(&target);
        }
        let _ = app.maybe_notify_folder_open_tasks();
        app
    }
}
