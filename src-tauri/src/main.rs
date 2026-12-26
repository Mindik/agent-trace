#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    agent_trace::app(agent_trace_core::monitor::Monitor::local())
        .run(tauri::generate_context!())
        .expect("AgentTrace could not start");
}
