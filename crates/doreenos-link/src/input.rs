use doreenos_core::context::Context;
use doreenos_core::logbook::{LogbookAsk, LogbookReply};
use doreenos_core::protocol::{PressOutcome, SettingsAsk, SettingsReply};
use tokio::sync::oneshot;

/// One button press from a paired device, on its way to the action gate.
///
/// This is the only way into the gate, and only this crate can make one: the WebSocket handler
/// builds it from a `press` message of a paired device. Nothing that reads telemetry can, so
/// the game never gets an action the player didn't tap.
#[derive(Debug)]
pub struct Press {
    device: u32,
    seq: u64,
    page: Context,
    item: String,
    hold_ms: Option<u32>,
    reply: oneshot::Sender<PressOutcome>,
}

impl Press {
    /// A press from `device`, and where its outcome will arrive.
    pub(crate) fn from_device(
        device: u32,
        seq: u64,
        page: Context,
        item: String,
        hold_ms: Option<u32>,
    ) -> (Press, oneshot::Receiver<PressOutcome>) {
        let (reply, outcome) = oneshot::channel();
        let press = Press {
            device,
            seq,
            page,
            item,
            hold_ms,
            reply,
        };
        (press, outcome)
    }

    /// For the gate's own tests, which have no WebSocket. Only built with the `testing` feature.
    #[cfg(feature = "testing")]
    pub fn for_test(
        device: u32,
        page: Context,
        item: &str,
    ) -> (Press, oneshot::Receiver<PressOutcome>) {
        Press::from_device(device, 0, page, item.into(), None)
    }

    /// The paired device's id.
    pub fn device(&self) -> u32 {
        self.device
    }

    /// The device's number for this press.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The page the button was on.
    pub fn page(&self) -> Context {
        self.page
    }

    /// The button's field id, such as `lights`.
    pub fn item(&self) -> &str {
        &self.item
    }

    /// For hold actions: how long the player held the button, in milliseconds.
    pub fn hold_ms(&self) -> Option<u32> {
        self.hold_ms
    }

    /// Sends the outcome back to the device. Does nothing if the device already left.
    pub fn answer(self, outcome: PressOutcome) {
        let _ = self.reply.send(outcome);
    }
}

/// The page the player picked on a device. It changes only that device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageChoice {
    /// The paired device's id.
    pub device: u32,
    /// `Some` pins that page, `None` follows auto.
    pub page: Option<Context>,
}

/// What the player chose on a device, on its way to the session. Never a game action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// A page for that device.
    Page(PageChoice),
    /// Start (`true`) or stop the volatile cargo timer, which all devices share.
    VolatileTimer(bool),
}

/// One ask from a paired device, on its way to whoever can answer it.
#[derive(Debug)]
pub struct DeviceRequest<Ask, Reply> {
    device: u32,
    ask: Ask,
    reply: oneshot::Sender<Reply>,
}

/// An ask from a device's Settings page.
pub type SettingsRequest = DeviceRequest<SettingsAsk, SettingsReply>;

/// An ask from a device's Logbook page.
pub type LogbookRequest = DeviceRequest<LogbookAsk, LogbookReply>;

impl<Ask, Reply> DeviceRequest<Ask, Reply> {
    /// An ask from `device`, and where its answer will arrive.
    pub(crate) fn from_device(device: u32, ask: Ask) -> (Self, oneshot::Receiver<Reply>) {
        let (reply, answer) = oneshot::channel();
        (DeviceRequest { device, ask, reply }, answer)
    }

    /// For tests elsewhere. Only built with the `testing` feature.
    #[cfg(feature = "testing")]
    pub fn for_test(device: u32, ask: Ask) -> (Self, oneshot::Receiver<Reply>) {
        Self::from_device(device, ask)
    }

    /// The paired device's id.
    pub fn device(&self) -> u32 {
        self.device
    }

    /// What the device asks.
    pub fn ask(&self) -> &Ask {
        &self.ask
    }

    /// Sends the answer back. Does nothing if the device already left.
    pub fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}
