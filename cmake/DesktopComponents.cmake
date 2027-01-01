choscordb_add_library(choscordb-design-system
  desktop/resources/resources.qrc
  desktop/resources/styles.qrc
  desktop/design_system/style/style_resource.cpp
  desktop/design_system/button/button.cpp
  desktop/design_system/pending_bar/pending_bar.cpp
  desktop/design_system/button_group/button_group.cpp
  desktop/design_system/checkbox/checkbox_indicator.cpp
  desktop/design_system/column_row/column_row.cpp
  desktop/design_system/colors/colors.cpp
  desktop/design_system/confirmation_dialog/confirmation_dialog.cpp
  desktop/design_system/control_glyphs/arrow_indicator.cpp
  desktop/design_system/control_glyphs/control_glyphs.cpp
  desktop/design_system/control_style.cpp
  desktop/design_system/dialog_presentation/dialog_presentation.cpp
  desktop/design_system/dialog_shell/dialog_shell.cpp
  desktop/design_system/dialog_shell/text_details_dialog.cpp
  desktop/design_system/dialog_sections/dialog_sections.cpp
  desktop/design_system/dock/dock_style.cpp
  desktop/design_system/field/field.cpp
  desktop/design_system/field/focus_indicator.cpp
  desktop/design_system/field/path_row.cpp
  desktop/design_system/fonts/fonts.cpp
  desktop/design_system/history_row/history_row.cpp
  desktop/design_system/icons.cpp
  desktop/design_system/json_text_view/json_text_view.cpp
  desktop/design_system/kbd/key_hints.cpp
  desktop/design_system/navigation_profile_row/navigation_profile_row.cpp
  desktop/design_system/menu/menu.cpp
  desktop/design_system/menu/menu_indicator.cpp
  desktop/design_system/meter_cell/meter_cell.cpp
  desktop/design_system/metrics/metrics.cpp
  desktop/design_system/metrics/pixel_frame.cpp
  desktop/design_system/modal_panel/modal_panel.cpp
  desktop/design_system/platform_accessibility.cpp
  desktop/design_system/quick_search/quick_search_dialog.cpp
  desktop/design_system/right_sheet/right_sheet.cpp
  desktop/design_system/select/select_popup.cpp
  desktop/design_system/separator/separator.cpp
  desktop/design_system/toolbar/bar_layout.cpp
  desktop/design_system/save_file_dialog/save_file_dialog.cpp
  desktop/design_system/wrap_layout/wrap_layout.cpp
  desktop/design_system/panel_state/panel_state.cpp
  desktop/design_system/spinner/spinner.cpp
  desktop/design_system/status_line/status_line.cpp
  desktop/design_system/style/stylesheet.cpp
  desktop/design_system/switch/switch.cpp
  desktop/design_system/switch/switch_indicator.cpp
  desktop/design_system/table/table_style.cpp
  desktop/design_system/table/table_style.h
  desktop/design_system/tabs/segmented_control.cpp
  desktop/design_system/tabs/tab_indicator.cpp
  desktop/design_system/tabs/tabs_style.cpp
  desktop/design_system/text/text.cpp
  desktop/design_system/text_area/text_area_style.cpp
  desktop/design_system/theme.cpp
  desktop/design_system/theme_manager.cpp
  desktop/design_system/toast_region/toast_region.cpp
  desktop/design_system/tokens/tokens.cpp
  desktop/design_system/tooltip/tooltip.cpp
  desktop/design_system/tree/tree_indicator.cpp
  desktop/design_system/tree/navigation_tree_view.cpp
)
target_include_directories(choscordb-design-system PUBLIC desktop)
target_link_libraries(choscordb-design-system PUBLIC Qt6::Widgets Qt6::Svg)
if(UNIX AND NOT APPLE)
  find_package(Qt6 6.12 REQUIRED COMPONENTS DBus)
  target_link_libraries(choscordb-design-system PRIVATE Qt6::DBus)
endif()
if(APPLE)
  target_link_libraries(choscordb-design-system PRIVATE "-framework AppKit")
endif()

choscordb_add_library(choscordb-diagnostics
  desktop/bridge/diagnostics_service.cpp
  desktop/bridge/diagnostics_watchdog.cpp
)
target_include_directories(choscordb-diagnostics PUBLIC desktop)
target_link_libraries(choscordb-diagnostics PUBLIC choscordb-rust Qt6::Core)

