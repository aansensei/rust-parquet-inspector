pub mod cells;
pub mod contracts;
pub mod engine;
pub mod json_loader;
pub mod profiler;
pub mod sql_guard;
pub mod sqlite_provider;
pub mod state;

#[cfg(test)]
mod tests;

#[cfg(not(test))]
mod tauri_app {
    use tauri::State;

    use crate::contracts::{
        ColumnProfilesRequest, ColumnProfilesResult, DatasetMetadata, ExportFilteredRequest,
        ExportResult, PageResult, QueryPageRequest, RowCountResult, RowDetailRequest,
        RowDetailResult,
    };
    use crate::engine;
    use crate::profiler;
    use crate::state::AppState;

    fn format_err(op: &str, err: anyhow::Error) -> String {
        format!("{op} failed: {err:#}")
    }

    #[tauri::command]
    async fn load_file(
        state: State<'_, AppState>,
        path: String,
    ) -> Result<DatasetMetadata, String> {
        engine::load_file(&state, path)
            .await
            .map_err(|e| format_err("load_file", e))
    }

    #[tauri::command]
    async fn switch_sqlite_table(
        state: State<'_, AppState>,
        table_name: String,
    ) -> Result<DatasetMetadata, String> {
        engine::switch_sqlite_table(&state, table_name)
            .await
            .map_err(|e| format_err("switch_sqlite_table", e))
    }

    #[tauri::command]
    async fn get_row_count(
        state: State<'_, AppState>,
        generation: u64,
    ) -> Result<RowCountResult, String> {
        engine::get_row_count(&state, generation)
            .await
            .map_err(|e| format_err("get_row_count", e))
    }

    #[tauri::command]
    async fn query_page(
        state: State<'_, AppState>,
        req: QueryPageRequest,
    ) -> Result<PageResult, String> {
        engine::query_page(&state, req)
            .await
            .map_err(|e| format_err("query_page", e))
    }

    #[tauri::command]
    async fn compute_column_profiles(
        state: State<'_, AppState>,
        req: ColumnProfilesRequest,
    ) -> Result<ColumnProfilesResult, String> {
        profiler::compute_profiles(&state, req)
            .await
            .map_err(|e| format_err("compute_column_profiles", e))
    }

    #[tauri::command]
    async fn get_row_detail(
        state: State<'_, AppState>,
        req: RowDetailRequest,
    ) -> Result<RowDetailResult, String> {
        engine::get_row_detail(&state, req)
            .await
            .map_err(|e| format_err("get_row_detail", e))
    }

    #[tauri::command]
    async fn export_filtered(
        state: State<'_, AppState>,
        req: ExportFilteredRequest,
    ) -> Result<ExportResult, String> {
        engine::export_filtered(&state, req)
            .await
            .map_err(|e| format_err("export_filtered", e))
    }

    pub fn run() {
        let app = tauri::Builder::default()
            .plugin(tauri_plugin_dialog::init())
            .manage(AppState::new())
            .invoke_handler(tauri::generate_handler![
                load_file,
                switch_sqlite_table,
                get_row_count,
                query_page,
                compute_column_profiles,
                get_row_detail,
                export_filtered,
            ])
            .run(tauri::generate_context!());

        if let Err(err) = app {
            eprintln!("ChronicleGrid failed to start: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(test))]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri_app::run();
}
