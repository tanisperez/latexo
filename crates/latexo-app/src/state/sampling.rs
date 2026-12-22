//! The sampling thread. It starts before the window, so there are values by its first frame, and
//! opens the slow parts of the machine (the processes, the sensors, the graphics cards) while it
//! already sends samples. sysinfo's GPU handles cannot move between threads, so the sampler lives
//! on this one, not on gpui's executor. Between samples it sleeps.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use latexo_core::{Sample, SystemInfo};
use latexo_sensors::{Capabilities, Part, Sampler, Wants};

use super::monitor::Opening;

/// How often what the machine can read is checked again, in samples.
const CAPABILITIES_EVERY: u64 = 30;
/// The time before the first sample: enough to measure the CPU over it. Only Linux measures it
/// over less than sysinfo's own minimum.
const FIRST_SAMPLE: Duration = if cfg!(target_os = "linux") {
    Duration::from_millis(50)
} else {
    Duration::from_millis(200)
};
/// The least time between two samples, also while the slow parts open.
const OPENING_STEP: Duration = Duration::from_millis(200);

/// What the sampling thread sends.
pub enum Message {
    /// The machine, once, when the sampler opens.
    Info(Box<SystemInfo>),
    /// A sample, with what the machine can read when that was checked, and what is still opening.
    Sample(Box<Sample>, Option<Capabilities>, Opening),
}

/// The sampling thread, from the window's side. Dropping it ends the thread.
pub struct Sampling {
    /// What the thread sends.
    pub messages: Receiver<Message>,
    interval_ms: Arc<AtomicU64>,
    wants: Arc<Mutex<Wants>>,
    thread: Option<Thread>,
}

impl Sampling {
    /// Starts the thread, reading the machine every `interval_secs`.
    pub fn start(interval_secs: f64, wants: Wants) -> Self {
        let (sender, messages) = async_channel::bounded(4);
        let mut sampling = Self {
            messages,
            interval_ms: Arc::new(AtomicU64::new(0)),
            wants: Arc::new(Mutex::new(wants)),
            thread: None,
        };
        sampling.set_interval(interval_secs);
        let (interval, wants) = (sampling.interval_ms.clone(), sampling.wants.clone());
        let spawned = std::thread::Builder::new()
            .name("latexo-sampler".to_string())
            .spawn(move || run(&sender, &interval, &wants));
        match spawned {
            Ok(handle) => sampling.thread = Some(handle.thread().clone()),
            Err(error) => log::error!("could not start the sampling thread: {error}"),
        }
        sampling
    }

    /// Changes how often the machine is read. A change takes the next sample at once.
    pub fn set_interval(&self, secs: f64) {
        let millis = (secs * 1000.0).round() as u64;
        if self.interval_ms.swap(millis, Ordering::Relaxed) != millis {
            log::debug!("reading every {millis} ms");
            self.wake();
        }
    }

    /// Changes what is read. A change takes the next sample at once.
    pub fn set_wants(&self, wants: Wants) {
        let mut current = self.wants.lock().unwrap_or_else(PoisonError::into_inner);
        if *current != wants {
            *current = wants;
            drop(current);
            self.wake();
        }
    }

    fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.unpark();
        }
    }
}

/// Reads the machine and sends the samples, until the window drops the receiver.
fn run(sender: &Sender<Message>, interval: &AtomicU64, wants: &Mutex<Wants>) {
    let mut sampler = match Sampler::new() {
        Ok(sampler) => sampler,
        Err(error) => {
            log::error!("could not read the system information: {error}");
            return;
        }
    };
    let mut previous = Instant::now();
    let info = Message::Info(Box::new(sampler.system_info()));
    if sender.send_blocking(info).is_err() {
        return;
    }
    std::thread::sleep(FIRST_SAMPLE.saturating_sub(previous.elapsed()));
    let mut count = 0u64;
    loop {
        let started = Instant::now();
        let wants = *wants.lock().unwrap_or_else(PoisonError::into_inner);
        let sample = sampler.sample(wants);
        let opening = Opening {
            gpu: wants.gpu && sampler.is_pending(Part::Gpu),
            sensors: wants.needs(Part::Sensors) && sampler.is_pending(Part::Sensors),
        };
        let open = sampler.is_open(wants);
        let capabilities = (open && count.is_multiple_of(CAPABILITIES_EVERY))
            .then(|| sampler.capabilities(&sample));
        count += u64::from(open);
        let message = Message::Sample(Box::new(sample), capabilities, opening);
        if sender.send_blocking(message).is_err() {
            log::debug!("sampling stopped");
            return;
        }
        if open {
            let wait = Duration::from_millis(interval.load(Ordering::Relaxed));
            std::thread::park_timeout(wait.saturating_sub(started.elapsed()));
            // Woken by a change: a rate over less time would be a guess.
            std::thread::sleep(OPENING_STEP.saturating_sub(started.elapsed()));
            continue;
        }
        // The next parts, until it is time for another sample.
        while sampler.open_next(wants).is_some() {
            if previous.elapsed() >= OPENING_STEP {
                break;
            }
        }
        std::thread::sleep(OPENING_STEP.saturating_sub(started.elapsed()));
        previous = Instant::now();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn samples_come_while_the_slow_parts_open() {
        let sampling = Sampling::start(0.05, Wants::default());
        assert!(matches!(
            sampling.messages.recv_blocking().unwrap(),
            Message::Info(_)
        ));
        let Message::Sample(first, capabilities, opening) =
            sampling.messages.recv_blocking().unwrap()
        else {
            panic!("a sample follows the machine");
        };
        assert!(first.memory.total > 0);
        assert!(opening.gpu && opening.sensors);
        assert!(capabilities.is_none());
        let open = (0..50).any(|_| {
            matches!(
                sampling.messages.recv_blocking().unwrap(),
                Message::Sample(
                    _,
                    Some(_),
                    Opening {
                        gpu: false,
                        sensors: false
                    }
                )
            )
        });
        assert!(open);
    }
}
