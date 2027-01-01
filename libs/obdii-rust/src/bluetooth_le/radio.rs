//! The system's Bluetooth, as far as it is needed here. Behind traits, so that everything else can be
//! tested without an adapter.

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::pin::Pin;

use btleplug::Error;
use btleplug::api::{
    Central, CentralEvent, CentralState, Characteristic, Manager as _, Peripheral, ScanFilter,
    Service,
};
use btleplug::platform;
use futures_lite::{Stream, StreamExt};

use super::BleDevice;
use super::profile::Channel;

pub(super) type Replies = Pin<Box<dyn Stream<Item = Vec<u8>>>>;

pub(super) enum Event {
    /// The device is in range.
    Seen(BleDevice),
    /// The connection to the device with this ID has ended.
    Disconnected(String),
    /// Bluetooth was turned off.
    Off,
}

pub(super) trait Radio {
    type Device: Device;

    async fn start_scan(&self) -> io::Result<()>;
    async fn stop_scan(&self) -> io::Result<()>;
    /// Every device that the system knows, in range or not.
    async fn devices(&self) -> io::Result<Vec<Self::Device>>;
    /// `None` if there will be no more.
    async fn next_event(&mut self) -> Option<Event>;
}

pub(super) trait Device {
    fn id(&self) -> String;
    /// Connects, and finds out what the device has.
    async fn connect(&self) -> io::Result<BTreeSet<Service>>;
    async fn subscribe(&self, characteristic: &Characteristic) -> io::Result<Replies>;
    async fn write(&self, channel: &Channel, bytes: &[u8]) -> io::Result<()>;
    async fn is_connected(&self) -> bool;
    async fn disconnect(&self) -> io::Result<()>;
}

/// The Bluetooth of this computer. Needs a Tokio runtime around it on Linux.
pub(super) struct SystemRadio {
    adapter: platform::Adapter,
    events: Pin<Box<dyn Stream<Item = CentralEvent> + Send>>,
}

impl SystemRadio {
    pub async fn open() -> io::Result<Self> {
        let manager = platform::Manager::new().await.map_err(to_io)?;
        let adapters = manager.adapters().await.map_err(to_io)?;
        let adapter =
            (adapters.into_iter().next()).ok_or_else(|| to_io(Error::NoAdapterAvailable))?;
        if let Ok(CentralState::PoweredOff) = adapter.adapter_state().await {
            return Err(super::turned_off());
        }
        let events = adapter.events().await.map_err(to_io)?;
        Ok(Self { adapter, events })
    }
}

impl Radio for SystemRadio {
    type Device = platform::Peripheral;

    async fn start_scan(&self) -> io::Result<()> {
        // Adapters have no service in common to filter by.
        let filter = ScanFilter::default();
        self.adapter.start_scan(filter).await.map_err(to_io)
    }

    async fn stop_scan(&self) -> io::Result<()> {
        self.adapter.stop_scan().await.map_err(to_io)
    }

    async fn devices(&self) -> io::Result<Vec<Self::Device>> {
        self.adapter.peripherals().await.map_err(to_io)
    }

    async fn next_event(&mut self) -> Option<Event> {
        loop {
            let id = match self.events.next().await? {
                CentralEvent::StateUpdate(CentralState::PoweredOff) => return Some(Event::Off),
                CentralEvent::DeviceDisconnected(id) => {
                    return Some(Event::Disconnected(id.to_string()));
                }
                CentralEvent::DeviceDiscovered(id)
                | CentralEvent::DeviceUpdated(id)
                | CentralEvent::RssiUpdate { id, .. } => id,
                _ => continue,
            };
            let Ok(device) = self.adapter.peripheral(&id).await else {
                continue;
            };
            if let Ok(Some(known)) = device.properties().await {
                let name = known.local_name.or(known.advertisement_name);
                return Some(Event::Seen(BleDevice {
                    id: id.to_string(),
                    name: name.filter(|name| !name.trim().is_empty()),
                    rssi: known.rssi,
                }));
            }
        }
    }
}

impl Device for platform::Peripheral {
    fn id(&self) -> String {
        Peripheral::id(self).to_string()
    }

    async fn connect(&self) -> io::Result<BTreeSet<Service>> {
        Peripheral::connect(self).await.map_err(to_io)?;
        self.discover_services().await.map_err(to_io)?;
        Ok(self.services())
    }

    async fn subscribe(&self, characteristic: &Characteristic) -> io::Result<Replies> {
        // First, so that nothing is missed.
        let all = self.notifications().await.map_err(to_io)?;
        (Peripheral::subscribe(self, characteristic).await).map_err(to_io)?;
        let (service, uuid) = (characteristic.service_uuid, characteristic.uuid);
        let ours = all.filter(move |it| it.service_uuid == service && it.uuid == uuid);
        Ok(Box::pin(ours.map(|notification| notification.value)))
    }

    async fn write(&self, channel: &Channel, bytes: &[u8]) -> io::Result<()> {
        let result = Peripheral::write(self, &channel.write, bytes, channel.write_type());
        result.await.map_err(to_io)
    }

    async fn is_connected(&self) -> bool {
        Peripheral::is_connected(self).await.unwrap_or(false)
    }

    async fn disconnect(&self) -> io::Result<()> {
        Peripheral::disconnect(self).await.map_err(to_io)
    }
}

fn to_io(error: Error) -> io::Error {
    let kind = match error {
        Error::PermissionDenied => ErrorKind::PermissionDenied,
        Error::DeviceNotFound => ErrorKind::NotFound,
        Error::NotConnected => ErrorKind::NotConnected,
        Error::NoAdapterAvailable | Error::NotSupported(_) => ErrorKind::Unsupported,
        Error::TimedOut(_) => ErrorKind::TimedOut,
        _ => ErrorKind::Other,
    };
    io::Error::new(kind, error)
}
