//! This module contains types used by the [`Xpt2046`](crate::Xpt2046).

use core::num::TryFromIntError;

use embedded_graphics::prelude::Point;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

#[cfg(feature = "defmt")]
use defmt::Format;

/// The data associated with a screen touch event.
///
/// In touch-screen coordinates.
pub(crate) struct TouchF32 {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

/// The raw data associated with a screen touch event.
///
/// In touch-screen coordinates.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "defmt", derive(Format))]
pub struct Touch {
    pub x: u16,
    pub y: u16,
}

impl Touch {
    /// Creates a new touch point.
    #[must_use]
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }
}

impl From<Touch> for Point {
    fn from(value: Touch) -> Self {
        Self::new(value.x.into(), value.y.into())
    }
}

impl From<Touch> for TouchF32 {
    fn from(value: Touch) -> Self {
        Self {
            x: value.x.into(),
            y: value.y.into(),
        }
    }
}

/// The target for a touch.
///
/// In display coordinates.
#[derive(Copy, Clone)]
pub(crate) struct Target {
    pub(crate) x: u32,
    pub(crate) y: u32,
}

impl Target {
    pub(crate) const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }
}

impl TryFrom<Target> for Point {
    type Error = TryFromIntError;

    fn try_from(value: Target) -> Result<Self, Self::Error> {
        Ok(Self {
            x: i32::try_from(value.x)?,
            y: i32::try_from(value.y)?,
        })
    }
}

/// The target for a touch, converted to f32 for matrix calculation.
///
/// In display coordinates.
pub(crate) struct TargetF32 {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl From<Target> for TargetF32 {
    #[allow(clippy::cast_precision_loss)]
    fn from(value: Target) -> Self {
        Self {
            x: value.x as f32,
            y: value.y as f32,
        }
    }
}

/// Errors that may happen in [`Interrupt`](crate::Interrupt) mode.
#[derive(Debug, Clone, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "defmt", derive(Format))]
pub enum Error<W, S> {
    /// A [`Wait`](embedded_hal_async::digital::Wait) or [`InputPin`](embedded_hal::digital::InputPin) method failed.
    PinFailed(W),
    /// A [`SpiDevice`](embedded_hal::spi::SpiDevice) method failed.
    SpiTransactionFailed(S),
}
