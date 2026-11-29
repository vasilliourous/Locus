#![allow(non_snake_case)]
#![recursion_limit = "512"]
// ── Test-code lint scoping ──
//
// The workspace lints (Cargo.toml `[workspace.lints.clippy]`) deny `panic` and
// warn on `expect_used`/`unwrap_used`, because those are the wrong tools in
// production code. In a TEST they are the right tools: `panic!("expected X, got
// {other:?}")` is exactly how you assert a match arm that should be
// unreachable, and `expect(...)` on a fixture is clearer than threading a
// Result through a test.
//
// Scoping the exemption to `cfg(test)` is the point: it keeps the guarantee
// where it matters (production) instead of either (a) leaving the crate
// permanently red, which is how a lint gate stops being read at all, or
// (b) loosening the lint for production too.
//
// `allow` rather than `expect` deliberately: these lints fire ONLY in test
// code today, and `expect` would fail the build if a later refactor moved one
// into production — the opposite of what this is for.
#![cfg_attr(
    test,
    allow(
        clippy::panic,
        clippy::expect_used,
        clippy::unwrap_used,
        clippy::cognitive_complexity,
    )
)]

pub mod chrysalis;
mod cmd;
pub mod config;
mod constants;
mod core;
mod enhance;
mod feat;
mod module;
mod process;
pub mod utils;

use crate::constants::files;
use crate::{
    core::handle,
    process::AsyncHandler,
    utils::{resolve, server},
};
use anyhow::Result;
use clash_verge_logging::{Type, logging};
use once_cell::sync::OnceCell;
use tauri::{AppHandle, Manager as _};

pub static APP_HANDLE: OnceCell<AppHandle> = OnceCell::new();
/// Application initialization helper functions
mod app_init {
    use super::{AsyncHandler, Result, Type, cmd, files, logging, server};
    // Imported here, not at the outer scope: a `use` in the parent module is not
    // in scope inside a nested one, and this reference is cfg-gated to macOS, so
    // a Linux or Windows build never notices the mistake.
    #[cfg(target_os = "macos")]
    use tauri_plugin_autostart::MacosLauncher;

    /// Initialize singleton monitoring for other instances
    pub fn init_singleton_check() -> Result<server::SingletonDisposition> {
        AsyncHandler::block_on(async move {
            logging!(debug, Type::Setup, "开始检查单例实例...");
            server::check_singleton().await
        })
    }

