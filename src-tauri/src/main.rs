#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    agent_trace::app()
        .run(tauri::generate_context!())
        .expect("AgentTrace could not start");
}