choscordb_add_library(choscordb-desktop-services
  desktop/app/appearance_controller.cpp
  desktop/bridge/template_service.cpp
  desktop/bridge/navigator_rules.cpp
  desktop/bridge/quick_search.cpp
  desktop/bridge/text_filter.cpp
  desktop/bridge/sql_highlight.cpp
  desktop/bridge/completion_service.cpp
  desktop/bridge/query_parameters.cpp
  desktop/bridge/result_column_adapter.cpp
  desktop/bridge/result_rendering.cpp
  desktop/bridge/saved_sql.cpp
  desktop/bridge/engine_adapter.cpp
  desktop/bridge/engine_adapter_assistant.cpp
  desktop/bridge/engine_adapter_events.cpp
  desktop/bridge/engine_adapter_grid_edit.cpp
  desktop/bridge/engine_adapter_values.cpp
  desktop/bridge/engine_adapter_data_files.cpp
  desktop/bridge/engine_adapter_databases.cpp
  desktop/bridge/engine_adapter_graph.cpp
  desktop/bridge/engine_adapter_plan.cpp
  desktop/bridge/engine_adapter_profile_draft.cpp
  desktop/bridge/engine_adapter_profile_folders.cpp
  desktop/bridge/engine_adapter_connection_url.cpp
  desktop/bridge/engine_adapter_connection_import.cpp
  desktop/bridge/engine_adapter_ssh_trust.cpp
  desktop/bridge/engine_adapter_storage.cpp
  desktop/bridge/engine_adapter_table_transfer.cpp
  desktop/bridge/engine_adapter_data_search.cpp
  desktop/models/shortcut_catalog.cpp
  desktop/models/history_label.cpp
  desktop/models/data_search_model.cpp
  desktop/models/related_rows_model.cpp
  desktop/models/row_field_model.cpp
  desktop/models/result_table_model.cpp
  desktop/models/result_table_model_set_value.cpp
  desktop/models/result_table_model_source.cpp
  desktop/models/result_table_model_history.cpp
  desktop/models/result_table_model_json.cpp
  desktop/models/navigator_model.cpp
  desktop/models/value_preview_model.cpp
)
target_include_directories(choscordb-desktop-services PUBLIC desktop)
target_link_libraries(choscordb-desktop-services PUBLIC
  choscordb-design-system Qt6::Concurrent choscordb-rust)
add_dependencies(choscordb-desktop-services cargo-build_choscordb_bridge)

choscordb_add_library(choscordb-widgets
  desktop/widgets/object_erd_widget.cpp
  desktop/widgets/editor_completion/editor_completion.cpp
  desktop/widgets/preferences_dialog/preferences_assistants.cpp
  desktop/widgets/preferences_dialog/preferences_dialog.cpp
  desktop/widgets/search_panel/search_panel.cpp
  desktop/widgets/filter_field/filter_field.cpp
  desktop/widgets/row_panel/field_table.cpp
  desktop/widgets/row_panel/related_rows_view.cpp
  desktop/widgets/row_panel/row_panel.cpp
  desktop/widgets/folder_tree/folder_tree.cpp
  desktop/widgets/connection_tree/connection_tree.cpp
  desktop/widgets/saved_sql_tree/saved_sql_tree.cpp
  desktop/widgets/sql_editor/sql_editor.cpp
  desktop/widgets/sql_editor/sql_editor_cursors.cpp
  desktop/bridge/document_io.cpp
  desktop/widgets/value_detail_dialog/value_detail_dialog.cpp
  desktop/widgets/transfer_dialog/transfer_dialog.cpp
  desktop/widgets/export_dialog/export_dialog.cpp
  desktop/widgets/table_export_dialog/table_export_dialog.cpp
  desktop/widgets/table_import_dialog/table_import_dialog.cpp
  desktop/widgets/connection_import_dialog/connection_import_dialog.cpp
  desktop/widgets/backup_dialog/backup_dialog.cpp
  desktop/widgets/migration_dialog/migration_dialog.cpp
  desktop/widgets/table_checklist/table_checklist.cpp
  desktop/widgets/sql_file_dialog/sql_file_dialog.cpp
  desktop/widgets/data_search_dialog/data_search_dialog.cpp
  desktop/widgets/text_prompt_dialog/text_prompt_dialog.cpp
  desktop/widgets/sql_review_dialog/sql_review_dialog.cpp
  desktop/widgets/query_parameters_dialog/query_parameters_dialog.cpp
  desktop/widgets/structure_editor/structure_editor.cpp
  desktop/widgets/structure_editor/structure_grid_editing.cpp
  desktop/widgets/structure_editor_dialog/structure_editor_dialog.cpp
  desktop/widgets/database_action_dialog/database_action_dialog.cpp
  desktop/widgets/value_preview_dialog/value_preview_dialog.cpp
  desktop/widgets/driver_engine/driver_engine_dialog.cpp
  desktop/widgets/driver_engine/driver_engine_status.cpp
  desktop/widgets/profile_dialog/profile_dialog.cpp
  desktop/widgets/profile_dialog/profile_dialog_actions.cpp
  desktop/widgets/profile_dialog/profile_dialog_form.cpp
  desktop/widgets/profile_dialog/profile_dialog_security.cpp
  desktop/widgets/profile_dialog/profile_dialog_ssh_trust.cpp
  desktop/widgets/profile_dialog/ssh_host_key_dialog.cpp
  desktop/widgets/profile_dialog/ssh_private_key_editor.cpp
  desktop/widgets/profile_dialog/profile_dialog_private_key.cpp
  desktop/widgets/profile_dialog/profile_dialog_tabs.cpp
  desktop/widgets/profile_dialog/profile_dialog_tags.cpp
  desktop/widgets/profile_dialog/profile_dialog_url.cpp
  desktop/widgets/profile_dialog/profile_dialog_engine.cpp
  desktop/widgets/profile_dialog/profile_dialog_tls.cpp
)
target_include_directories(choscordb-widgets PUBLIC desktop)
target_include_directories(choscordb-widgets SYSTEM PUBLIC ${QSCINTILLA_INCLUDE_DIR})
target_link_libraries(choscordb-widgets PUBLIC
  choscordb-design-system choscordb-desktop-services ${QSCINTILLA_LIBRARY})