    /// Setup plugins for the Tauri builder
    pub fn setup_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
        #[allow(unused_mut)]
        let mut builder = builder
            .plugin(tauri_plugin_clash_verge_sysinfo::init())
            .plugin(tauri_plugin_notification::init())
            .plugin(tauri_plugin_clipboard_manager::init())
            .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_global_shortcut::Builder::new().build())
            .plugin(tauri_plugin_fs::init())
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_shell::init())
            .plugin(tauri_plugin_opener::init())
            .plugin(tauri_plugin_http::init())
            // The updater, registered at last.
            //
            // It was a declared dependency used by `chrysalis::update::install`, but
            // never registered here — so `app.updater_builder()` would have
            // failed at runtime on the one code path that reaches it, and no
            // amount of `cargo check` could see it. That is the second half of
            // "the updater does not work": the first half is that nothing ever
            // called it.
            //
            // Deliberately `.build()` with no arguments. The pubkey and the
            // Windows install mode live in `tauri.conf.json` under
            // `plugins.updater`, and the plugin reads them from there; passing
            // them here as well would create a second copy that can silently
            // disagree with the one the release pipeline signs against.
            .plugin(tauri_plugin_updater::Builder::new().build())
            .plugin(
                tauri_plugin_mihomo::Builder::new()
                    .protocol(tauri_plugin_mihomo::models::Protocol::LocalSocket)
                    .socket_path(crate::config::IClashTemp::guard_external_controller_ipc())
                    .build(),
            );

        // Devtools plugin only in debug mode with feature tauri-dev
        // to avoid duplicated registering of logger since the devtools plugin also registers a logger
        #[cfg(all(debug_assertions, not(feature = "tokio-trace"), feature = "tauri-dev"))]
        {
            builder = builder.plugin(tauri_plugin_devtools::init());
        }
        builder
    }

    /// Setup autostart plugin
    pub fn setup_autostart(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(target_os = "macos")]
        let mut auto_start_plugin_builder = tauri_plugin_autostart::Builder::new();
        #[cfg(not(target_os = "macos"))]
        let auto_start_plugin_builder = tauri_plugin_autostart::Builder::new();

        #[cfg(target_os = "macos")]
        {
            auto_start_plugin_builder = auto_start_plugin_builder
                .macos_launcher(MacosLauncher::LaunchAgent)
                .app_name(&app.config().identifier);
        }
        app.handle().plugin(auto_start_plugin_builder.build())?;
        Ok(())
    }

    /// Setup window state management
    pub fn setup_window_state(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
        logging!(debug, Type::Setup, "初始化窗口状态管理...");
        let window_state_plugin = tauri_plugin_window_state::Builder::new()
            .with_filename(files::WINDOW_STATE)
            .with_state_flags(tauri_plugin_window_state::StateFlags::default())
            .build();
        app.handle().plugin(window_state_plugin)?;
        Ok(())
    }

    pub fn generate_handlers() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
        tauri::generate_handler![
            tauri_plugin_clash_verge_sysinfo::commands::get_system_info,
            tauri_plugin_clash_verge_sysinfo::commands::get_app_uptime,
            tauri_plugin_clash_verge_sysinfo::commands::export_diagnostic_info,
            cmd::probe_listener,
            cmd::save_proxy_ports,
            cmd::get_sys_proxy,
            cmd::get_auto_proxy,
            cmd::get_embedded_server_port,
            cmd::open_app_dir,
            cmd::open_logs_dir,
            cmd::open_core_dir,
            cmd::get_network_interfaces,
            cmd::get_system_hostname,
            cmd::restart_app,
            cmd::restart_core,
            cmd::upgrade_clash_core,
            cmd::get_runtime_state,
            cmd::get_pending_failures,
            cmd::chrysalis_js_log,
            cmd::entry_lightweight_mode,
            cmd::install_service,
            cmd::uninstall_service,
            cmd::reinstall_service,
            cmd::repair_service,
            cmd::sync_runtime_providers,
            cmd::get_clash_info,
            cmd::patch_clash_config,
            cmd::patch_clash_mode,
            cmd::get_clash_mode,
            cmd::change_clash_core,
            cmd::get_runtime_config,
            cmd::get_proxy_view,
            cmd::get_runtime_yaml,
            cmd::get_runtime_logs,
            cmd::get_runtime_proxy_chain_config,
            cmd::update_proxy_chain_config_in_runtime,
            cmd::invoke_uwp_tool,
            cmd::copy_clash_env,
            cmd::sync_tray_proxy_selection,
            cmd::record_selected_node,
            cmd::forget_selected_node,
            cmd::save_dns_config,
            cmd::apply_dns_config,
            cmd::set_dns_override,
            cmd::take_dns_override_notice,
            cmd::take_service_repair_notice,
            cmd::take_discarded_keys_notice,
            cmd::get_dns_config_content,
            cmd::validate_dns_config,
            cmd::get_clash_logs,
            cmd::chrysalis_status,
            cmd::chrysalis_validate_code,
            cmd::chrysalis_check_code,
            cmd::chrysalis_activate,
            cmd::chrysalis_connect,
            cmd::chrysalis_cancel_connect,
            cmd::chrysalis_disconnect,
            cmd::chrysalis_hub_url,
            cmd::chrysalis_check_subscription,
            cmd::chrysalis_sign_out,
            cmd::chrysalis_probe,
            cmd::chrysalis_update_staging_dir,
            cmd::chrysalis_update_status,
            cmd::chrysalis_install_update,
            cmd::chrysalis_dismiss_update,
            cmd::get_verge_config,
            cmd::patch_verge_config,
            cmd::test_delay,
            cmd::get_app_dir,
            cmd::copy_icon_file,
            cmd::download_icon_cache,
            cmd::open_devtools,
            cmd::exit_app,
            cmd::get_network_interfaces_info,
            cmd::get_profiles,
            cmd::enhance_profiles,
            cmd::patch_profiles_config,
            cmd::patch_profile,
            cmd::update_profile,
            cmd::get_next_update_time,
            cmd::create_local_backup,
            cmd::list_local_backup,
            cmd::delete_local_backup,
            cmd::restore_local_backup,
            cmd::import_local_backup,
            cmd::export_local_backup,
            cmd::create_webdav_backup,
            cmd::save_webdav_config,
            cmd::list_webdav_backup,
            cmd::delete_webdav_backup,
            cmd::restore_webdav_backup,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupAction {
    Continue,
    ExitSuccess,
    ExitFailure,
}

fn handle_singleton_startup(
    result: Result<server::SingletonDisposition>,
    report_error: impl FnOnce(&anyhow::Error),
) -> StartupAction {
    match result {
        Ok(server::SingletonDisposition::Primary) => StartupAction::Continue,
        Ok(server::SingletonDisposition::Secondary) => StartupAction::ExitSuccess,
        Err(error) => {
            report_error(&error);
            StartupAction::ExitFailure
        }
    }
}

pub fn run() -> std::process::ExitCode {
    #[cfg(all(target_os = "macos", not(debug_assertions), not(test), not(feature = "verge-dev")))]
    if utils::macos_launch_guard::enforce_before_initialization() == utils::macos_launch_guard::LaunchDisposition::Exit
    {
        return std::process::ExitCode::SUCCESS;
    }

    // Adopts a pre-Chrysalis data directory on the first launch under this identity.
    //
    // MUST run before anything can touch the app data root: the Windows owner
    // repair below, the singleton check (which opens a lock file in it), and the
    // logger all resolve paths through it. Running after any of those would mean
    // operating on the new root before the old contents moved into it.
    match utils::dirs::migrate_legacy_app_data_dir() {
        Ok(Some(adoption)) => {
            // The logger is not installed yet, so this is recorded on stderr only.
            //
            // **This is the WHOLE of the user-visible surface today, and it is not
            // in the app.** An earlier revision of this comment claimed the state
            // was "carried to the Account page as `InstallStage::AdoptedAside`" —
            // no such stage exists (`chrysalis/update/install.rs` has no adoption
            // variant), so that was a requirement described as met when it was not.
            // Making these declining states visible in the UI needs a new status
            // field on the frozen `ChrysalisStatus` wire struct; until then the
            // honest statement is "stderr, before the logger exists" — see
            // `client/docs/IDENTITY-MIGRATION.md` §2.1.
            if adoption.is_side_adoption() {
                eprintln!(
                    "[chrysalis] WARNING: a pre-Chrysalis data directory was moved aside because \
                     this app already had one: {}. If the activation code is missing, it is in the \
                     directory named above.",
                    adoption.describe()
                );
            } else {
                eprintln!(
                    "[chrysalis] adopted pre-Chrysalis application data from {}",
                    adoption.describe()
                );
            }
        }
        Ok(None) => {}
        Err(error) => {
            // Deliberately non-fatal: a failed adoption must not stop the app
            // from starting. The user gets an empty profile set and re-activates,
            // and the original directory is left untouched for a manual move —
            // which is strictly better than refusing to launch. What is NOT
            // acceptable is it being invisible, so the message names the
            // consequence rather than only the errno.
            eprintln!(
                "[chrysalis] WARNING: pre-Chrysalis application data was NOT adopted, so this \
                 device may start without its activation code: {error:#}"
            );
        }
    }

    // Runs before the singleton check, which is the first thing to open a file in that directory.
    //
    // The log call is written fully qualified rather than as the bare `logging!`
    // used elsewhere in this file. This branch is `#[cfg(windows)]`, so only a
    // Windows target ever expands it — a name-resolution mistake here is
    // invisible to every other platform, and this call was the one that failed
    // the Windows build while Linux and macOS stayed green. Fully qualifying it
    // removes the question of which `logging` is in scope at this point.
    #[cfg(windows)]
    if let Err(error) =
        utils::dirs::preinit_app_data_dir().and_then(|root| core::owner_identity::repair_app_data_root_owner(&root))
    {
        // The logger is installed later in setup(), so this would otherwise be lost.
        eprintln!("[chrysalis] 应用数据目录所有权修复失败: {error:#}");
        clash_verge_logging::logging!(
            error,
            clash_verge_logging::Type::Setup,
            "应用数据目录所有权修复失败: {error:#}"
        );
    }

    match handle_singleton_startup(app_init::init_singleton_check(), utils::startup::report_error) {
        StartupAction::Continue => {}
        StartupAction::ExitSuccess => return std::process::ExitCode::SUCCESS,
        StartupAction::ExitFailure => return std::process::ExitCode::FAILURE,
    }

    #[cfg(target_os = "linux")]
    utils::linux::workarounds::apply_nvidia_dmabuf_renderer_workaround();
    #[cfg(target_os = "linux")]
    utils::linux::workarounds::apply_wayland_webkit_fix();

    let builder = app_init::setup_plugins(tauri::Builder::default())
        .setup(|app| {
            // Logger may not be ready yet, so mirror setup panics to stderr.
            fn log_setup_panic(stage: &str, panic: Box<dyn std::any::Any + Send>) {
                let msg = panic
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic payload".to_string());
                eprintln!("[chrysalis] panic during app setup ({stage}), continuing in degraded mode: {msg}");
                logging!(
                    error,
                    Type::Setup,
                    "setup 阶段 panic（{}）—— 降级继续启动: {}",
                    stage,
                    msg
                );
            }

            // Prevent setup panics from aborting across macOS applicationDidFinishLaunching.
            // Keep pre-init separate so window/core/tray startup is still scheduled after a panic.
            if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[allow(clippy::expect_used)]
                APP_HANDLE
                    .set(app.app_handle().clone())
                    .expect("failed to set global app handle");

                if let Err(e) = resolve::init_work_dir_and_logger() {
                    logging!(error, Type::Setup, "Failed to init work dir/logger: {e:#}");
                }

                // Install a process-wide panic hook now that the logger exists.
                //
                // Without this, a panic inside an async Tauri command is
                // swallowed: the task dies, the IPC call never resolves, and the
                // UI is left showing a spinner over a process that is on its way
                // out. That is exactly how a crash in the update downloader
                // presented — "the downloader spins at 0% then the app dies",
                // with nothing in the log to say why. A panic hook turns the
                // next one into a stack trace in the file the student can send.
                {
                    let previous = std::panic::take_hook();
                    std::panic::set_hook(Box::new(move |info| {
                        // Log first: the default hook prints to stderr, which is
                        // lost on a packaged GUI build.
                        logging!(
                            error,
                            Type::Setup,
                            "[chrysalis] PANIC: {info}\n(if you are reading this from a bug report, \
                             include this line and the lines above it)"
                        );
                        previous(info);
                    }));
                }

                logging!(debug, Type::Setup, "开始应用初始化...");

                // Report the capability this build shipped WITHOUT, once, before
                // anything else can fail.
                //
                // A release built with no bootstrap key cannot use the activation
                // tunnel — the one transport that works on a network blocking the
                // hub by name — and nothing else in the product said so. Three
                // releases went out keyless while every check stayed green, and
                // the student's only evidence was "the tunnel never triggers".
                // This line is the evidence, in the file a support report carries.
                let stamp = crate::chrysalis::activation_tunnel::build_stamp();
                if crate::chrysalis::activation_tunnel::activation_tunnel_available() {
                    logging!(info, Type::Setup, "[chrysalis] {stamp}");
                } else {
                    logging!(warn, Type::Setup, "[chrysalis] {stamp}");
                }

                // Warm the maintenance tunnel in the background.
                //
                // Started here rather than lazily at the first hub call so the
                // engine is already listening by the time a student submits a
                // code: the point of the tunnel is that it is THERE when the
                // direct route fails, and starting it on demand would spend the
                // 60 MB sidecar load at exactly the moment the screen is waiting.
                //
                // Nothing routes through it yet — `hub_client_for` decides that
                // per call, and this session has not seen a failure.
                // Driven through the supervisor, not `warm_maintenance` directly
                // (2026-11-19). Calling `warm_maintenance` here bypassed the state
                // machine entirely: the engine could be started without the
                // supervisor ever entering `Carrying`, so the first poll saw
                // `Warming` with an engine already up. `supervise(false)` is the
                // honest description of what is known at startup — nothing has been
                // proven yet — and it starts the engine because that is what
                // `Warming` does.
                AsyncHandler::spawn(|| async {
                    crate::chrysalis::activation_tunnel::supervise(false).await;
                });

                if let Err(e) = app_init::setup_autostart(app) {
                    logging!(error, Type::Setup, "Failed to setup autostart: {}", e);
                }

                if let Err(e) = app_init::setup_window_state(app) {
                    logging!(error, Type::Setup, "Failed to setup window state: {}", e);
                }
            })) {
                log_setup_panic("pre-init", panic);
            }

            // Always attempt the startup stage, even if pre-init degraded.
            if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                resolve::resolve_setup_async();
                resolve::resolve_setup_sync();
                resolve::init_signal();
            })) {
                log_setup_panic("window-core", panic);
            }

            Ok(())
        })
        .invoke_handler(app_init::generate_handlers());

    // macOS 内存压力下 WKWebView 渲染进程可能被系统终止（表现为白屏），
    // 注册恢复钩子：清理孤儿 WebSocket 订阅防止内存泄漏；窗口可见时立即 reload
    // 恢复页面，不可见时延迟到用户下次打开窗口再 reload。
    #[cfg(target_os = "macos")]
    let builder = builder.on_web_content_process_terminate(resolve::window::on_web_content_process_terminated);

    mod event_handlers {
        #[cfg(target_os = "macos")]
        use crate::module::lightweight;
        use crate::utils::window_manager::WindowManager;
        use crate::{
            config::Config,
            core::{self, handle, hotkey},
            process::AsyncHandler,
        };
        use clash_verge_logging::{Type, logging};
        use tauri::AppHandle;
        #[cfg(target_os = "macos")]
        use tauri::Manager as _;

        pub fn handle_ready_resumed(_app_handle: &AppHandle) {
            if handle::Handle::global().is_exiting() {
                logging!(debug, Type::System, "应用正在退出，跳过处理");
                return;
            }

            logging!(info, Type::System, "应用就绪");
            crate::utils::server::set_commands_ready();

            #[cfg(target_os = "macos")]
            if let Some(window) = _app_handle.get_webview_window("main") {
                let _ = window.set_title("Chrysalis");
            }
        }

        #[cfg(target_os = "macos")]
        pub async fn handle_reopen(has_visible_windows: bool) {
            if lightweight::is_in_lightweight_mode() {
                lightweight::exit_lightweight_mode().await;
                return;
            }

            if !has_visible_windows {
                handle::Handle::global().set_activation_policy_regular();
                let _ = WindowManager::show_main_window().await;
            }
        }

        pub fn handle_window_close(api: &tauri::WindowEvent) {
            #[cfg(target_os = "macos")]
            handle::Handle::global().set_activation_policy_accessory();

            if core::handle::Handle::global().is_exiting() {
                return;
            }

            if let tauri::WindowEvent::CloseRequested { api, .. } = api {
                api.prevent_close();
                if let Some(window) = WindowManager::get_main_window() {
                    let _ = window.hide();
                }
            }
        }

        pub fn handle_window_focus(focused: bool) {
            AsyncHandler::spawn(move || async move {
                let is_enable_global_hotkey = Config::verge().await.data_arc().enable_global_hotkey.unwrap_or(true);

                if focused {
                    #[cfg(target_os = "macos")]
                    {
                        use crate::core::hotkey::SystemHotkey;
                        let _ = hotkey::Hotkey::global()
                            .register_system_hotkey(SystemHotkey::CmdQ)
                            .await;
                        let _ = hotkey::Hotkey::global()
                            .register_system_hotkey(SystemHotkey::CmdW)
                            .await;
                    }
                    if !is_enable_global_hotkey {
                        let _ = hotkey::Hotkey::global().init(false).await;
                    }
                    return;
                }

                #[cfg(target_os = "macos")]
                {
                    use crate::core::hotkey::SystemHotkey;
                    let _ = hotkey::Hotkey::global().unregister_system_hotkey(SystemHotkey::CmdQ);
                    let _ = hotkey::Hotkey::global().unregister_system_hotkey(SystemHotkey::CmdW);
                }

                if !is_enable_global_hotkey {
                    let _ = hotkey::Hotkey::global().reset();
                }
            });
        }

        #[cfg(target_os = "macos")]
        pub fn handle_window_destroyed() {
            use crate::core::hotkey::SystemHotkey;
            AsyncHandler::spawn(move || async move {
                let _ = hotkey::Hotkey::global().unregister_system_hotkey(SystemHotkey::CmdQ);
                let _ = hotkey::Hotkey::global().unregister_system_hotkey(SystemHotkey::CmdW);
                let is_enable_global_hotkey = Config::verge().await.data_arc().enable_global_hotkey.unwrap_or(true);
                if !is_enable_global_hotkey {
                    let _ = hotkey::Hotkey::global().reset();
                }
            });
        }
    }

    #[cfg(feature = "clippy")]
    let context = tauri::test::mock_context(tauri::test::noop_assets());
    #[cfg(feature = "clippy")]
    let app = builder.build(context).unwrap_or_else(|e| {
        logging!(error, Type::Setup, "Failed to build Tauri application: {}", e);
        std::process::exit(1);
    });

    #[cfg(not(feature = "clippy"))]
    let app = builder.build(tauri::generate_context!()).unwrap_or_else(|e| {
        logging!(error, Type::Setup, "Failed to build Tauri application: {}", e);
        std::process::exit(1);
    });

    app.run(|app_handle, e| match e {
        tauri::RunEvent::Ready | tauri::RunEvent::Resumed => {
            if core::handle::Handle::global().is_exiting() {
                return;
            }
            event_handlers::handle_ready_resumed(app_handle);
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen {
            has_visible_windows, ..
        } => {
            if core::handle::Handle::global().is_exiting() {
                return;
            }
            AsyncHandler::spawn(move || async move {
                event_handlers::handle_reopen(has_visible_windows).await;
            });
        }
        tauri::RunEvent::Exit => AsyncHandler::block_on(async {
            // Windows session ending currently reaches Tao as WM_ENDSESSION and
            // destroys the loop without a preventable ExitRequested event.
            if !handle::Handle::global().is_exiting() {
                handle::Handle::global().set_is_exiting();
                let cleanup_result = feat::clean_session_ending_best_effort().await;
                logging!(
                    info,
                    Type::System,
                    "Unpreventable session-ending best-effort cleanup returned - core stopped: {}, all cleanup successful: {}",
                    cleanup_result.core_stopped,
                    cleanup_result.all_success
                );
            }
            logging!(info, Type::System, "Application exited");
            crate::core::logger::Logger::global().flush_logs();
        }),
        #[allow(unused_variables)]
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            if module::lightweight::is_in_lightweight_mode() && !handle::Handle::global().is_exiting() {
                api.prevent_exit();
            } else if code.is_none() {
                api.prevent_exit();
                if !handle::Handle::global().is_exiting() {
                    AsyncHandler::block_on(async {
                        feat::quit().await;
                    });
                }
            }
        }
        tauri::RunEvent::WindowEvent { label, event, .. } if label == "main" => match event {
            tauri::WindowEvent::CloseRequested { .. } => {
                event_handlers::handle_window_close(&event);
            }
            tauri::WindowEvent::Focused(focused) => {
                // 兜底：原生取消最小化只触发 Focused、不走 activate_window（macOS）
                #[cfg(target_os = "macos")]
                if focused {
                    crate::utils::resolve::window::reload_main_window_if_needed();
                }
                event_handlers::handle_window_focus(focused);
            }
            #[cfg(target_os = "macos")]
            tauri::WindowEvent::Destroyed => {
                event_handlers::handle_window_destroyed();
            }
            _ => {}
        },
        _ => {}
    });
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod startup_tests {
    use super::{StartupAction, handle_singleton_startup};
    use crate::utils::server::SingletonDisposition;
    use std::cell::Cell;

    #[test]
    fn secondary_instance_exits_quietly_and_successfully() {
        let reported = Cell::new(false);
        let action = handle_singleton_startup(Ok(SingletonDisposition::Secondary), |_| reported.set(true));

        assert_eq!(action, StartupAction::ExitSuccess);
        assert!(!reported.get());
    }

    #[test]
    fn fatal_singleton_error_is_reported_and_fails_startup() {
        let reported = Cell::new(false);
        let action = handle_singleton_startup(Err(anyhow::anyhow!("listener failed")), |_| reported.set(true));

        assert_eq!(action, StartupAction::ExitFailure);
        assert!(reported.get());
    }
}
