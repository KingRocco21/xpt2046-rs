//! This module contains types relevant to [`Calibration`](crate::builder::Calibration).

use core::num::TryFromIntError;

use crate::touch;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

#[cfg(feature = "defmt")]
use defmt::Format;

/// The coefficients used to map touch-screen coordinates to display coordinates.
///
/// Usually, these are obtained from calibration.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "defmt", derive(Format))]
pub struct Coefficients {
    pub alpha_x: f32,
    pub beta_x: f32,
    pub delta_x: f32,
    pub alpha_y: f32,
    pub beta_y: f32,
    pub delta_y: f32,
}

/// Errors that may happen during calibration.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "defmt", derive(Format))]
pub enum Error<D, W, S> {
    /// The display's width or height was too large for a target coordinate fit in an [`i32`].
    DisplayTooLarge(TryFromIntError),
    /// A [`DrawTarget`](embedded_graphics::draw_target::DrawTarget) method failed.
    DrawFailed(D),
    /// A [`Wait`](embedded_hal_async::digital::Wait) or [`InputPin`](embedded_hal::digital::InputPin) method failed.
    PinFailed(W),
    /// A [`SpiDevice`](embedded_hal::spi::SpiDevice) method failed.
    SpiTransactionFailed(S),
}

impl<D, W, S> From<TryFromIntError> for Error<D, W, S> {
    fn from(value: TryFromIntError) -> Self {
        Self::DisplayTooLarge(value)
    }
}

impl<D, W, S> From<touch::Error<W, S>> for Error<D, W, S> {
    fn from(value: touch::Error<W, S>) -> Self {
        match value {
            touch::Error::PinFailed(err) => Self::PinFailed(err),
            touch::Error::SpiTransactionFailed(err) => Self::SpiTransactionFailed(err),
        }
    }
}
