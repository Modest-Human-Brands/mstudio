//! A few threads shared by work on many files at once. Reading several files
//! together hides the delay of a network drive and uses more of the processor
//! for thumbnails. The number is kept low so the computer stays responsive and
//! a hard disk is not asked to jump around too much.

use std::sync::LazyLock;

use rayon::{ThreadPool, ThreadPoolBuilder};

pub static POOL: LazyLock<ThreadPool> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(2, usize::from);
    ThreadPoolBuilder::new()
        .num_threads((cores / 2).clamp(2, 6))
        .thread_name(|index| format!("files-{index}"))
        .build()
        .expect("file worker threads")
});