use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::anyhow;
use tokio::sync::watch;
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult, ServiceStatusHandle},
    service_dispatcher,
};

const SERVICE_NAME: &str = "PromptFerry";
const SERVICE_WAIT_HINT: Duration = Duration::from_secs(150);

static SERVICE_PROCESS: AtomicBool = AtomicBool::new(false);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static SHUTDOWN: OnceLock<watch::Sender<bool>> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

fn shutdown_sender() -> &'static watch::Sender<bool> {
    SHUTDOWN.get_or_init(|| watch::channel(false).0)
}

pub(crate) fn is_service_process() -> bool {
    SERVICE_PROCESS.load(Ordering::SeqCst)
}

pub(crate) fn request_shutdown() {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
    shutdown_sender().send_replace(true);
}

pub(crate) async fn wait_for_shutdown() {
    let mut receiver = shutdown_sender().subscribe();
    while !*receiver.borrow_and_update() {
        if receiver.changed().await.is_err() {
            break;
        }
    }
}

pub fn run() -> anyhow::Result<()> {
    SERVICE_PROCESS.store(true, Ordering::SeqCst);
    crate::runtime_env::configure_windows_service_environment()?;
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .map_err(|error| anyhow!("failed to start Windows service dispatcher: {error}"))
}

fn service_main(_arguments: Vec<OsString>) {
    if let Err(error) = run_service() {
        tracing::error!(%error, "Prompt Ferry Windows service failed");
    }
}

fn report_status(
    handle: &ServiceStatusHandle,
    state: ServiceState,
    controls: ServiceControlAccept,
    exit_code: ServiceExitCode,
    checkpoint: u32,
    wait_hint: Duration,
) -> anyhow::Result<()> {
    handle
        .set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: controls,
            exit_code,
            checkpoint,
            wait_hint,
            process_id: None,
        })
        .map_err(|error| anyhow!("failed to report Windows service status: {error}"))
}

fn mark_running(status_slot: &Mutex<Option<ServiceStatusHandle>>) -> anyhow::Result<bool> {
    let guard = status_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if STOP_REQUESTED.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let handle = guard
        .as_ref()
        .ok_or_else(|| anyhow!("Windows service status handle is not available"))?;
    report_status(
        handle,
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        ServiceExitCode::NO_ERROR,
        0,
        Duration::ZERO,
    )?;
    Ok(true)
}

fn run_node_service(status_slot: &Mutex<Option<ServiceStatusHandle>>) -> anyhow::Result<()> {
    let config = crate::config::read_node_config()?;
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| anyhow!("failed to install rustls crypto provider"))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    if !mark_running(status_slot)? {
        runtime.shutdown_timeout(Duration::from_secs(5));
        return Ok(());
    }
    let outcome = runtime.block_on(crate::worker::run_node(config, false));
    runtime.shutdown_timeout(Duration::from_secs(5));
    outcome
}

fn run_service() -> anyhow::Result<()> {
    crate::app::init_logging("info");
    let status_slot: Arc<Mutex<Option<ServiceStatusHandle>>> = Arc::new(Mutex::new(None));
    let handler_slot = status_slot.clone();
    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop | ServiceControl::Shutdown => {
                request_shutdown();
                let guard = handler_slot
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(handle) = *guard {
                    let _ = handle.set_service_status(ServiceStatus {
                        service_type: ServiceType::OWN_PROCESS,
                        current_state: ServiceState::StopPending,
                        controls_accepted: ServiceControlAccept::empty(),
                        exit_code: ServiceExitCode::NO_ERROR,
                        checkpoint: 1,
                        wait_hint: SERVICE_WAIT_HINT,
                        process_id: None,
                    });
                }
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };
    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)
        .map_err(|error| anyhow!("failed to register Windows service control handler: {error}"))?;
    *status_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(status_handle);
    report_status(
        &status_handle,
        ServiceState::StartPending,
        ServiceControlAccept::empty(),
        ServiceExitCode::NO_ERROR,
        1,
        Duration::from_secs(30),
    )?;
    let outcome = run_node_service(&status_slot);
    let exit_code = match &outcome {
        Ok(()) => ServiceExitCode::NO_ERROR,
        Err(_) => ServiceExitCode::ServiceSpecific(1),
    };
    let _ = report_status(
        &status_handle,
        ServiceState::Stopped,
        ServiceControlAccept::empty(),
        exit_code,
        0,
        Duration::ZERO,
    );
    outcome
}
