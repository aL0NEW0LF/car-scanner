use std::collections::BTreeSet;
use std::fmt;

use btleplug::api::{CharPropFlags, Characteristic, Service, WriteType};

/// Where a Bluetooth LE adapter has its serial link: the GATT service, and its characteristics for
/// the replies and for the commands. Both can be the same one.
///
/// There is no standard for this, so every manufacturer picks its own. [`KNOWN`](Self::KNOWN) has the
/// common ones, and an adapter with none of them is searched for something similar.
///
/// The UUIDs are numbers. Written in hexadecimal, they look as usual:
///
/// ```
/// use obdii::BleProfile;
///
/// let profile = BleProfile::new(
///     0xe7810a71_73ae_499d_8c15_faa9aef0c3f2,
///     0xbef8d6c9_9c21_4c9e_b632_bd58c1009f9f,
///     0xbef8d6c9_9c21_4c9e_b632_bd58c1009f9f,
/// );
/// assert!(BleProfile::KNOWN.contains(&profile));
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct BleProfile {
    /// The service.
    pub service: u128,
    /// The characteristic that sends the replies.
    pub notify: u128,
    /// The characteristic that takes the commands.
    pub write: u128,
}

impl BleProfile {
    /// Those of common adapters, tried in this order.
    pub const KNOWN: &'static [Self] = &[
        // Most clones.
        Self::new(
            Self::uuid16(0xFFF0),
            Self::uuid16(0xFFF1),
            Self::uuid16(0xFFF2),
        ),
        // Modules like the HM-10.
        Self::new(
            Self::uuid16(0xFFE0),
            Self::uuid16(0xFFE1),
            Self::uuid16(0xFFE1),
        ),
        // Vgate iCar and vLinker.
        Self::new(
            0xe7810a71_73ae_499d_8c15_faa9aef0c3f2,
            0xbef8d6c9_9c21_4c9e_b632_bd58c1009f9f,
            0xbef8d6c9_9c21_4c9e_b632_bd58c1009f9f,
        ),
        Self::new(
            Self::uuid16(0x18F0),
            Self::uuid16(0x2AF0),
            Self::uuid16(0x2AF1),
        ),
    ];

    /// The profile with these UUIDs.
    pub const fn new(service: u128, notify: u128, write: u128) -> Self {
        Self {
            service,
            notify,
            write,
        }
    }

    /// The whole UUID that a short one such as `0xFFF0` stands for.
    pub const fn uuid16(short: u16) -> u128 {
        // `as`, because `u128::from` isn't const.
        ((short as u128) << 96) | 0x1000_8000_0080_5f9b_34fb
    }
}

impl fmt::Debug for BleProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BleProfile")
            .field("service", &format_args!("{:#034x}", self.service))
            .field("notify", &format_args!("{:#034x}", self.notify))
            .field("write", &format_args!("{:#034x}", self.write))
            .finish()
    }
}

/// The characteristics that make up the serial link of one adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Channel {
    pub notify: Characteristic,
    pub write: Characteristic,
}

impl Channel {
    /// Of the first profile that fits, otherwise of the first service of a manufacturer that has
    /// something to subscribe to and something to write to. If possible, one characteristic that is
    /// both.
    pub fn choose(services: &BTreeSet<Service>, profiles: &[BleProfile]) -> Option<Self> {
        let known = profiles.iter().find_map(|profile| {
            let has = |characteristic: &Characteristic, uuid| characteristic.uuid.as_u128() == uuid;
            let service = (services.iter()).find(|it| it.uuid.as_u128() == profile.service)?;
            let all = &service.characteristics;
            Self::of(
                all.iter()
                    .find(|it| has(it, profile.notify) && notifies(it)),
                all.iter().find(|it| has(it, profile.write) && writes(it)),
            )
        });
        known.or_else(|| {
            let own = services.iter().filter(|it| !is_standard(it));
            own.into_iter().find_map(|service| {
                let all = &service.characteristics;
                let both = all.iter().find(|it| notifies(it) && writes(it));
                Self::of(
                    both.or_else(|| all.iter().find(|it| notifies(it))),
                    both.or_else(|| all.iter().find(|it| writes(it))),
                )
            })
        })
    }

    fn of(notify: Option<&Characteristic>, write: Option<&Characteristic>) -> Option<Self> {
        Some(Self {
            notify: notify?.clone(),
            write: write?.clone(),
        })
    }

    /// Acknowledged, if the adapter can do that.
    pub fn write_type(&self) -> WriteType {
        if self.write.properties.contains(CharPropFlags::WRITE) {
            WriteType::WithResponse
        } else {
            WriteType::WithoutResponse
        }
    }
}

fn notifies(characteristic: &Characteristic) -> bool {
    (characteristic.properties).intersects(CharPropFlags::NOTIFY | CharPropFlags::INDICATE)
}

fn writes(characteristic: &Characteristic) -> bool {
    (characteristic.properties)
        .intersects(CharPropFlags::WRITE | CharPropFlags::WRITE_WITHOUT_RESPONSE)
}

/// Generic Access, Generic Attribute, Device Information, Battery and the firmware update of Nordic
/// chips: never the serial link.
fn is_standard(service: &Service) -> bool {
    [0x1800, 0x1801, 0x180A, 0x180F, 0xFE59]
        .into_iter()
        .any(|short| service.uuid.as_u128() == BleProfile::uuid16(short))
}
