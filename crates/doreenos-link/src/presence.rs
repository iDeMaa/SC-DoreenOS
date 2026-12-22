use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Which paired devices have an open link right now. All clones share one list.
///
/// Counts links per device: the same device can have two pages open, or be back before its
/// old link has ended.
#[derive(Clone, Default)]
pub(crate) struct Presence(Arc<Mutex<HashMap<u32, usize>>>);

impl Presence {
    /// Counts one link of `device` until the returned [`Present`] is dropped.
    pub(crate) fn enter(&self, device: u32) -> Present {
        *self.0.lock().unwrap().entry(device).or_default() += 1;
        Present {
            list: self.clone(),
            device,
        }
    }

    /// Whether `device` has at least one open link.
    pub(crate) fn has(&self, device: u32) -> bool {
        self.0.lock().unwrap().contains_key(&device)
    }
}

/// One open link. Dropping it, however the link ends, takes it off the list.
pub(crate) struct Present {
    list: Presence,
    device: u32,
}

impl Drop for Present {
    fn drop(&mut self) {
        let mut links = self.list.0.lock().unwrap();
        if let Some(count) = links.get_mut(&self.device) {
            *count -= 1;
            if *count == 0 {
                links.remove(&self.device);
            }
        }
    }
}

#[cfg(test)]
mod tests;
