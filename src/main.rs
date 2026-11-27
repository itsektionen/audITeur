use std::{
    thread::{sleep, spawn},
    time::Duration,
};

mod audio_chunk;
mod audio_file;
mod audio_thread;
mod effects;

fn main() {
    spawn(|| {
        audio_thread::run();
    });

    sleep(Duration::from_secs(10));
}
