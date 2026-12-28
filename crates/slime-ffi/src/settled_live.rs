//! Split the idle request into three phases so that neither the client
//! nor a pointer to its mutable handle ever crosses the worker boundary.
use super::{SlimeBuffer, SlimeHandle, success_response};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

pub struct SlimeLiveJob {
    generation: u64,
    worker: Option<SlimeHandle>,
    result: Option<String>,
}

/// # Safety
/// A non-null handle must be readable and exclusively owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slime_live_prepare(handle: *const SlimeHandle) -> *mut SlimeLiveJob {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller guarantees handle lifetime and exclusivity.
        let handle = unsafe { handle.as_ref() }?;
        if !handle.neural_enabled {
            return None;
        }
        #[cfg(feature = "neural")]
        if handle.neural_profile != super::NeuralProfileParameters::HIGH_ACCURACY
            // Preparing a job runs on the input thread. Never wait
            // for the model or another client's request here.
            || super::NEURAL_SERVICE.get()?.try_lock().ok()?.is_none()
        {
            return None;
        }
        let (generation, engine) = handle.engine.prepare_settled_live()?;
        let worker = SlimeHandle {
            engine,
            neural_enabled: true,
            #[cfg(feature = "neural")]
            neural_profile: handle.neural_profile,
        };
        Some(Box::into_raw(Box::new(SlimeLiveJob {
            generation,
            worker: Some(worker),
            result: None,
        })))
    }))
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// The caller must have exclusive access to this live job until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slime_live_run(job: *mut SlimeLiveJob) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: guaranteed by the caller for this invocation.
        let job = unsafe { job.as_mut() }?;
        let mut worker = job.worker.take()?;
        // The candidate search only runs on the detached engine. No Space,
        // selection or learning event reaches the actual input session.
        let _ = super::process_event(&mut worker, slime_core::InputEvent::Space);
        let snapshot = worker.engine.snapshot();
        if snapshot.phase != slime_core::Phase::Converting {
            return None;
        }
        job.result = Some(snapshot.preedit);
        Some(())
    }))
    .is_ok_and(|r| r.is_some())
}

/// # Safety
/// The caller must exclusively own the handle and a completed job.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slime_live_apply(
    handle: *mut SlimeHandle,
    job: *const SlimeLiveJob,
) -> SlimeBuffer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both pointers are valid for the duration of this call.
        let (handle, job) = unsafe { (handle.as_mut()?, job.as_ref()?) };
        let surface = job.result.as_ref()?;
        Some(handle.engine.apply_settled_live(job.generation, surface))
    }));
    SlimeBuffer::from_string(success_response(&result.ok().flatten().unwrap_or_default()))
}

/// # Safety
/// Destroy each non-null job once, after the worker has stopped using it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slime_live_destroy(job: *mut SlimeLiveJob) {
    if !job.is_null() {
        // SAFETY: ownership of the allocation is returned to Rust.
        unsafe {
            drop(Box::from_raw(job));
        }
    }
}
