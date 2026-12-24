//! The scan threads take only what the CPU has left.

/// The calling thread only gets CPU time nothing else wants (Linux `SCHED_IDLE`). A game still
/// stuttered during a scan with that alone, so the scan is paced as well (see `pace`). Only the
/// scan thread; the rest of the agent (live connection, backing up after a game) keeps the
/// service's priority.
pub(super) fn only_when_idle() {
    #[cfg(target_os = "linux")]
    {
        let param = libc::sched_param { sched_priority: 0 };
        // SAFETY: changes only the calling thread's policy; lowering it needs no privileges.
        if unsafe { libc::sched_setscheduler(0, libc::SCHED_IDLE, &param) } != 0 {
            tracing::debug!(
                "scan threads keep their priority: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_scan_threads_only_take_idle_cpu() {
        let policy = std::thread::spawn(|| {
            only_when_idle();
            // SAFETY: reads the calling thread's policy.
            unsafe { libc::sched_getscheduler(0) }
        })
        .join()
        .unwrap();
        assert_eq!(policy, libc::SCHED_IDLE);
    }
}
