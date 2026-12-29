//! Finds AURGA devices over Bluetooth and connects to them, with what the system brings for that.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(any(target_os = "linux", windows)))]
#[path = "none.rs"]
mod system;

use openaurga_client::manage::{Advert, Channel};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Many adapters can't connect while they search, so only one of the two happens at a time.
static RADIO: Mutex<()> = Mutex::new(());

#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    pub advert: Advert,
    /// May be empty.
    pub name: String,
    /// What the system needs to connect.
    pub address: String,
    /// In dBm. Closer to zero is stronger.
    pub signal: i16,
}

/// A search that goes on until this is dropped.
pub struct Search {
    _going: Sender<()>,
}

impl Search {
    /// `report` gets the whole list whenever it changes, or what went wrong, after which the search is over.
    pub fn start(report: impl Fn(Result<Vec<Found>, String>) + Send + 'static) -> Self {
        let (_going, end) = channel();
        std::thread::spawn(move || {
            let _radio = RADIO.lock().unwrap_or_else(PoisonError::into_inner);
            let mut last = None;
            let result = system::search(&End(end), &mut |mut list| {
                list.sort_by(|a, b| a.address.cmp(&b.address));
                let same = |l: &Vec<Found>| l.iter().map(key).eq(list.iter().map(key));
                if !last.as_ref().is_some_and(same) {
                    report(Ok(list.clone()));
                    last = Some(list);
                }
            });
            if let Err(e) = result {
                report(Err(e));
            }
        });
        Self { _going }
    }
}

/// The signal changes all the time, so it alone is no news.
fn key(f: &Found) -> (&Advert, &str, &str) {
    (&f.advert, &f.name, &f.address)
}

struct End(Receiver<()>);

impl End {
    /// Waits, and returns whether the search is over.
    fn within(&self, time: Duration) -> bool {
        self.0.recv_timeout(time) != Err(RecvTimeoutError::Timeout)
    }
}

/// Connects to a device that a [`Search`] found. Takes up to half a minute.
pub fn open(address: &str) -> Result<Box<dyn Channel>, String> {
    let _radio = RADIO.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(Box::new(openaurga_client::manage::Bluetooth(system::Connection::open(address)?)))
}
