//! BL2_MMO fork (decision 2026-12-14-24): natives whose completion the game delivers later (a delegate the engine
//! calls on a following frame) queue it here; the world's frame runs the queue once, before the UI movies' tick.
//! AI-assisted (Claude Code).

use ow_vm::api::Vm;
use ow_vm::error::VmError;

type Job = Box<dyn FnOnce(&mut Vm) -> Result<(), VmError>>;

/// The queued completions.
#[derive(Default)]
pub struct Deferred(pub Vec<Job>);

/// Queues `job` for the next frame.
pub fn later(vm: &mut Vm, job: impl FnOnce(&mut Vm) -> Result<(), VmError> + 'static) -> Result<(), VmError> {
    if vm.service::<Deferred>().is_none() {
        vm.add_service(Deferred::default())?;
    }
    if let Some(d) = vm.service::<Deferred>() {
        d.borrow_mut().0.push(Box::new(job));
    }
    Ok(())
}

/// Runs the jobs queued before this call (ones they queue wait for the next frame); the first error is returned
/// after all have run.
pub fn run(vm: &mut Vm) -> Result<(), VmError> {
    let Some(d) = vm.service::<Deferred>() else { return Ok(()) };
    let jobs: Vec<Job> = std::mem::take(&mut d.borrow_mut().0);
    if !jobs.is_empty() && std::env::var_os("OW_MENU_TRACE").is_some() {
        eprintln!("deferred: running {} completion(s)", jobs.len());
    }
    let mut first = Ok(());
    for job in jobs {
        if let Err(e) = job(vm) {
            if std::env::var_os("OW_MENU_TRACE").is_some() {
                eprintln!("deferred completion stopped: {}", e.to_string().lines().next().unwrap_or_default());
            }
            if first.is_ok() {
                first = Err(e);
            }
        }
    }
    first
}