if(WIN32)
  target_compile_definitions(choscordb-widgets PUBLIC QSCINTILLA_DLL)
endif()

choscordb_add_library(choscordb-desktop
  desktop/app/query_settings.cpp
  desktop/app/assistant_questions.cpp
  desktop/app/editor_preferences.cpp
  desktop/app/main_window.cpp
  desktop/app/error_feedback.cpp
  desktop/app/query_workspace_feedback.cpp
  desktop/app/main_window_feedback.cpp
  desktop/app/main_window_diagnostics.cpp
  desktop/app/main_window_browse.cpp
  desktop/app/main_window_data_files.cpp
  desktop/app/main_window_databases.cpp
  desktop/app/main_window_quick_search.cpp
  desktop/app/main_window_ui.cpp
  desktop/app/main_window_sql_actions.cpp
  desktop/app/main_window_shortcuts.cpp
  desktop/app/window_areas.cpp
  desktop/app/main_window_menus.cpp
  desktop/app/main_window_edit_commands.cpp
  desktop/app/main_window_ui_pins.cpp
  desktop/app/main_window_ui_connection.cpp
  desktop/app/main_window_workspace.cpp
  desktop/app/main_window_saved_sql.cpp
  desktop/app/main_window_connection_folders.cpp
  desktop/app/main_window_history.cpp
  desktop/app/main_window_lifecycle.cpp
  desktop/app/main_window_navigator.cpp
  desktop/app/main_window_object_actions.cpp
  desktop/bridge/pin_store.cpp
  desktop/app/pinned_tree_model.cpp
  desktop/app/main_window_pins.cpp
  desktop/app/workspace_recovery.cpp
  desktop/app/query_workspace.cpp
  desktop/app/query_workspace_copy.cpp
  desktop/app/query_workspace_sql_edit.cpp
  desktop/app/query_workspace_safety.cpp
  desktop/app/query_workspace_database_switch.cpp
  desktop/app/query_workspace_grid_commands.cpp
  desktop/app/query_workspace_edit.cpp
  desktop/app/query_workspace_cell_edit.cpp
  desktop/app/query_workspace_json.cpp
  desktop/app/query_workspace_explain.cpp
  desktop/app/query_workspace_parameters.cpp
  desktop/app/query_workspace_sql_file.cpp
  desktop/app/query_workspace_events.cpp
  desktop/app/query_workspace_lifecycle.cpp
  desktop/app/query_workspace_view.cpp
  desktop/app/query_workspace_row_panel.cpp
  desktop/app/related_rows_controller.cpp
  desktop/app/query_workspace_columns.cpp
  desktop/app/query_workspace_set_value.cpp
  desktop/app/query_workspace_statements.cpp
  desktop/app/result_filter_bar.cpp
  desktop/app/result_pane.cpp
  desktop/app/object_data_workspace.cpp
  desktop/app/object_explorer.cpp
  desktop/app/object_pane_tabs.cpp
  desktop/app/object_structure_mode.cpp
  desktop/bridge/object_action_sql.cpp
  desktop/app/navigator_controller.cpp
  desktop/app/navigator_controller_search.cpp
)
target_link_libraries(choscordb-desktop PUBLIC choscordb-widgets choscordb-diagnostics)
if(APPLE)
  enable_language(OBJCXX)
  target_sources(choscordb-desktop PRIVATE desktop/app/macos_title_bar.mm)
  _choscordb_register_first_party_target(choscordb-desktop desktop/app/macos_title_bar.mm)
  target_link_libraries(choscordb-desktop PRIVATE "-framework AppKit")
endif()

if(BUILD_TESTING)
  choscordb_add_library(choscordb-preview
    desktop/tools/preview/preview_window.cpp
    desktop/tools/preview/preview_capture.cpp
    desktop/tools/preview/preview_standard.cpp
    desktop/tools/preview/preview_states.cpp
    desktop/tools/preview/preview_dialogs.cpp
  )
  target_link_libraries(choscordb-preview PUBLIC choscordb-design-system PRIVATE choscordb-rust Qt6::Concurrent)
  target_link_libraries(choscordb-desktop PUBLIC choscordb-preview)
  target_compile_definitions(choscordb-desktop PRIVATE CHOSCORDB_DEVELOPMENT_PREVIEW)
endif()
